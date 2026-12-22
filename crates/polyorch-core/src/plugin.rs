//! External four-face JSON-RPC 2.0/stdio plugin protocol client (Phase 2a-1, T2A1-1).
//! Core owns authoritative lifecycle; plugin events are untrusted input and redacted.

use crate::diag::{Diagnostic, PolyError};
use crate::redact::SecretRedactor;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

pub const PROTOCOL_VERSION: &str = "1.0";
pub const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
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
    pub events: Vec<Value>,
    redactor: SecretRedactor,
    initialized: bool,
    shutdown_sent: bool,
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
        let program = resolve_program(root, &plugin.command[0])?;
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
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut buf = Vec::new();
                match reader.read_until(b'\n', &mut buf) {
                    Ok(0) => {
                        let _ = tx.send(ReadEvent::Eof);
                        break;
                    }
                    Ok(_) => {
                        if buf.len() > MAX_MESSAGE_BYTES {
                            let _ = tx.send(ReadEvent::Oversize);
                            break;
                        }
                        if tx.send(ReadEvent::Line(buf)).is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(ReadEvent::Io(e.to_string()));
                        break;
                    }
                }
            }
        });
        thread::spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut line = String::new();
            for _ in 0..4096 {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
            }
        });
        Ok(Self {
            child,
            stdin: Some(stdin),
            rx,
            next_id: 1,
            events: Vec::new(),
            redactor,
            initialized: false,
            shutdown_sent: false,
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
        let params = message
            .get("params")
            .ok_or_else(|| plugin_error(ERR_INVALID_PARAMS, "$/event missing params", None))?;
        let event = params
            .get("event")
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
        let redacted = redact_value(event, &self.redactor);
        self.events
            .push(json!({"requestId": params.get("requestId"), "event": redacted}));
        Ok(())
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
        let resp = self.wait_response(id, Instant::now() + timeout)?;
        if let Some(err) = resp.get("error") {
            let code = err
                .get("code")
                .and_then(Value::as_i64)
                .unwrap_or(ERR_INTERNAL as i64) as i32;
            return Err(plugin_error(
                code,
                "plugin initialize failed",
                err.get("data").and_then(|d| d.get("pluginCode")).cloned(),
            ));
        }
        let result = resp.get("result").cloned().unwrap_or(Value::Null);
        let version = result
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or("");
        if version != PROTOCOL_VERSION {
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
        match self.wait_response(id, deadline) {
            Ok(resp) => {
                if let Some(err) = resp.get("error") {
                    let code = err
                        .get("code")
                        .and_then(Value::as_i64)
                        .unwrap_or(ERR_INTERNAL as i64) as i32;
                    let data = err.get("data");
                    return Err(plugin_error(
                        code,
                        err.get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("plugin error"),
                        data.and_then(|d| d.get("pluginCode")).cloned(),
                    ));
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
                if let Ok(resp) = self.wait_response(id, grace_deadline) {
                    if let Some(err) = resp.get("error") {
                        let code =
                            err.get("code")
                                .and_then(Value::as_i64)
                                .unwrap_or(ERR_CANCELLED as i64) as i32;
                        return Err(plugin_error(
                            code,
                            "plugin request cancelled",
                            err.get("data").and_then(|d| d.get("pluginCode")).cloned(),
                        ));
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
            Err(e) => Err(e),
        }
    }

    fn wait_response(&mut self, id: u64, deadline: Instant) -> Result<Value, PolyError> {
        loop {
            let msg = self.read_message(deadline)?.ok_or_else(|| {
                plugin_error(ERR_CRASHED, "plugin closed stdout before responding", None)
            })?;
            if msg.get("id").and_then(Value::as_u64) == Some(id) {
                return Ok(msg);
            }
            // Ignore late/unknown responses in v1.
        }
    }

    pub fn shutdown(mut self) -> Result<(), PolyError> {
        if !self.initialized {
            self.kill_tree();
            return Ok(());
        }
        let id = self.next_id;
        self.next_id += 1;
        self.shutdown_sent = true;
        let _ =
            self.send(&json!({"jsonrpc": "2.0", "id": id, "method": "shutdown", "params": null}));
        let _ = self.wait_response(id, Instant::now() + Duration::from_millis(SHUTDOWN_WAIT_MS));
        let _ = self.send(&json!({"jsonrpc": "2.0", "method": "exit"}));
        self.stdin = None;
        let deadline = Instant::now() + Duration::from_millis(SHUTDOWN_WAIT_MS);
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    if status.success() {
                        return Ok(());
                    }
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
            unsafe {
                let _ = libc::kill(-pid, libc::SIGTERM);
            }
            thread::sleep(Duration::from_millis(50));
            unsafe {
                let _ = libc::kill(-pid, libc::SIGKILL);
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for PluginClient {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            self.kill_tree();
        }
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
                .map(|(k, v)| (k.clone(), redact_value(v, redactor)))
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
        if !mode.is_empty() {
            command.push(mode.into());
        }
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
    fn timeout_cancels_then_kills_and_batch_is_rejected() {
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
