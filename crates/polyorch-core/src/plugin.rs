//! External four-face JSON-RPC 2.0/stdio plugin protocol client (Phase 2a-1, T2A1-1).
//! Core owns authoritative lifecycle; plugin events are untrusted input and redacted.

use crate::diag::{Diagnostic, PolyError};
use crate::digest::{canonical_tree_digest, digest_file};
use crate::redact::SecretRedactor;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const PROTOCOL_VERSION: &str = "1.0";
pub const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_EVENTS: usize = 4096;
pub const MAX_STDERR_BYTES: usize = 1024 * 1024;
pub const READ_QUEUE_DEPTH: usize = 256;
pub const DEFAULT_TIMEOUT_MS: u64 = 60_000;
pub const CANCEL_GRACE_MS: u64 = 2_000;
pub const SHUTDOWN_WAIT_MS: u64 = 5_000;

pub const ERR_PARSE: i32 = -32700;
pub const ERR_INVALID_REQUEST: i32 = -32600;
pub const ERR_METHOD_NOT_FOUND: i32 = -32601;
pub const ERR_INVALID_PARAMS: i32 = -32602;
pub const ERR_INTERNAL: i32 = -32603;
pub const ERR_CANCELLED: i32 = -32001;
pub const ERR_UNSUPPORTED_VERSION: i32 = -32002;
pub const ERR_NOT_INITIALIZED: i32 = -32003;
pub const ERR_CAPABILITY_UNAVAILABLE: i32 = -32004;
pub const ERR_TIMEOUT: i32 = -32005;
pub const ERR_CRASHED: i32 = -32006;
pub const ERR_PROTOCOL_VIOLATION: i32 = -32007;

const FACE_KINDS: [&str; 4] = ["adapter", "environment", "dependency", "execution"];

#[derive(Clone, Debug)]
pub struct PluginConfig {
    pub id: String,
    pub kind: String,
    pub command: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub pass_env: Vec<String>,
    pub secrets: Vec<String>,
}

fn plugin_error(code: i32, message: impl Into<String>, plugin_code: Option<Value>) -> PolyError {
    let d = Diagnostic::error("POLYORCH_INTERNAL_IO_ERROR", message.into()).with_detail(json!({
        "pluginProtocolCode": code,
        "pluginCode": plugin_code,
    }));
    PolyError::runtime(d)
}

fn invalid_plugin(message: impl Into<String>) -> PolyError {
    PolyError::validation(Diagnostic::error(
        "POLYORCH_CONFIG_INVALID_VALUE",
        message.into(),
    ))
}

/// Resolve the clean launch environment: explicit env + pass_env + secrets only.
pub fn launch_env(
    plugin: &PluginConfig,
    ambient: &BTreeMap<String, String>,
) -> Result<(BTreeMap<String, String>, SecretRedactor), PolyError> {
    let mut env = BTreeMap::new();
    for name in &plugin.pass_env {
        let value = ambient.get(name).ok_or_else(|| {
            PolyError::validation(Diagnostic::error(
                "POLYORCH_TASK_PASS_ENV_MISSING",
                format!("plugin pass_env {name} is not set"),
            ))
        })?;
        env.insert(name.clone(), value.clone());
    }
    let mut secrets = Vec::new();
    for name in &plugin.secrets {
        let value = ambient.get(name).ok_or_else(|| {
            PolyError::validation(Diagnostic::error(
                "POLYORCH_TASK_SECRET_MISSING",
                format!("plugin secret {name} is not set"),
            ))
        })?;
        secrets.push((name.clone(), value.clone()));
        env.insert(name.clone(), value.clone());
    }
    for (key, value) in &plugin.env {
        env.insert(key.clone(), value.clone());
    }
    Ok((env, SecretRedactor::new(secrets)))
}

/// Resolve an explicit plugin program path (no implicit PATH lookup, no shell).
pub fn resolve_program(root: &Path, program: &str) -> Result<PathBuf, PolyError> {
    if program.is_empty() {
        return Err(invalid_plugin("plugin command must not be empty"));
    }
    if program.contains("://") {
        return Err(invalid_plugin(format!(
            "plugin command must be a local executable path (no URL/download): {program}"
        )));
    }
    if !program.contains('/') {
        return Err(invalid_plugin(format!(
            "plugin command must be an explicit path (no implicit PATH lookup): {program}"
        )));
    }
    let path = if Path::new(program).is_absolute() {
        PathBuf::from(program)
    } else {
        root.join(program)
    };
    let meta = std::fs::metadata(&path).map_err(|_| {
        PolyError::validation(Diagnostic::error(
            "POLYORCH_TOOL_MISSING",
            format!("plugin executable not found: {}", path.display()),
        ))
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if !meta.is_file() || meta.permissions().mode() & 0o111 == 0 {
            return Err(PolyError::validation(Diagnostic::error(
                "POLYORCH_TOOL_MISSING",
                format!("plugin executable is not executable: {}", path.display()),
            )));
        }
    }
    Ok(path)
}

pub fn executable_digest(path: &Path) -> Result<String, PolyError> {
    let bytes = std::fs::read(path).map_err(|e| PolyError::io("read plugin executable", &e))?;
    let mut h = Sha256::new();
    h.update(&bytes);
    Ok(format!("sha256:{:x}", h.finalize()))
}

pub fn command_digest(command: &[String]) -> String {
    let canonical = serde_json::to_string(command).unwrap_or_default();
    let mut h = Sha256::new();
    h.update(canonical.as_bytes());
    format!("sha256:{:x}", h.finalize())
}

pub fn protocol_digest_check(expected: Option<&str>, actual: &str) -> Result<(), PolyError> {
    if let Some(expected) = expected {
        if expected != actual {
            return Err(PolyError::validation(Diagnostic::error(
                "POLYORCH_TOOL_DIGEST_MISMATCH",
                "plugin executable digest differs from local-state record",
            )));
        }
    }
    Ok(())
}

impl PluginClient {
    fn response_error(&self, code: i32, message: &str, error: &Value) -> PolyError {
        let data = error.get("data");
        let plugin_code = match data.and_then(|d| d.get("pluginCode")) {
            Some(Value::Number(number)) => Value::Number(number.clone()),
            Some(Value::String(text)) => Value::String(self.redactor.redact(text)),
            _ => Value::Null,
        };
        let mut detail = json!({
            "pluginProtocolCode": code,
            "pluginCode": plugin_code,
        });
        if let Some(Value::Bool(retryable)) = data.and_then(|d| d.get("retryable")) {
            detail["retryable"] = json!(retryable);
        }
        // Plugin-supplied diagnostic objects and data are untrusted; core constructs its own.
        PolyError::runtime(
            Diagnostic::error("POLYORCH_INTERNAL_IO_ERROR", self.redactor.redact(message))
                .with_detail(detail),
        )
    }
}

#[derive(Debug)]
enum ReadEvent {
    Line(Vec<u8>),
    Oversize,
    Eof,
    Io(String),
}

pub struct PluginClient {
    child: Child,
    stdin: Option<ChildStdin>,
    rx: Receiver<ReadEvent>,
    next_id: u64,
    next_event_seq: u64,
    pub events: Vec<Value>,
    redactor: SecretRedactor,
    active_request: Option<u64>,
    initialized: bool,
    shutdown_sent: bool,
    root: PathBuf,
    stderr: Arc<Mutex<Vec<u8>>>,
    stderr_handle: Option<JoinHandle<()>>,
    pub server_info: Value,
    pub capabilities: Value,
    pub protocol_version: String,
    pub executable_path: PathBuf,
    pub executable_digest: String,
    pub command_digest: String,
}

impl PluginClient {
    pub fn spawn(
        root: &Path,
        plugin: &PluginConfig,
        ambient: &BTreeMap<String, String>,
    ) -> Result<Self, PolyError> {
        if !FACE_KINDS.contains(&plugin.kind.as_str()) {
            return Err(invalid_plugin(format!(
                "unsupported plugin kind `{}`",
                plugin.kind
            )));
        }
        let Some(first_arg) = plugin.command.first() else {
            return Err(invalid_plugin("plugin command must not be empty"));
        };
        let program = resolve_program(root, first_arg)?;
        let digest = executable_digest(&program)?;
        let (env, redactor) = launch_env(plugin, ambient)?;
        let mut cmd = Command::new(&program);
        cmd.args(&plugin.command[1..])
            .current_dir(root)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in &env {
            cmd.env(k, v);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            unsafe {
                cmd.pre_exec(|| {
                    if libc::setsid() == -1 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
        }
        let mut child = cmd.spawn().map_err(|e| PolyError::io("spawn plugin", &e))?;
        let stdin = child.stdin.take().expect("stdin piped");
        let stdout = child.stdout.take().expect("stdout piped");
        let stderr = child.stderr.take().expect("stderr piped");
        let (tx, rx): (SyncSender<ReadEvent>, Receiver<ReadEvent>) =
            mpsc::sync_channel(READ_QUEUE_DEPTH);
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut buf: Vec<u8> = Vec::new();
            loop {
                let available = match reader.fill_buf() {
                    Ok(available) => available,
                    Err(e) => {
                        let _ = tx.send(ReadEvent::Io(e.to_string()));
                        break;
                    }
                };
                if available.is_empty() {
                    if buf.is_empty() {
                        let _ = tx.send(ReadEvent::Eof);
                    } else {
                        let _ = tx.send(ReadEvent::Line(buf));
                    }
                    break;
                }
                let newline = available.iter().position(|&b| b == b'\n');
                let take = newline.map(|i| i + 1).unwrap_or(available.len());
                let content_len = buf.len() + take - usize::from(newline.is_some());
                if content_len > MAX_MESSAGE_BYTES {
                    let _ = tx.send(ReadEvent::Oversize);
                    break;
                }
                buf.extend_from_slice(&available[..take]);
                reader.consume(take);
                if newline.is_some() {
                    let line = std::mem::take(&mut buf);
                    if tx.send(ReadEvent::Line(line)).is_err() {
                        break;
                    }
                }
            }
        });
        let stderr_buf = Arc::new(Mutex::new(Vec::new()));
        let stderr_for_thread = Arc::clone(&stderr_buf);
        let stderr_handle = thread::spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut chunk = [0u8; 8192];
            loop {
                match reader.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let mut stored =
                            stderr_for_thread.lock().unwrap_or_else(|e| e.into_inner());
                        if stored.len() < MAX_STDERR_BYTES {
                            let take = (MAX_STDERR_BYTES - stored.len()).min(n);
                            stored.extend_from_slice(&chunk[..take]);
                        }
                        // Keep draining so a chatty plugin never blocks on a full stderr pipe.
                    }
                }
            }
        });
        Ok(Self {
            child,
            stdin: Some(stdin),
            rx,
            next_id: 1,
            next_event_seq: 0,
            events: Vec::new(),
            redactor,
            active_request: None,
            initialized: false,
            shutdown_sent: false,
            root: root.to_path_buf(),
            stderr: stderr_buf,
            stderr_handle: Some(stderr_handle),
            server_info: Value::Null,
            capabilities: Value::Null,
            protocol_version: String::new(),
            executable_path: program,
            executable_digest: digest,
            command_digest: command_digest(&plugin.command),
        })
    }

    fn send(&mut self, value: &Value) -> Result<(), PolyError> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| plugin_error(ERR_CRASHED, "plugin stdin closed", None))?;
        let mut line = serde_json::to_string(value)
            .map_err(|e| plugin_error(ERR_INTERNAL, e.to_string(), None))?;
        if line.len() > MAX_MESSAGE_BYTES {
            return Err(plugin_error(
                ERR_PROTOCOL_VIOLATION,
                "outbound message exceeds limit",
                None,
            ));
        }
        line.push('\n');
        stdin
            .write_all(line.as_bytes())
            .and_then(|_| stdin.flush())
            .map_err(|e| plugin_error(ERR_CRASHED, format!("write plugin stdin: {e}"), None))
    }

    fn read_message(&mut self, deadline: Instant) -> Result<Option<Value>, PolyError> {
        loop {
            let now = Instant::now();
            if now >= deadline {
                return Err(plugin_error(ERR_TIMEOUT, "plugin request timed out", None));
            }
            match self.rx.recv_timeout(deadline - now) {
                Ok(ReadEvent::Line(raw)) => {
                    let text = std::str::from_utf8(&raw).map_err(|_| {
                        plugin_error(ERR_PARSE, "plugin emitted invalid UTF-8", None)
                    })?;
                    if text.contains('\n') && text.trim_end_matches('\n').contains('\n') {
                        return Err(plugin_error(
                            ERR_PARSE,
                            "plugin emitted embedded raw newline",
                            None,
                        ));
                    }
                    let value: Value = serde_json::from_str(text.trim_end()).map_err(|_| {
                        plugin_error(ERR_PARSE, "plugin emitted malformed JSON", None)
                    })?;
                    if value.is_array() {
                        return Err(plugin_error(
                            ERR_INVALID_REQUEST,
                            "batch messages are forbidden",
                            None,
                        ));
                    }
                    if !value.is_object()
                        || value.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
                    {
                        return Err(plugin_error(
                            ERR_INVALID_REQUEST,
                            "plugin message must be a JSON-RPC 2.0 object",
                            None,
                        ));
                    }
                    if let Some(method) = value.get("method").and_then(Value::as_str) {
                        if value.get("id").is_some() {
                            // Reverse requests are forbidden in protocol v1: reply MethodNotFound.
                            let _ = self.send(&json!({
                                "jsonrpc": "2.0",
                                "id": value.get("id").cloned().unwrap_or(Value::Null),
                                "error": {"code": ERR_METHOD_NOT_FOUND, "message": "Method not found"}
                            }));
                            continue;
                        }
                        if method == "$/event" {
                            self.handle_event(&value)?;
                        }
                        continue;
                    }
                    return Ok(Some(value));
                }
                Ok(ReadEvent::Oversize) => {
                    return Err(plugin_error(
                        ERR_PROTOCOL_VIOLATION,
                        "plugin message exceeds 16 MiB limit",
                        None,
                    ))
                }
                Ok(ReadEvent::Eof) => return Ok(None),
                Ok(ReadEvent::Io(e)) => return Err(plugin_error(ERR_CRASHED, e, None)),
                Err(RecvTimeoutError::Timeout) => {
                    return Err(plugin_error(ERR_TIMEOUT, "plugin request timed out", None))
                }
                Err(RecvTimeoutError::Disconnected) => return Ok(None),
            }
        }
    }

    fn handle_event(&mut self, message: &Value) -> Result<(), PolyError> {
        if self.events.len() >= MAX_EVENTS {
            return Err(plugin_error(
                ERR_PROTOCOL_VIOLATION,
                "plugin event buffer limit exceeded",
                None,
            ));
        }
        let Some(active) = self.active_request else {
            return Err(plugin_error(
                ERR_PROTOCOL_VIOLATION,
                "plugin emitted an event outside an active request",
                None,
            ));
        };
        let params = message
            .get("params")
            .ok_or_else(|| plugin_error(ERR_INVALID_PARAMS, "$/event missing params", None))?;
        let request_id = params
            .get("requestId")
            .and_then(Value::as_u64)
            .ok_or_else(|| {
                plugin_error(
                    ERR_INVALID_PARAMS,
                    "$/event requestId must be an integer",
                    None,
                )
            })?;
        if request_id != active {
            return Err(plugin_error(
                ERR_PROTOCOL_VIOLATION,
                format!(
                    "plugin event requestId {request_id} does not match active request {active}"
                ),
                None,
            ));
        }
        let event = params
            .get("event")
            .and_then(Value::as_object)
            .ok_or_else(|| plugin_error(ERR_INVALID_PARAMS, "$/event missing event", None))?;
        let kind = event.get("type").and_then(Value::as_str).unwrap_or("");
        if !matches!(
            kind,
            "taskStarted" | "taskLog" | "taskDiagnostic" | "taskArtifact" | "taskFinished"
        ) {
            return Err(plugin_error(
                ERR_PROTOCOL_VIOLATION,
                format!("plugin emitted forbidden event type `{kind}`"),
                None,
            ));
        }
        let task_id = event
            .get("taskId")
            .and_then(Value::as_str)
            .filter(|id| {
                !id.is_empty()
                    && id.len() <= 128
                    && id.chars().next().is_some_and(|c| c.is_ascii_lowercase())
                    && id.chars().all(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-'
                    })
            })
            .ok_or_else(|| {
                plugin_error(
                    ERR_INVALID_PARAMS,
                    "plugin event requires a valid taskId",
                    None,
                )
            })?;
        let mut normalized = Map::new();
        normalized.insert("type".into(), json!(kind));
        normalized.insert("taskId".into(), json!(task_id));
        match kind {
            "taskStarted" => {
                for key in ["kind", "ref", "verb"] {
                    if let Some(value) = event.get(key).and_then(Value::as_str) {
                        normalized.insert(key.into(), json!(self.redactor.redact(value)));
                    }
                }
            }
            "taskLog" => {
                let stream = event.get("stream").and_then(Value::as_str).unwrap_or("");
                if !matches!(stream, "stdout" | "stderr") {
                    return Err(plugin_error(
                        ERR_INVALID_PARAMS,
                        "plugin taskLog stream must be stdout|stderr",
                        None,
                    ));
                }
                let text = event.get("text").and_then(Value::as_str).ok_or_else(|| {
                    plugin_error(ERR_INVALID_PARAMS, "plugin taskLog requires text", None)
                })?;
                normalized.insert("stream".into(), json!(stream));
                normalized.insert("text".into(), json!(self.redactor.redact(text)));
            }
            "taskDiagnostic" => {
                let diagnostic = event
                    .get("diagnostic")
                    .and_then(Value::as_object)
                    .ok_or_else(|| {
                        plugin_error(
                            ERR_INVALID_PARAMS,
                            "plugin taskDiagnostic requires diagnostic object",
                            None,
                        )
                    })?;
                let message = diagnostic
                    .get("message")
                    .and_then(Value::as_str)
                    .filter(|message| !message.is_empty())
                    .ok_or_else(|| {
                        plugin_error(
                            ERR_INVALID_PARAMS,
                            "plugin taskDiagnostic requires non-empty diagnostic.message",
                            None,
                        )
                    })?;
                let severity = diagnostic
                    .get("severity")
                    .and_then(Value::as_str)
                    .unwrap_or("error");
                if !matches!(severity, "error" | "warning" | "note" | "help") {
                    return Err(plugin_error(
                        ERR_INVALID_PARAMS,
                        "plugin taskDiagnostic severity is invalid",
                        None,
                    ));
                }
                let mut clean = Map::new();
                if let Some(code) = diagnostic.get("code").and_then(Value::as_str) {
                    if code.starts_with("POLYORCH_") {
                        return Err(plugin_error(
                            ERR_PROTOCOL_VIOLATION,
                            "plugin must not emit PolyOrch diagnostic registry codes",
                            None,
                        ));
                    }
                    if !code.is_empty() {
                        clean.insert("pluginCode".into(), json!(self.redactor.redact(code)));
                    }
                }
                clean.insert("severity".into(), json!(severity));
                clean.insert("message".into(), json!(self.redactor.redact(message)));
                for key in ["help", "target", "task"] {
                    if let Some(value) = diagnostic.get(key).and_then(Value::as_str) {
                        clean.insert(key.into(), json!(self.redactor.redact(value)));
                    }
                }
                if let Some(related) = diagnostic.get("related").and_then(Value::as_array) {
                    let values: Vec<Value> = related
                        .iter()
                        .filter_map(Value::as_str)
                        .map(|item| json!(self.redactor.redact(item)))
                        .collect();
                    clean.insert("related".into(), Value::Array(values));
                }
                if let Some(detail) = diagnostic.get("detail") {
                    clean.insert("detail".into(), redact_value(detail, &self.redactor));
                }
                normalized.insert("diagnostic".into(), Value::Object(clean));
            }
            "taskArtifact" => {
                let artifact = event
                    .get("artifact")
                    .and_then(Value::as_object)
                    .ok_or_else(|| {
                        plugin_error(
                            ERR_INVALID_PARAMS,
                            "plugin taskArtifact requires artifact object",
                            None,
                        )
                    })?;
                let id = artifact
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        plugin_error(
                            ERR_INVALID_PARAMS,
                            "plugin taskArtifact requires non-empty artifact.id",
                            None,
                        )
                    })?;
                let artifact_kind = artifact
                    .get("kind")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        plugin_error(
                            ERR_INVALID_PARAMS,
                            "plugin taskArtifact requires non-empty artifact.kind",
                            None,
                        )
                    })?;
                let mut clean = Map::new();
                clean.insert("id".into(), json!(self.redactor.redact(id)));
                clean.insert("kind".into(), json!(self.redactor.redact(artifact_kind)));
                if let Some(locator_value) = artifact.get("locator") {
                    let locator = locator_value.as_str().ok_or_else(|| {
                        plugin_error(
                            ERR_INVALID_PARAMS,
                            "plugin taskArtifact locator must be a string",
                            None,
                        )
                    })?;
                    if let Err(error) = crate::fs::validate_rel_path(locator) {
                        return Err(plugin_error(
                            ERR_PROTOCOL_VIOLATION,
                            format!(
                                "plugin artifact locator is invalid: {}",
                                error.diagnostic.message
                            ),
                            None,
                        ));
                    }
                    let path = self.root.join(locator);
                    let root_canon = std::fs::canonicalize(&self.root).map_err(|_| {
                        plugin_error(
                            ERR_CRASHED,
                            "cannot canonicalize plugin workspace root",
                            None,
                        )
                    })?;
                    let path_canon = std::fs::canonicalize(&path).map_err(|_| {
                        plugin_error(
                            ERR_PROTOCOL_VIOLATION,
                            format!("plugin artifact locator is missing: {locator}"),
                            None,
                        )
                    })?;
                    if !path_canon.starts_with(&root_canon) {
                        return Err(plugin_error(
                            ERR_PROTOCOL_VIOLATION,
                            format!("plugin artifact locator escapes the workspace: {locator}"),
                            None,
                        ));
                    }
                    let meta = std::fs::symlink_metadata(&path).map_err(|_| {
                        plugin_error(
                            ERR_PROTOCOL_VIOLATION,
                            format!("plugin artifact locator is missing: {locator}"),
                            None,
                        )
                    })?;
                    if meta.file_type().is_symlink() || (!meta.is_file() && !meta.is_dir()) {
                        return Err(plugin_error(
                            ERR_PROTOCOL_VIOLATION,
                            format!(
                                "plugin artifact locator is not a regular file or directory: {locator}"
                            ),
                            None,
                        ));
                    }
                    let digest = if meta.is_dir() {
                        canonical_tree_digest(&path)
                    } else {
                        digest_file(&path)
                    }
                    .map_err(|error| {
                        plugin_error(
                            ERR_CRASHED,
                            format!(
                                "failed to recompute plugin artifact digest: {}",
                                error.diagnostic.message
                            ),
                            None,
                        )
                    })?;
                    clean.insert("locator".into(), json!(locator));
                    clean.insert("digest".into(), json!(digest));
                    clean.insert("classification".into(), json!("core-computed"));
                }
                if let Some(media_type) = artifact.get("mediaType").and_then(Value::as_str) {
                    clean.insert("mediaType".into(), json!(self.redactor.redact(media_type)));
                }
                clean
                    .entry("classification")
                    .or_insert_with(|| json!("plugin-reported"));
                normalized.insert("artifact".into(), Value::Object(clean));
            }
            "taskFinished" => {
                let status = event.get("status").and_then(Value::as_str).unwrap_or("");
                if !matches!(
                    status,
                    "success" | "failed" | "skipped" | "cancelled" | "timed_out"
                ) {
                    return Err(plugin_error(
                        ERR_INVALID_PARAMS,
                        "plugin taskFinished status is invalid",
                        None,
                    ));
                }
                normalized.insert("status".into(), json!(status));
                if let Some(duration) = event.get("durationMs").and_then(Value::as_u64) {
                    normalized.insert("durationMs".into(), json!(duration));
                }
            }
            _ => unreachable!(),
        }
        let seq = self.next_event_seq;
        self.next_event_seq += 1;
        self.events.push(json!({
            "seq": seq,
            "requestId": request_id,
            "source": "plugin-reported",
            "event": Value::Object(normalized),
        }));
        Ok(())
    }

    /// Redacted, bounded stderr captured while the plugin ran (join only after the process exited).
    pub fn stderr_log(&mut self) -> String {
        if let Some(handle) = self.stderr_handle.take() {
            let _ = handle.join();
        }
        let bytes = self
            .stderr
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        String::from_utf8_lossy(&self.redactor.redact_bytes(&bytes)).into_owned()
    }

    pub fn initialize(&mut self, timeout: Duration) -> Result<Value, PolyError> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({
            "jsonrpc": "2.0", "id": id, "method": "initialize",
            "params": {
                "clientInfo": {"name": "polyorch", "version": env!("CARGO_PKG_VERSION")},
                "supportedProtocolVersions": [PROTOCOL_VERSION],
                "capabilities": {}
            }
        }))?;
        self.active_request = Some(id);
        let resp = self.wait_response(id, Instant::now() + timeout);
        self.active_request = None;
        let resp = match resp {
            Ok(resp) => resp,
            Err(error) => {
                self.kill_tree();
                return Err(error);
            }
        };
        if let Some(err) = resp.get("error") {
            let code = err
                .get("code")
                .and_then(Value::as_i64)
                .unwrap_or(ERR_INTERNAL as i64) as i32;
            let mapped = self.response_error(code, "plugin initialize failed", err);
            self.kill_tree();
            return Err(mapped);
        }
        let result = resp.get("result").cloned().unwrap_or(Value::Null);
        let version = result
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or("");
        if version != PROTOCOL_VERSION {
            self.kill_tree();
            return Err(plugin_error(
                ERR_UNSUPPORTED_VERSION,
                format!("unsupported protocol version `{version}`"),
                None,
            ));
        }
        self.protocol_version = version.to_string();
        self.server_info = result.get("serverInfo").cloned().unwrap_or(Value::Null);
        self.capabilities = result.get("capabilities").cloned().unwrap_or(Value::Null);
        self.send(&json!({"jsonrpc": "2.0", "method": "initialized"}))?;
        self.initialized = true;
        Ok(result)
    }

    pub fn request(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, PolyError> {
        if !self.initialized {
            return Err(plugin_error(
                ERR_NOT_INITIALIZED,
                "plugin requires initialize first",
                None,
            ));
        }
        if self.shutdown_sent {
            return Err(plugin_error(
                ERR_PROTOCOL_VIOLATION,
                "only exit is allowed after shutdown",
                None,
            ));
        }
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        let deadline = Instant::now() + timeout;
        self.active_request = Some(id);
        let first = self.wait_response(id, deadline);
        self.active_request = None;
        match first {
            Ok(resp) => {
                if let Some(err) = resp.get("error") {
                    let code = err
                        .get("code")
                        .and_then(Value::as_i64)
                        .unwrap_or(ERR_INTERNAL as i64) as i32;
                    let message = err
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("plugin error");
                    return Err(self.response_error(code, message, err));
                }
                Ok(resp.get("result").cloned().unwrap_or(Value::Null))
            }
            Err(e)
                if e.diagnostic
                    .detail
                    .as_ref()
                    .and_then(|d| d.get("pluginProtocolCode"))
                    .and_then(Value::as_i64)
                    == Some(ERR_TIMEOUT as i64) =>
            {
                // Cancellation protocol: cancel notification, wait grace for a single response, then kill tree.
                let cancel =
                    json!({"jsonrpc": "2.0", "method": "$/cancelRequest", "params": {"id": id}});
                let _ = self.send(&cancel);
                let grace_deadline = Instant::now() + Duration::from_millis(CANCEL_GRACE_MS);
                self.active_request = Some(id);
                let grace = self.wait_response(id, grace_deadline);
                self.active_request = None;
                if let Ok(resp) = grace {
                    if let Some(err) = resp.get("error") {
                        let code =
                            err.get("code")
                                .and_then(Value::as_i64)
                                .unwrap_or(ERR_CANCELLED as i64) as i32;
                        let mapped = self.response_error(code, "plugin request cancelled", err);
                        self.kill_tree();
                        return Err(mapped);
                    }
                    return Ok(resp.get("result").cloned().unwrap_or(Value::Null));
                }
                self.kill_tree();
                Err(plugin_error(
                    ERR_TIMEOUT,
                    "plugin request timed out and was killed",
                    None,
                ))
            }
            Err(e) => {
                self.kill_tree();
                Err(e)
            }
        }
    }

    fn wait_response(&mut self, id: u64, deadline: Instant) -> Result<Value, PolyError> {
        loop {
            let msg = self.read_message(deadline)?.ok_or_else(|| {
                plugin_error(ERR_CRASHED, "plugin closed stdout before responding", None)
            })?;
            if msg.get("id").and_then(Value::as_u64) == Some(id) {
                if msg.get("result").is_none() && msg.get("error").is_none() {
                    return Err(plugin_error(
                        ERR_PROTOCOL_VIOLATION,
                        "plugin response requires result or error",
                        None,
                    ));
                }
                return Ok(msg);
            }
            // Ignore late/unknown responses in v1.
        }
    }

    pub fn shutdown(&mut self) -> Result<(), PolyError> {
        if !self.initialized {
            self.kill_tree();
            return Ok(());
        }
        let id = self.next_id;
        self.next_id += 1;
        self.shutdown_sent = true;
        if let Err(error) = self.send(&json!({
            "jsonrpc": "2.0", "id": id, "method": "shutdown", "params": null
        })) {
            self.kill_tree();
            return Err(error);
        }
        self.active_request = Some(id);
        let shutdown_resp =
            self.wait_response(id, Instant::now() + Duration::from_millis(SHUTDOWN_WAIT_MS));
        self.active_request = None;
        let response = match shutdown_resp {
            Ok(response) => response,
            Err(error) => {
                self.kill_tree();
                return Err(error);
            }
        };
        if let Some(err) = response.get("error") {
            let code = err
                .get("code")
                .and_then(Value::as_i64)
                .unwrap_or(ERR_INTERNAL as i64) as i32;
            let mapped = self.response_error(code, "plugin shutdown failed", err);
            self.kill_tree();
            return Err(mapped);
        }
        match response.get("result") {
            Some(Value::Null) => {}
            _ => {
                self.kill_tree();
                return Err(plugin_error(
                    ERR_PROTOCOL_VIOLATION,
                    "plugin shutdown must return null",
                    None,
                ));
            }
        }
        if let Err(error) = self.send(&json!({"jsonrpc": "2.0", "method": "exit"})) {
            self.kill_tree();
            return Err(error);
        }
        self.stdin = None;
        let deadline = Instant::now() + Duration::from_millis(SHUTDOWN_WAIT_MS);
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    if status.success() {
                        return Ok(());
                    }
                    self.kill_tree();
                    return Err(plugin_error(
                        ERR_CRASHED,
                        format!("plugin exited with {status}"),
                        None,
                    ));
                }
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
                _ => {
                    self.kill_tree();
                    return Err(plugin_error(
                        ERR_PROTOCOL_VIOLATION,
                        "plugin did not exit after shutdown",
                        None,
                    ));
                }
            }
        }
    }

    fn kill_tree(&mut self) {
        #[cfg(unix)]
        {
            let pid = self.child.id() as i32;
            let group_alive = unsafe { libc::kill(-pid, libc::SIGTERM) } == 0;
            if group_alive {
                thread::sleep(Duration::from_millis(50));
                unsafe {
                    let _ = libc::kill(-pid, libc::SIGKILL);
                }
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for PluginClient {
    fn drop(&mut self) {
        // Always sweep the process group: a crashed/exited plugin may leave children behind.
        self.kill_tree();
    }
}

fn redact_value(value: &Value, redactor: &SecretRedactor) -> Value {
    match value {
        Value::String(s) => Value::String(redactor.redact(s)),
        Value::Array(items) => {
            Value::Array(items.iter().map(|v| redact_value(v, redactor)).collect())
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (redactor.redact(k), redact_value(v, redactor)))
                .collect(),
        ),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap()
    }

    fn python() -> String {
        for p in ["/usr/bin/python3", "/usr/local/bin/python3"] {
            if Path::new(p).is_file() {
                return p.to_string();
            }
        }
        "python3".to_string()
    }

    fn plugin(mode: &str, extra: &[&str]) -> (PluginConfig, BTreeMap<String, String>) {
        let script = repo_root().join("tests/contract/plugins/fake_plugin.py");
        let mut command = vec![
            python(),
            script.to_string_lossy().into_owned(),
            "adapter".into(),
        ];
        command.push(if mode.is_empty() {
            "ok".into()
        } else {
            mode.into()
        });
        command.extend(extra.iter().map(|s| s.to_string()));
        (
            PluginConfig {
                id: "fake".into(),
                kind: "adapter".into(),
                command,
                env: BTreeMap::new(),
                pass_env: vec![],
                secrets: vec![],
            },
            BTreeMap::new(),
        )
    }

    #[test]
    fn positive_lifecycle_events_and_error_mapping() {
        let _serial = crate::PROCESS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (cfg, amb) = plugin("", &[]);
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        let init = c.initialize(Duration::from_secs(2)).unwrap();
        assert_eq!(init["protocolVersion"], "1.0");
        assert_eq!(c.server_info["name"], "fake-adapter");
        let result = c
            .request("adapter/probe", json!({}), Duration::from_secs(2))
            .unwrap();
        assert_eq!(result["face"], "adapter");
        assert_eq!(c.events.len(), 1);
        assert_eq!(c.events[0]["event"]["type"], "taskLog");
        c.shutdown().unwrap();

        let (cfg, amb) = plugin("error", &[]);
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        let err = c
            .request("adapter/probe", json!({}), Duration::from_secs(2))
            .unwrap_err();
        let detail = err.diagnostic.detail.unwrap();
        assert_eq!(detail["pluginProtocolCode"], -32603);
        assert_eq!(detail["pluginCode"], "E_CUSTOM");
        let _ = c.shutdown();
    }

    #[test]
    fn rejects_path_lookup_missing_env_and_digest_mismatch() {
        let _serial = crate::PROCESS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (mut cfg, amb) = plugin("", &[]);
        cfg.command[0] = "python3".into();
        let err = match PluginClient::spawn(&repo_root(), &cfg, &amb) {
            Err(e) => e,
            Ok(_) => panic!("expected error"),
        };
        assert_eq!(err.code(), "POLYORCH_CONFIG_INVALID_VALUE");

        let (mut cfg, amb) = plugin("", &[]);
        cfg.secrets.push("MISSING_SECRET".into());
        let err = match PluginClient::spawn(&repo_root(), &cfg, &amb) {
            Err(e) => e,
            Ok(_) => panic!("expected error"),
        };
        assert_eq!(err.code(), "POLYORCH_TASK_SECRET_MISSING");

        assert!(protocol_digest_check(Some("sha256:00"), "sha256:11").is_err());
    }

    #[test]
    fn timeout_cancels_and_kills_process_tree() {
        let _serial = crate::PROCESS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (cfg, amb) = plugin("hang", &[]);
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        let err = c
            .request("adapter/probe", json!({}), Duration::from_millis(50))
            .unwrap_err();
        let detail = err.diagnostic.detail.unwrap();
        assert_eq!(detail["pluginProtocolCode"], ERR_TIMEOUT);
        assert!(protocol_digest_check(Some("bad"), "good").is_err());
    }

    fn plugin_face(
        face: &str,
        mode: &str,
        extra: &[&str],
    ) -> (PluginConfig, BTreeMap<String, String>) {
        let script = repo_root().join("tests/contract/plugins/fake_plugin.py");
        let mut command = vec![python(), script.to_string_lossy().into_owned(), face.into()];
        command.push(if mode.is_empty() {
            "ok".into()
        } else {
            mode.into()
        });
        command.extend(extra.iter().map(|s| s.to_string()));
        (
            PluginConfig {
                id: "fake".into(),
                kind: face.into(),
                command,
                env: BTreeMap::new(),
                pass_env: vec![],
                secrets: vec![],
            },
            BTreeMap::new(),
        )
    }

    fn wait_pid_dead(pid: i32) {
        for _ in 0..100 {
            let alive = unsafe { libc::kill(pid, 0) } == 0;
            let zombie = std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .ok()
                .and_then(|s| s.split_whitespace().nth(2).map(str::to_string))
                == Some("Z".into());
            if !alive || zombie {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("child process {pid} survived cleanup");
    }

    #[test]
    fn positive_four_faces_all_methods_and_events() {
        let _serial = crate::PROCESS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let methods = [
            ("adapter", "adapter/probe"),
            ("adapter", "adapter/graph"),
            ("adapter", "adapter/plan"),
            ("adapter", "adapter/run"),
            ("adapter", "adapter/artifacts"),
            ("environment", "env/probe"),
            ("environment", "env/resolve"),
            ("environment", "env/lockIdentity"),
            ("environment", "env/materializeLocked"),
            ("environment", "env/verifyLocked"),
            ("dependency", "dep/probe"),
            ("dependency", "dep/resolve"),
            ("dependency", "dep/materialize"),
            ("dependency", "dep/lockIdentity"),
            ("dependency", "dep/explain"),
            ("execution", "exec/probe"),
            ("execution", "exec/run"),
            ("execution", "exec/cancel"),
        ];
        for face in ["adapter", "environment", "dependency", "execution"] {
            let (cfg, amb) = plugin_face(face, "", &[]);
            let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
            let init = c.initialize(Duration::from_secs(2)).unwrap();
            assert_eq!(init["protocolVersion"], "1.0");
            assert_eq!(c.server_info["name"], format!("fake-{face}"));
            assert_eq!(
                c.executable_digest,
                executable_digest(&c.executable_path).unwrap()
            );
            assert_eq!(c.command_digest, command_digest(&cfg.command));
            for (mface, method) in methods.iter().filter(|(f, _)| *f == face) {
                let result = c
                    .request(method, json!({"readonly": true}), Duration::from_secs(2))
                    .unwrap();
                assert_eq!(result["face"], *mface);
                assert_eq!(result["method"], *method);
                assert_eq!(result["readonly"], true);
                assert!(c.events.iter().any(|e| e["event"]["type"] == "taskLog"));
            }
            c.request("doctor", json!({}), Duration::from_secs(2))
                .unwrap();
            c.request("explain", json!({}), Duration::from_secs(2))
                .unwrap();
            c.shutdown().unwrap();
        }
    }

    #[test]
    fn clean_env_secret_allowlist_no_shell_and_digest_rejection() {
        let _serial = crate::PROCESS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let marker = std::env::temp_dir().join(format!(
            "polyorch-plugin-shell-marker-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&marker);
        let literal = format!("literal ; touch {} $(echo nope)", marker.display());
        let (mut cfg, mut amb) = plugin_face("adapter", "", &[literal.as_str()]);
        amb.insert("POLYORCH_TEST_AMBIENT".into(), "leak".into());
        amb.insert("POLYORCH_TEST_PASS".into(), "visible".into());
        amb.insert("PLUGIN_TEST_SECRET".into(), "super-secret-value".into());
        cfg.pass_env = vec!["POLYORCH_TEST_PASS".into()];
        cfg.secrets = vec!["PLUGIN_TEST_SECRET".into()];
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        let result = c
            .request("adapter/probe", json!({}), Duration::from_secs(2))
            .unwrap();
        assert_eq!(result["leakedAmbient"], false);
        assert_eq!(result["passedEnv"], "visible");
        assert_eq!(result["secretLen"], "super-secret-value".len());
        assert_eq!(result["args"], json!([literal]));
        assert!(!marker.exists(), "command argument was shell-expanded");
        let serialized = serde_json::to_string(&c.events).unwrap();
        assert!(!serialized.contains("super-secret-value"));
        c.shutdown().unwrap();

        let (mut cfg, amb) = plugin_face("adapter", "", &[]);
        cfg.command[0] = "https://example.invalid/plugin".into();
        let err = match PluginClient::spawn(&repo_root(), &cfg, &amb) {
            Err(e) => e,
            Ok(_) => panic!("expected URL rejection"),
        };
        assert_eq!(err.code(), "POLYORCH_CONFIG_INVALID_VALUE");
    }

    #[test]
    fn error_mapping_redacts_secret_and_ignores_spoofed_diagnostic() {
        let _serial = crate::PROCESS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (mut cfg, mut amb) = plugin_face("adapter", "error_secret", &[]);
        amb.insert("PLUGIN_TEST_SECRET".into(), "super-secret-value".into());
        cfg.secrets = vec!["PLUGIN_TEST_SECRET".into()];
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        let err = c
            .request("adapter/probe", json!({}), Duration::from_secs(2))
            .unwrap_err();
        assert_eq!(err.diagnostic.code, "POLYORCH_INTERNAL_IO_ERROR");
        let serialized = serde_json::to_string(&err.diagnostic).unwrap();
        assert!(!serialized.contains("super-secret-value"), "{serialized}");
        let detail = err.diagnostic.detail.unwrap();
        assert_eq!(detail["pluginCode"], "E_SECRET");
        assert_eq!(detail["retryable"], false);
        let _ = c.shutdown();
    }

    #[test]
    fn event_spoof_forbidden_late_and_cancel_race() {
        let _serial = crate::PROCESS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        // Spoofed artifact digest/classification is stripped and marked plugin-reported.
        let (cfg, amb) = plugin_face("adapter", "spoof_artifact", &[]);
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        c.request("adapter/probe", json!({}), Duration::from_secs(2))
            .unwrap();
        assert_eq!(c.events[0]["seq"], 0);
        assert_eq!(c.events[0]["source"], "plugin-reported");
        let event = &c.events[0]["event"];
        assert_eq!(event["artifact"]["classification"], "plugin-reported");
        assert!(event["artifact"].get("digest").is_none());
        assert!(event.get("exitCode").is_none());
        assert!(event.get("authoritative").is_none());
        assert!(event.get("classification").is_none());
        let _ = c.shutdown();

        // Plugin-emitted PolyOrch registry codes are protocol violations.
        let (cfg, amb) = plugin_face("adapter", "spoof_diagnostic", &[]);
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        let err = c
            .request("adapter/probe", json!({}), Duration::from_secs(2))
            .unwrap_err();
        assert_eq!(
            err.diagnostic.detail.as_ref().unwrap()["pluginProtocolCode"],
            ERR_PROTOCOL_VIOLATION
        );
        let _ = c.shutdown();

        // Event correlation: event requestId must match the active request.
        let (cfg, amb) = plugin_face("adapter", "wrong_event_id", &[]);
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        let err = c
            .request("adapter/probe", json!({}), Duration::from_secs(2))
            .unwrap_err();
        assert_eq!(
            err.diagnostic.detail.as_ref().unwrap()["pluginProtocolCode"],
            ERR_PROTOCOL_VIOLATION
        );
        let _ = c.shutdown();

        // Forbidden authoritative event (runFinished) is rejected.
        let (cfg, amb) = plugin_face("adapter", "forbidden_event", &[]);
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        let err = c
            .request("adapter/probe", json!({}), Duration::from_secs(2))
            .unwrap_err();
        assert_eq!(
            err.diagnostic.detail.as_ref().unwrap()["pluginProtocolCode"],
            ERR_PROTOCOL_VIOLATION
        );
        let _ = c.shutdown();

        // Event after response is rejected during the next request/shutdown.
        let (cfg, amb) = plugin_face("adapter", "late_event", &[]);
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        let result = c
            .request("adapter/probe", json!({}), Duration::from_secs(2))
            .unwrap();
        assert_eq!(result["late"], true);
        let err = c.shutdown().unwrap_err();
        assert_eq!(
            err.diagnostic.detail.as_ref().unwrap()["pluginProtocolCode"],
            ERR_PROTOCOL_VIOLATION
        );

        // Cancel race: result already completed wins the single response.
        let (cfg, amb) = plugin_face("adapter", "cancel_race", &[]);
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        let result = c
            .request("adapter/probe", json!({}), Duration::from_millis(50))
            .unwrap();
        assert_eq!(result["late"], true);
        let _ = c.shutdown();
    }

    #[test]
    fn process_tree_killed_on_timeout_crash_eof_and_cancel() {
        let _serial = crate::PROCESS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for mode in ["child_hang", "child_crash", "child_eof", "child_cancel"] {
            let pid_file = std::env::temp_dir().join(format!(
                "polyorch-plugin-child-{mode}-{}-{}.pid",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let _ = std::fs::remove_file(&pid_file);
            let (mut cfg, amb) = plugin_face("adapter", mode, &[]);
            cfg.env.insert(
                "PLUGIN_CHILD_PID_FILE".into(),
                pid_file.to_string_lossy().into_owned(),
            );
            let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
            c.initialize(Duration::from_secs(2)).unwrap();
            let err = c
                .request("adapter/probe", json!({}), Duration::from_millis(50))
                .unwrap_err();
            let protocol = err
                .diagnostic
                .detail
                .as_ref()
                .and_then(|d| d.get("pluginProtocolCode"))
                .and_then(Value::as_i64);
            if mode == "child_hang" {
                assert_eq!(protocol, Some(ERR_TIMEOUT as i64));
            } else if mode == "child_cancel" {
                assert_eq!(protocol, Some(ERR_CANCELLED as i64));
            } else {
                assert_eq!(protocol, Some(ERR_CRASHED as i64));
            }
            let pid: i32 = std::fs::read_to_string(&pid_file)
                .unwrap_or_default()
                .trim()
                .parse()
                .unwrap_or_else(|_| panic!("missing child pid for {mode}"));
            wait_pid_dead(pid);
            drop(c);
            let _ = std::fs::remove_file(&pid_file);
        }
    }

    fn assert_protocol(err: &PolyError, expected: i32) {
        assert_eq!(
            err.diagnostic
                .detail
                .as_ref()
                .and_then(|d| d.get("pluginProtocolCode"))
                .and_then(Value::as_i64),
            Some(expected as i64),
            "{:?}",
            err.diagnostic
        );
    }

    #[test]
    fn negative_framing_versions_and_requests_through_core() {
        let _serial = crate::PROCESS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        // Unsupported protocol version selected by plugin.
        let (cfg, amb) = plugin_face("dependency", "bad_version", &[]);
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        let err = c.initialize(Duration::from_secs(2)).unwrap_err();
        assert_protocol(&err, ERR_UNSUPPORTED_VERSION);

        // Request before initialize is rejected locally.
        let (cfg, amb) = plugin_face("environment", "", &[]);
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        let err = c
            .request("env/probe", json!({}), Duration::from_secs(2))
            .unwrap_err();
        assert_protocol(&err, ERR_NOT_INITIALIZED);
        drop(c);

        // Framing violations from plugin stdout.
        for (face, mode, expected) in [
            ("execution", "malformed_json", ERR_PARSE),
            ("execution", "invalid_utf8", ERR_PARSE),
            ("execution", "embedded_newline", ERR_PARSE),
            ("execution", "batch_message", ERR_INVALID_REQUEST),
            ("adapter", "oversize", ERR_PROTOCOL_VIOLATION),
        ] {
            let (cfg, amb) = plugin_face(face, mode, &[]);
            let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
            c.initialize(Duration::from_secs(2)).unwrap();
            let err = c
                .request(
                    &format!(
                        "{}/probe",
                        if face == "execution" {
                            "exec"
                        } else {
                            "adapter"
                        }
                    ),
                    json!({}),
                    Duration::from_secs(3),
                )
                .unwrap_err();
            assert_protocol(&err, expected);
        }

        // Reverse request is answered MethodNotFound and the original request completes.
        let (cfg, amb) = plugin_face("adapter", "reverse_probe", &[]);
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        let result = c
            .request("adapter/probe", json!({}), Duration::from_secs(2))
            .unwrap();
        assert_eq!(result["reverseRejected"], true);
        c.shutdown().unwrap();

        // JSON-RPC error mapping on all four faces + unknown method/capability/params.
        let (cfg, amb) = plugin_face("adapter", "", &[]);
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        let err = c
            .request("adapter/unknown", json!({}), Duration::from_secs(2))
            .unwrap_err();
        assert_protocol(&err, ERR_METHOD_NOT_FOUND);
        let err = c
            .request("exec/probe", json!({}), Duration::from_secs(2))
            .unwrap_err();
        assert_protocol(&err, ERR_CAPABILITY_UNAVAILABLE);
        let err = c
            .request(
                "adapter/probe",
                json!({"__invalidParams": true}),
                Duration::from_secs(2),
            )
            .unwrap_err();
        assert_protocol(&err, ERR_INVALID_PARAMS);
        c.shutdown().unwrap();
    }

    #[test]
    fn shutdown_validation_errors_are_fatal() {
        let _serial = crate::PROCESS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for (mode, expected) in [
            ("shutdown_error", ERR_INTERNAL),
            ("shutdown_not_null", ERR_PROTOCOL_VIOLATION),
            ("shutdown_eof", ERR_CRASHED),
            ("exit_error", ERR_CRASHED),
            ("shutdown_hang", ERR_TIMEOUT),
        ] {
            let (cfg, amb) = plugin_face("environment", mode, &[]);
            let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
            c.initialize(Duration::from_secs(2)).unwrap();
            let err = c.shutdown().unwrap_err();
            assert_protocol(&err, expected);
        }
    }

    #[test]
    fn bad_error_data_is_redacted_and_scalar_validated() {
        let _serial = crate::PROCESS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (mut cfg, mut amb) = plugin_face("adapter", "error_bad_data", &[]);
        amb.insert("PLUGIN_TEST_SECRET".into(), "super-secret-value".into());
        cfg.secrets = vec!["PLUGIN_TEST_SECRET".into()];
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        let err = c
            .request("adapter/probe", json!({}), Duration::from_secs(2))
            .unwrap_err();
        let serialized = serde_json::to_string(&err.diagnostic).unwrap();
        assert!(!serialized.contains("super-secret-value"), "{serialized}");
        let detail = err.diagnostic.detail.unwrap();
        assert!(detail["pluginCode"].is_null());
        assert!(detail.get("retryable").is_none());
        let _ = c.shutdown();
    }

    #[test]
    fn stderr_is_captured_drained_bounded_and_redacted() {
        let _serial = crate::PROCESS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (mut cfg, mut amb) = plugin_face("adapter", "stderr_flood", &[]);
        amb.insert("PLUGIN_TEST_SECRET".into(), "super-secret-value".into());
        cfg.secrets = vec!["PLUGIN_TEST_SECRET".into()];
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        c.request("adapter/probe", json!({}), Duration::from_secs(5))
            .unwrap();
        c.shutdown().unwrap();
        let stderr = c.stderr_log();
        assert!(stderr.contains("stderr-start"));
        assert!(
            !stderr.contains("stderr-end"),
            "stderr cap was not exercised"
        );
        assert!(stderr.contains("<redacted:PLUGIN_TEST_SECRET>"));
        assert!(!stderr.contains("super-secret-value"));
        assert!(stderr.len() <= MAX_STDERR_BYTES + 64);
    }

    #[test]
    fn diagnostic_event_allowlist_drops_nested_spoof_fields() {
        let _serial = crate::PROCESS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (cfg, amb) = plugin_face("adapter", "spoof_diagnostic_nested", &[]);
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        c.request("adapter/probe", json!({}), Duration::from_secs(2))
            .unwrap();
        assert_eq!(c.events[0]["seq"], 0);
        assert_eq!(c.events[0]["source"], "plugin-reported");
        let diagnostic = &c.events[0]["event"]["diagnostic"];
        assert_eq!(diagnostic["pluginCode"], "E_PLUGIN");
        assert_eq!(diagnostic["severity"], "warning");
        assert_eq!(diagnostic["message"], "plugin warning");
        assert_eq!(diagnostic["help"], "fix it");
        for key in [
            "code",
            "exitCode",
            "digest",
            "outputs",
            "authoritative",
            "seq",
            "extra",
        ] {
            assert!(diagnostic.get(key).is_none(), "kept forbidden key {key}");
        }
        let _ = c.shutdown();
    }

    #[test]
    fn artifact_digest_recomputed_and_escape_rejected() {
        let _serial = crate::PROCESS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (cfg, amb) = plugin_face("adapter", "spoof_artifact_real", &[]);
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        c.request("adapter/probe", json!({}), Duration::from_secs(2))
            .unwrap();
        let event = &c.events[0]["event"];
        let artifact = &event["artifact"];
        assert_eq!(artifact["classification"], "core-computed");
        assert!(artifact.get("digestSource").is_none());
        let expected =
            digest_file(&repo_root().join("tests/fixtures/workspace-min/README.md")).unwrap();
        assert_eq!(artifact["digest"], expected);
        assert!(artifact.get("outputs").is_none());
        assert!(event.get("outputs").is_none());
        assert!(event.get("digests").is_none());
        let _ = c.shutdown();

        let (cfg, amb) = plugin_face("adapter", "spoof_artifact_escape", &[]);
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        let err = c
            .request("adapter/probe", json!({}), Duration::from_secs(2))
            .unwrap_err();
        assert_protocol(&err, ERR_PROTOCOL_VIOLATION);
        let _ = c.shutdown();
    }

    #[test]
    fn event_flood_is_bounded() {
        let _serial = crate::PROCESS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (cfg, amb) = plugin_face("adapter", "event_flood", &[]);
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &amb).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        let err = c
            .request("adapter/probe", json!({}), Duration::from_secs(5))
            .unwrap_err();
        assert_protocol(&err, ERR_PROTOCOL_VIOLATION);
        assert_eq!(c.events.len(), MAX_EVENTS);
    }

    #[test]
    fn secret_redaction_and_diagnostics_ownership() {
        let _serial = crate::PROCESS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (mut cfg, amb) = plugin("", &[]);
        cfg.env
            .insert("PLUGIN_TEST_SECRET".into(), "super-secret-value".into());
        let mut ambient = amb;
        ambient.insert("PLUGIN_TEST_SECRET".into(), "super-secret-value".into());
        cfg.secrets.push("PLUGIN_TEST_SECRET".into());
        let mut c = PluginClient::spawn(&repo_root(), &cfg, &ambient).unwrap();
        c.initialize(Duration::from_secs(2)).unwrap();
        let _ = c
            .request("adapter/probe", json!({}), Duration::from_secs(2))
            .unwrap();
        let serialized = serde_json::to_string(&c.events).unwrap();
        assert!(!serialized.contains("super-secret-value"));
        let _ = c.shutdown();
    }
}
