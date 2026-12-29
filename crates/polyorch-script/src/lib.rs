//! Embedded pinned official Bellard QuickJS (`VERSION`) runner and host API.
//!
//! The runtime is a single per-task engine: host callbacks (logging, confined
//! filesystem, module resolution) are registered from Rust into the C shim.

mod redact;

use polyorch_core::fs::{validate_rel_path, CopyOptions, FsRoot, LinkMode, LinkOptions};
use polyorch_core::PolyError;
use redact::{redact_text, LogCollector};
use serde::{Deserialize, Serialize};
use std::borrow::Borrow;
use std::collections::BTreeMap;
use std::ffi::{CStr, CString};
use std::fs;
use std::io::{Read, Write};
use std::os::raw::{c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

pub const CODE_SCRIPT_FAILED: &str = "POLYORCH_TASK_SCRIPT_FAILED";
pub const CODE_SCRIPT_LIMIT_EXCEEDED: &str = "POLYORCH_TASK_SCRIPT_LIMIT_EXCEEDED";
pub const CODE_SCRIPT_MODULE_FORBIDDEN: &str = "POLYORCH_TASK_SCRIPT_MODULE_FORBIDDEN";
pub const CODE_SCRIPT_WRITE_FORBIDDEN: &str = "POLYORCH_TASK_SCRIPT_WRITE_FORBIDDEN";
pub const CODE_SCRIPT_ERROR: &str = "POLYORCH_TASK_SCRIPT_ERROR";
pub const CODE_LOG_LIMIT_EXCEEDED: &str = "POLYORCH_TASK_LOG_LIMIT_EXCEEDED";
pub const CODE_FS_ESCAPE: &str = "POLYORCH_TASK_FS_ESCAPE";
pub const CODE_FS_SPECIAL_FILE: &str = "POLYORCH_TASK_FS_SPECIAL_FILE";
pub const CODE_FS_MULTI_LINK: &str = "POLYORCH_TASK_FS_MULTI_LINK";
pub const CODE_TASK_CANCELLED: &str = "POLYORCH_TASK_CANCELLED";
pub const CODE_PROCESS_FORBIDDEN: &str = "POLYORCH_TASK_PROCESS_FORBIDDEN";
pub const CODE_PROCESS_FAILED: &str = "POLYORCH_TASK_PROCESS_FAILED";
pub const CODE_PROCESS_TIMEOUT: &str = "POLYORCH_TASK_PROCESS_TIMEOUT";
const PROCESS_OUTPUT_LIMIT: usize = 4 * 1024 * 1024;

#[repr(C)]
struct PoQjs {
    _private: [u8; 0],
}

type HostLogFn = extern "C" fn(*mut c_void, *const c_char, usize) -> c_int;
type HostFsFn = extern "C" fn(
    *mut c_void,
    *const c_char,
    usize,
    *const c_char,
    usize,
    *const c_char,
    usize,
    *const c_char,
    usize,
    c_int,
    c_int,
    *mut *mut c_char,
    *mut usize,
    *mut c_int,
    *mut *mut c_char,
    *mut *mut c_char,
) -> c_int;

type HostModuleCheckFn = extern "C" fn(
    *mut c_void,
    *const c_char,
    usize,
    *const c_char,
    usize,
    *mut *mut c_char,
    *mut *mut c_char,
    *mut *mut c_char,
) -> c_int;

type HostModuleLoadFn = extern "C" fn(
    *mut c_void,
    *const c_char,
    usize,
    *mut *mut c_char,
    *mut usize,
    *mut *mut c_char,
    *mut *mut c_char,
) -> c_int;

type HostProcessFn = extern "C" fn(
    *mut c_void,
    *const c_char,
    usize,
    *mut *mut c_char,
    *mut usize,
    *mut *mut c_char,
    *mut *mut c_char,
) -> c_int;

#[repr(C)]
struct PoHost {
    opaque: *mut c_void,
    log: Option<HostLogFn>,
    fs_op: Option<HostFsFn>,
    module_check: Option<HostModuleCheckFn>,
    module_load: Option<HostModuleLoadFn>,
    process_run: Option<HostProcessFn>,
}

extern "C" {
    fn po_qjs_version() -> *const c_char;
    fn po_qjs_new(memory_limit: usize, stack_limit: usize) -> *mut PoQjs;
    fn po_qjs_free(q: *mut PoQjs);
    fn po_qjs_eval(
        q: *mut PoQjs,
        src: *const c_char,
        len: usize,
        filename: *const c_char,
        out: *mut *mut c_char,
        err: *mut *mut c_char,
    ) -> c_int;
    fn po_qjs_eval_bridge(
        q: *mut PoQjs,
        src: *const c_char,
        len: usize,
        filename: *const c_char,
        out: *mut *mut c_char,
        err: *mut *mut c_char,
    ) -> c_int;
    fn po_qjs_free_str(p: *mut c_char);
    fn po_qjs_set_host(q: *mut PoQjs, host: *const PoHost);
    fn po_qjs_configure(
        q: *mut PoQjs,
        time_ms: u64,
        interrupt_ticks: u64,
        seed: u64,
        fixed_clock: u64,
        is_cancelled: Option<extern "C" fn(*mut c_void) -> c_int>,
        cancel_opaque: *mut c_void,
    );
    fn po_qjs_configure_loader(q: *mut PoQjs);
    fn po_qjs_install_api(
        q: *mut PoQjs,
        task_json: *const c_char,
        err_code: *mut *mut c_char,
        err_msg: *mut *mut c_char,
        err_stack: *mut *mut c_char,
    ) -> c_int;
    fn po_qjs_run_module(
        q: *mut PoQjs,
        source: *const c_char,
        len: usize,
        filename: *const c_char,
        err_code: *mut *mut c_char,
        err_msg: *mut *mut c_char,
        err_stack: *mut *mut c_char,
    ) -> c_int;
    fn malloc(size: usize) -> *mut c_void;
}

/// Embedded QuickJS snapshot version.
pub fn engine_version() -> &'static str {
    unsafe {
        CStr::from_ptr(po_qjs_version())
            .to_str()
            .unwrap_or("unknown")
    }
}

/// Minimal isolated QuickJS runtime retained for the Phase 0a eval seam.
pub struct Engine {
    raw: *mut PoQjs,
}

impl Engine {
    pub fn new(memory_limit: usize, stack_limit: usize) -> Result<Self, String> {
        let raw = unsafe { po_qjs_new(memory_limit, stack_limit) };
        if raw.is_null() {
            return Err("failed to create QuickJS runtime".to_string());
        }
        Ok(Self { raw })
    }

    pub fn eval(&mut self, source: &str, filename: &str) -> Result<String, String> {
        self.eval_inner(source, filename, false)
    }

    pub fn eval_bridge(&mut self, source: &str, filename: &str) -> Result<String, String> {
        self.eval_inner(source, filename, true)
    }

    fn eval_inner(&mut self, source: &str, filename: &str, bridge: bool) -> Result<String, String> {
        let src = CString::new(source).map_err(|_| "source contains NUL byte".to_string())?;
        let fname = CString::new(filename).map_err(|_| "filename contains NUL byte".to_string())?;
        let mut out: *mut c_char = ptr::null_mut();
        let mut err: *mut c_char = ptr::null_mut();
        let rc = unsafe {
            if bridge {
                po_qjs_eval_bridge(
                    self.raw,
                    src.as_ptr(),
                    source.len(),
                    fname.as_ptr(),
                    &mut out,
                    &mut err,
                )
            } else {
                po_qjs_eval(
                    self.raw,
                    src.as_ptr(),
                    source.len(),
                    fname.as_ptr(),
                    &mut out,
                    &mut err,
                )
            }
        };
        let result = if rc == 0 {
            Ok(unsafe { c_str_to_string(out) }.unwrap_or_default())
        } else {
            Err(unsafe { c_str_to_string(err) }.unwrap_or_else(|| "unsupported error".to_string()))
        };
        unsafe {
            if !out.is_null() {
                po_qjs_free_str(out);
            }
            if !err.is_null() {
                po_qjs_free_str(err);
            }
        }
        result
    }
}

unsafe fn c_str_to_string(p: *mut c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let s = CStr::from_ptr(p).to_string_lossy().into_owned();
    Some(s)
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { po_qjs_free(self.raw) };
    }
}

// The raw QuickJS handle is not synchronized; a single Engine is used by one thread.
unsafe impl Send for Engine {}

/// Resource limits for the embedded script runtime.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EngineOptions {
    #[serde(default = "default_memory_limit")]
    pub memory_limit: usize,
    #[serde(default = "default_stack_size")]
    pub stack_size: usize,
    #[serde(default = "default_time_ms")]
    pub time_ms: u64,
    /// Engine interrupt polls before aborting; QuickJS polls every 10,000
    /// bytecode ops on the pinned snapshot.
    #[serde(default = "default_interrupt_ticks")]
    pub interrupt_ticks: u64,
    #[serde(default = "default_log_buffer_bytes")]
    pub log_buffer_bytes: usize,
}

pub type ScriptLimits = EngineOptions;

fn default_memory_limit() -> usize {
    256 * 1024 * 1024
}
fn default_stack_size() -> usize {
    1024 * 1024
}
fn default_time_ms() -> u64 {
    60_000
}
fn default_interrupt_ticks() -> u64 {
    10_000_000
}
fn default_log_buffer_bytes() -> usize {
    16 * 1024 * 1024
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            memory_limit: default_memory_limit(),
            stack_size: default_stack_size(),
            time_ms: default_time_ms(),
            interrupt_ticks: default_interrupt_ticks(),
            log_buffer_bytes: default_log_buffer_bytes(),
        }
    }
}

/// Inputs for one isolated JavaScript task execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptTaskSpec {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub cwd: String,
    pub workspace_root: PathBuf,
    #[serde(default)]
    pub declared_outputs: Vec<String>,
    #[serde(default)]
    pub inputs: Vec<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub secret_names: Vec<String>,
    /// Host environment names the action allowlist permits process.run to pass.
    #[serde(default)]
    pub pass_env_names: Vec<String>,
    #[serde(default)]
    pub script_path: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub limits: EngineOptions,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub seed: u64,
    #[serde(default)]
    pub fixed_clock: u64,
}

impl Default for ScriptTaskSpec {
    fn default() -> Self {
        Self {
            id: String::new(),
            kind: String::new(),
            cwd: String::new(),
            workspace_root: PathBuf::new(),
            declared_outputs: Vec::new(),
            inputs: Vec::new(),
            args: Vec::new(),
            env: BTreeMap::new(),
            secret_names: Vec::new(),
            pass_env_names: Vec::new(),
            script_path: String::new(),
            source: None,
            limits: EngineOptions::default(),
            permissions: Vec::new(),
            seed: 0,
            fixed_clock: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ScriptDiagnostic {
    pub code: String,
    pub severity: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ScriptMetadata {
    pub engine_version: String,
    pub seed: u64,
    pub fixed_clock: u64,
    pub platform: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ScriptResult {
    pub exit_code: i32,
    pub logs: Vec<String>,
    pub diagnostics: Vec<ScriptDiagnostic>,
    pub metadata: ScriptMetadata,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ScriptError {
    pub code: String,
    pub message: String,
    pub stack: String,
    pub exit_code: i32,
    pub logs: Vec<String>,
    pub diagnostics: Vec<ScriptDiagnostic>,
    pub metadata: ScriptMetadata,
}

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for ScriptError {}

struct ScriptFailure {
    code: String,
    message: String,
}

impl ScriptFailure {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

fn platform_id() -> String {
    let os = std::env::consts::OS;
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    format!("{os}-{arch}")
}

unsafe fn alloc_c(bytes: &[u8]) -> *mut c_char {
    let raw = malloc(bytes.len() + 1) as *mut u8;
    if raw.is_null() {
        return ptr::null_mut();
    }
    if !bytes.is_empty() {
        ptr::copy_nonoverlapping(bytes.as_ptr(), raw, bytes.len());
    }
    *raw.add(bytes.len()) = 0;
    raw as *mut c_char
}

unsafe fn set_c_error(
    err_code: *mut *mut c_char,
    err_msg: *mut *mut c_char,
    code: &str,
    msg: &str,
) -> c_int {
    if !err_code.is_null() {
        *err_code = alloc_c(code.as_bytes());
    }
    if !err_msg.is_null() {
        *err_msg = alloc_c(msg.as_bytes());
    }
    1
}

unsafe fn slice_bytes<'a>(p: *const c_char, len: usize) -> &'a [u8] {
    if p.is_null() || len == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(p as *const u8, len)
    }
}

unsafe fn slice_str<'a>(
    p: *const c_char,
    len: usize,
    what: &str,
) -> Result<&'a str, ScriptFailure> {
    std::str::from_utf8(slice_bytes(p, len))
        .map_err(|_| ScriptFailure::new(CODE_SCRIPT_FAILED, format!("invalid UTF-8 {what}")))
}

unsafe fn set_out_bytes(
    out_data: *mut *mut c_char,
    out_len: *mut usize,
    out_kind: *mut c_int,
    bytes: &[u8],
    kind: c_int,
) {
    if !out_data.is_null() {
        *out_data = alloc_c(bytes);
    }
    if !out_len.is_null() {
        *out_len = bytes.len();
    }
    if !out_kind.is_null() {
        *out_kind = kind;
    }
}

struct HostState {
    root: FsRoot,
    declared_outputs: Vec<String>,
    logs: Option<LogCollector>,
    log_exceeded: bool,
    permissions: Vec<String>,
    env: BTreeMap<String, String>,
    secret_names: Vec<String>,
    pass_env_names: Vec<String>,
    secrets: Vec<(String, String)>,
    cancel: *const AtomicBool,
    default_timeout_ms: u64,
}

impl HostState {
    fn is_declared_output(&self, rel: &str) -> bool {
        self.declared_outputs.iter().any(|out| {
            if out == "." {
                return true;
            }
            rel == out || rel.starts_with(&format!("{out}/"))
        })
    }

    fn require_output(&self, rel: &str) -> Result<(), ScriptFailure> {
        if self.is_declared_output(rel) {
            Ok(())
        } else {
            Err(ScriptFailure::new(
                CODE_SCRIPT_WRITE_FORBIDDEN,
                format!("write outside declared outputs: '{rel}'"),
            ))
        }
    }

    fn process_run(&self, request_json: &str) -> Result<serde_json::Value, ScriptFailure> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields, rename_all = "camelCase")]
        struct ProcessRequest {
            program: String,
            #[serde(default)]
            args: Vec<String>,
            #[serde(default)]
            cwd: Option<String>,
            #[serde(default)]
            env: BTreeMap<String, String>,
            #[serde(default)]
            pass_env: Vec<String>,
            #[serde(default)]
            secrets: Vec<String>,
            #[serde(default)]
            timeout_ms: Option<u64>,
        }
        if !self.permissions.iter().any(|p| p == "process") {
            return Err(ScriptFailure::new(
                CODE_PROCESS_FORBIDDEN,
                "process capability is not permitted for this script",
            ));
        }
        let request: ProcessRequest = serde_json::from_str(request_json).map_err(|e| {
            ScriptFailure::new(CODE_PROCESS_FAILED, format!("invalid process request: {e}"))
        })?;
        if request.program.is_empty() || request.program.contains('\0') {
            return Err(ScriptFailure::new(
                CODE_PROCESS_FAILED,
                "process program must be a non-empty string without NUL",
            ));
        }
        for arg in &request.args {
            if arg.contains('\0') {
                return Err(ScriptFailure::new(
                    CODE_PROCESS_FAILED,
                    "process arguments must not contain NUL",
                ));
            }
        }
        let cwd_rel = normalize_rel(request.cwd.as_deref().unwrap_or("."))?;
        let resolved_cwd = self.resolve_follow(&cwd_rel)?;
        let cwd_abs = self.root.root_path().join(&resolved_cwd);
        let cwd_stat = self.root.stat(&resolved_cwd).map_err(poly_failure)?;
        if !cwd_stat.is_dir() {
            return Err(ScriptFailure::new(
                CODE_PROCESS_FAILED,
                format!("process cwd is not a directory: `{cwd_rel}`"),
            ));
        }
        let mut env = self.env.clone();
        for (key, value) in &request.env {
            if !is_env_var_name(key) {
                return Err(ScriptFailure::new(
                    CODE_PROCESS_FAILED,
                    format!("invalid process env variable name `{key}`"),
                ));
            }
            if value.contains('\0') {
                return Err(ScriptFailure::new(
                    CODE_PROCESS_FAILED,
                    format!("process env value for `{key}` contains NUL"),
                ));
            }
            env.insert(key.clone(), value.clone());
        }
        for name in &request.pass_env {
            if !is_env_var_name(name) {
                return Err(ScriptFailure::new(
                    CODE_PROCESS_FAILED,
                    format!("invalid pass_env variable name `{name}`"),
                ));
            }
            if !self.pass_env_names.iter().any(|allowed| allowed == name) {
                return Err(ScriptFailure::new(
                    CODE_PROCESS_FORBIDDEN,
                    format!("pass_env variable `{name}` is not in the action allowlist"),
                ));
            }
            let value = self.env.get(name).cloned().ok_or_else(|| {
                ScriptFailure::new(
                    "POLYORCH_TASK_PASS_ENV_MISSING",
                    format!("pass_env variable `{name}` has no value"),
                )
            })?;
            env.insert(name.clone(), value);
        }
        for name in &request.secrets {
            if !is_env_var_name(name) {
                return Err(ScriptFailure::new(
                    CODE_PROCESS_FAILED,
                    format!("invalid secret name `{name}`"),
                ));
            }
            if !self.secret_names.iter().any(|n| n == name) {
                return Err(ScriptFailure::new(
                    "POLYORCH_TASK_SECRET_MISSING",
                    format!("secret `{name}` is not available in the script allowlist"),
                ));
            }
            let value = self.env.get(name).cloned().ok_or_else(|| {
                ScriptFailure::new(
                    "POLYORCH_TASK_SECRET_MISSING",
                    format!("secret `{name}` has no value"),
                )
            })?;
            env.insert(name.clone(), value);
        }
        for (key, value) in &env {
            if value.contains('\0') {
                return Err(ScriptFailure::new(
                    CODE_PROCESS_FAILED,
                    format!("environment value for `{key}` contains NUL"),
                ));
            }
        }
        let program_path = resolve_process_program(&request.program, &env, &cwd_abs)?;
        let mut command = std::process::Command::new(&program_path);
        command
            .args(&request.args)
            .current_dir(&cwd_abs)
            .env_clear()
            .envs(&env)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command.spawn().map_err(|e| {
            ScriptFailure::new(
                CODE_PROCESS_FAILED,
                format!("failed to spawn `{}`: {e}", request.program),
            )
        })?;
        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();
        let stdout_thread = std::thread::spawn(move || {
            stdout_pipe
                .map(|pipe| read_bounded(pipe, PROCESS_OUTPUT_LIMIT))
                .unwrap_or_default()
        });
        let stderr_thread = std::thread::spawn(move || {
            stderr_pipe
                .map(|pipe| read_bounded(pipe, PROCESS_OUTPUT_LIMIT))
                .unwrap_or_default()
        });
        let limit_ms = self.default_timeout_ms.max(1);
        let timeout_ms = request.timeout_ms.unwrap_or(limit_ms).clamp(1, limit_ms);
        let started = std::time::Instant::now();
        let mut status = None;
        let mut cancelled = false;
        let mut timed_out = false;
        loop {
            match child.try_wait() {
                Ok(Some(done)) => {
                    status = Some(done);
                    break;
                }
                Ok(None) => {}
                Err(e) => {
                    return Err(ScriptFailure::new(
                        CODE_PROCESS_FAILED,
                        format!("failed to wait for `{}`: {e}", request.program),
                    ))
                }
            }
            cancelled = !self.cancel.is_null() && unsafe { (&*self.cancel).load(Ordering::SeqCst) };
            timed_out = started.elapsed() >= std::time::Duration::from_millis(timeout_ms);
            if cancelled || timed_out {
                #[cfg(unix)]
                unsafe {
                    extern "C" {
                        fn kill(pid: i32, sig: i32) -> i32;
                    }
                    let _ = kill(-(child.id() as i32), 9);
                }
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (stdout_bytes, stdout_truncated) = stdout_thread.join().unwrap_or_default();
        let (stderr_bytes, stderr_truncated) = stderr_thread.join().unwrap_or_default();
        if cancelled {
            return Err(ScriptFailure::new(
                CODE_TASK_CANCELLED,
                "process execution cancelled",
            ));
        }
        if timed_out {
            return Err(ScriptFailure::new(
                CODE_PROCESS_TIMEOUT,
                format!("process `{}` timed out", request.program),
            ));
        }
        let redact = |bytes: Vec<u8>| -> String {
            let text = String::from_utf8_lossy(&bytes);
            redact_text(&self.secrets, &text)
        };
        let stdout = redact(stdout_bytes);
        let stderr = redact(stderr_bytes);
        let exit_code = status.and_then(|s| s.code()).unwrap_or(-1);
        let success = status.map(|s| s.success()).unwrap_or(false);
        Ok(serde_json::json!({
            "code": exit_code,
            "success": success,
            "stdout": stdout,
            "stderr": stderr,
            "stdoutTruncated": stdout_truncated,
            "stderrTruncated": stderr_truncated,
        }))
    }

    fn split_last_rel(rel: &str) -> Result<(&str, &str), ScriptFailure> {
        if rel == "." {
            return Err(ScriptFailure::new(
                CODE_SCRIPT_FAILED,
                "operation requires a path below the workspace root",
            ));
        }
        match rel.rsplit_once('/') {
            Some((parent, name)) => Ok((parent, name)),
            None => Ok(("", rel)),
        }
    }

    fn ensure_parent_dir(&self, rel: &str) -> Result<(), ScriptFailure> {
        let (parent_rel, _) = Self::split_last_rel(rel)?;
        if !parent_rel.is_empty() && parent_rel != "." {
            self.root.mkdir(parent_rel, true).map_err(poly_failure)?;
        }
        Ok(())
    }

    /// Resolve in-workspace symlink hops lexically before handing the path to
    /// `FsRoot`; the actual data access is still fd-relative and confined.
    fn resolve_follow(&self, rel: &str) -> Result<String, ScriptFailure> {
        let mut current = normalize_rel(rel)?;
        for _ in 0..40 {
            if current == "." {
                return Ok(current);
            }
            let st = self.root.stat(&current).map_err(poly_failure)?;
            if !st.is_symlink() {
                return Ok(current);
            }
            let link_path = self.root.root_path().join(&current);
            let target = fs::read_link(&link_path).map_err(|e| {
                ScriptFailure::new(
                    CODE_FS_ESCAPE,
                    format!("cannot resolve symlink '{current}': {e}"),
                )
            })?;
            let target_str = target.to_str().ok_or_else(|| {
                ScriptFailure::new(
                    CODE_FS_ESCAPE,
                    format!("symlink target is not UTF-8: '{current}'"),
                )
            })?;
            if target_str.starts_with('/') || target_str.contains('\0') {
                return Err(ScriptFailure::new(
                    CODE_FS_ESCAPE,
                    format!("symlink escapes workspace: '{current}'"),
                ));
            }
            let parent = current.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
            let mut parts: Vec<&str> = if parent.is_empty() {
                Vec::new()
            } else {
                parent.split('/').collect()
            };
            for comp in target_str.split('/') {
                match comp {
                    "" | "." => {}
                    ".." => {
                        if parts.pop().is_none() {
                            return Err(ScriptFailure::new(
                                CODE_FS_ESCAPE,
                                format!("symlink escapes workspace: '{current}'"),
                            ));
                        }
                    }
                    other => parts.push(other),
                }
            }
            current = if parts.is_empty() {
                ".".to_string()
            } else {
                parts.join("/")
            };
        }
        Err(ScriptFailure::new(
            CODE_FS_ESCAPE,
            format!("too many symlink levels: '{rel}'"),
        ))
    }

    fn read_file_bytes(&self, rel: &str) -> Result<Vec<u8>, ScriptFailure> {
        let resolved = self.resolve_follow(rel)?;
        self.root.read_file(&resolved).map_err(poly_failure)
    }

    fn resolve_module(&self, base: &str, spec: &str) -> Result<String, ScriptFailure> {
        let forbidden = |msg: String| ScriptFailure::new(CODE_SCRIPT_MODULE_FORBIDDEN, msg);
        if spec.is_empty() || spec.contains('\0') || spec.contains('\\') {
            return Err(forbidden("invalid module specifier".to_string()));
        }
        if spec.starts_with('/') || Path::new(spec).is_absolute() {
            return Err(forbidden(
                "absolute module specifier is not allowed".to_string(),
            ));
        }
        if !spec.starts_with("./") {
            return Err(forbidden(format!(
                "module specifier must be relative ('./...'): '{spec}'"
            )));
        }
        let base_norm = normalize_rel(base)
            .map_err(|e| forbidden(format!("invalid module base: {}", e.message)))?;
        if base_norm == "." || base_norm.split('/').any(|c| c == "..") {
            return Err(forbidden("invalid module base path".to_string()));
        }
        let mut parts: Vec<String> = base_norm.split('/').map(str::to_string).collect();
        parts.pop();
        for comp in spec.split('/') {
            match comp {
                "" | "." => {}
                ".." => {
                    return Err(forbidden(
                        "parent traversal in module specifier is not allowed".to_string(),
                    ))
                }
                "node_modules" => {
                    return Err(forbidden(
                        "node_modules imports are not allowed".to_string(),
                    ))
                }
                other => parts.push(other.to_string()),
            }
        }
        if parts.is_empty() || parts.iter().any(|c| c == "node_modules" || c == "..") {
            return Err(forbidden("invalid module path".to_string()));
        }
        let last = parts.last().map(String::as_str).unwrap_or("");
        if last == ".js" || last == ".mjs" || !(last.ends_with(".js") || last.ends_with(".mjs")) {
            return Err(forbidden(
                "only .js and .mjs modules are allowed".to_string(),
            ));
        }
        let rel = parts.join("/");
        let resolved = self
            .resolve_follow(&rel)
            .map_err(|e| forbidden(format!("module rejected '{rel}': {}", e.message)))?;
        let st = self.root.stat(&resolved).map_err(|e| {
            forbidden(format!(
                "module not found '{rel}': {}",
                e.diagnostic.message
            ))
        })?;
        if !st.is_file() {
            return Err(forbidden(format!("module is not a regular file: '{rel}'")));
        }
        Ok(rel)
    }

    fn read_module_source(&self, rel: &str) -> Result<Vec<u8>, ScriptFailure> {
        let normalize_error = |e: ScriptFailure| {
            ScriptFailure::new(
                CODE_SCRIPT_MODULE_FORBIDDEN,
                format!("module path rejected: {}", e.message),
            )
        };
        let norm = normalize_rel(rel).map_err(normalize_error)?;
        if norm == "." || norm.split('/').any(|c| c == ".." || c == "node_modules") {
            return Err(ScriptFailure::new(
                CODE_SCRIPT_MODULE_FORBIDDEN,
                "module path is not allowed",
            ));
        }
        let resolved = self
            .resolve_follow(&norm)
            .map_err(|e| ScriptFailure::new(CODE_SCRIPT_MODULE_FORBIDDEN, e.message))?;
        let st = self.root.stat(&resolved).map_err(|e| {
            ScriptFailure::new(
                CODE_SCRIPT_MODULE_FORBIDDEN,
                format!("cannot stat module '{norm}': {}", e.diagnostic.message),
            )
        })?;
        if !st.is_file() {
            return Err(ScriptFailure::new(
                CODE_SCRIPT_MODULE_FORBIDDEN,
                format!("module is not a regular file: '{norm}'"),
            ));
        }
        self.root.read_file(&resolved).map_err(|e| {
            ScriptFailure::new(
                CODE_SCRIPT_MODULE_FORBIDDEN,
                format!("cannot read module '{norm}': {}", e.diagnostic.message),
            )
        })
    }

    fn fs_dispatch(
        &mut self,
        op: &str,
        p1: &str,
        p2: &str,
        data: &[u8],
        flags: c_int,
    ) -> Result<(Vec<u8>, c_int), ScriptFailure> {
        match op {
            "readFile" => {
                let rel = normalize_rel(p1)?;
                let bytes = self.read_file_bytes(&rel)?;
                if flags & 1 != 0 {
                    Ok((bytes, 1))
                } else {
                    let text = String::from_utf8(bytes).map_err(|_| {
                        ScriptFailure::new(
                            CODE_SCRIPT_FAILED,
                            format!("file is not valid UTF-8: '{rel}'"),
                        )
                    })?;
                    Ok((text.into_bytes(), 0))
                }
            }
            "writeFile" => {
                let rel = normalize_rel(p1)?;
                self.require_output(&rel)?;
                self.ensure_parent_dir(&rel)?;
                self.root.write_file(&rel, data).map_err(poly_failure)?;
                Ok((Vec::new(), 3))
            }
            "mkdir" => {
                let rel = normalize_rel(p1)?;
                self.require_output(&rel)?;
                self.root
                    .mkdir(&rel, flags & 2 != 0)
                    .map_err(poly_failure)?;
                Ok((Vec::new(), 3))
            }
            "readDir" => {
                let rel = normalize_rel(p1)?;
                let entries = self.root.read_dir(&rel).map_err(poly_failure)?;
                let names: Vec<String> = entries.into_iter().map(|e| e.name).collect();
                let json = serde_json::to_vec(&names).map_err(|e| {
                    ScriptFailure::new(CODE_SCRIPT_FAILED, format!("serialize readDir: {e}"))
                })?;
                Ok((json, 2))
            }
            "stat" => {
                let rel = normalize_rel(p1)?;
                let st = self.root.stat(&rel).map_err(poly_failure)?;
                let is_symlink = st.is_symlink();
                let json = serde_json::json!({
                    "isFile": st.is_file(),
                    "isDirectory": st.is_dir(),
                    "isSymbolicLink": is_symlink,
                    "isSymlink": is_symlink,
                    "size": st.size,
                    "mode": st.mode,
                });
                Ok((
                    serde_json::to_vec(&json).map_err(|e| {
                        ScriptFailure::new(CODE_SCRIPT_FAILED, format!("serialize stat: {e}"))
                    })?,
                    2,
                ))
            }
            "remove" => {
                let rel = normalize_rel(p1)?;
                self.require_output(&rel)?;
                if flags & 2 != 0 {
                    self.root.remove_dir_all(&rel).map_err(poly_failure)?;
                } else {
                    self.root.remove(&rel).map_err(poly_failure)?;
                }
                Ok((Vec::new(), 3))
            }
            "rename" => {
                let from_rel = normalize_rel(p1)?;
                let to_rel = normalize_rel(p2)?;
                self.require_output(&from_rel)?;
                self.require_output(&to_rel)?;
                self.ensure_parent_dir(&to_rel)?;
                let replace = flags & 1 != 0;
                self.root
                    .rename(&from_rel, &to_rel, replace)
                    .map_err(poly_failure)?;
                Ok((Vec::new(), 3))
            }
            "copy" => {
                let from_rel = normalize_rel(p1)?;
                let to_rel = normalize_rel(p2)?;
                self.require_output(&to_rel)?;
                self.ensure_parent_dir(&to_rel)?;
                let replace = flags & 1 != 0;
                let options = CopyOptions::new([from_rel], to_rel).replace(replace);
                self.root.copy(&options).map_err(poly_failure)?;
                Ok((Vec::new(), 3))
            }
            "link" => {
                let from_rel = normalize_rel(p1)?;
                let to_rel = normalize_rel(p2)?;
                self.require_output(&to_rel)?;
                self.ensure_parent_dir(&to_rel)?;
                let mode = if flags & 4 != 0 {
                    LinkMode::Symlink
                } else {
                    LinkMode::Hardlink
                };
                let replace = flags & 1 != 0;
                let options = LinkOptions::new(mode, from_rel, to_rel).replace(replace);
                self.root.link(&options).map_err(poly_failure)?;
                Ok((Vec::new(), 3))
            }
            other => Err(ScriptFailure::new(
                CODE_SCRIPT_FAILED,
                format!("unknown host fs operation '{other}'"),
            )),
        }
    }
}

fn is_env_var_name(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first == '_' || first.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
}

fn read_bounded(mut reader: impl Read, limit: usize) -> (Vec<u8>, bool) {
    let mut out = Vec::new();
    let mut truncated = false;
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let remaining = limit.saturating_sub(out.len());
                if remaining > 0 {
                    let take = n.min(remaining);
                    out.extend_from_slice(&buf[..take]);
                }
                if n > remaining {
                    truncated = true;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    (out, truncated)
}

fn resolve_process_program(
    program: &str,
    env: &BTreeMap<String, String>,
    cwd: &Path,
) -> Result<PathBuf, ScriptFailure> {
    if program.contains('/') {
        let path = if Path::new(program).is_absolute() {
            PathBuf::from(program)
        } else {
            cwd.join(program)
        };
        if is_executable(&path) {
            return Ok(path);
        }
        return Err(ScriptFailure::new(
            CODE_PROCESS_FAILED,
            format!("process program is not executable: `{program}`"),
        ));
    }
    let path_var = env.get("PATH").ok_or_else(|| {
        ScriptFailure::new(
            CODE_PROCESS_FAILED,
            format!("cannot resolve `{program}`: PATH is not present in the clean environment"),
        )
    })?;
    for dir in path_var.split(':') {
        if dir.is_empty() {
            continue;
        }
        let candidate = Path::new(dir).join(program);
        if is_executable(&candidate) {
            return Ok(candidate);
        }
    }
    Err(ScriptFailure::new(
        CODE_PROCESS_FAILED,
        format!("`{program}` was not found on PATH"),
    ))
}

fn is_executable(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                meta.permissions().mode() & 0o111 != 0
            }
            #[cfg(not(unix))]
            {
                true
            }
        }
        _ => false,
    }
}

fn poly_failure(err: PolyError) -> ScriptFailure {
    ScriptFailure::new(err.code(), err.diagnostic.message.clone())
}

fn normalize_rel(raw: &str) -> Result<String, ScriptFailure> {
    if raw.is_empty() {
        return Err(ScriptFailure::new(CODE_FS_ESCAPE, "empty path"));
    }
    let comps = validate_rel_path(raw).map_err(poly_failure)?;
    if comps.is_empty() {
        Ok(".".to_string())
    } else {
        Ok(comps.join("/"))
    }
}

fn normalize_entry_path(raw: &str) -> Result<String, ScriptFailure> {
    let forbidden = |msg: String| ScriptFailure::new(CODE_SCRIPT_MODULE_FORBIDDEN, msg);
    if raw.is_empty() || raw.contains('\0') || raw.contains('\\') {
        return Err(forbidden("invalid script path".to_string()));
    }
    if raw.starts_with('/') || Path::new(raw).is_absolute() {
        return Err(forbidden(
            "script path must be workspace-relative".to_string(),
        ));
    }
    let rel =
        normalize_rel(raw).map_err(|e| forbidden(format!("invalid script path: {}", e.message)))?;
    if rel == "." || rel.split('/').any(|c| c == ".." || c == "node_modules") {
        return Err(forbidden("script path is not allowed".to_string()));
    }
    let last = rel.rsplit('/').next().unwrap_or("");
    if last == ".js" || last == ".mjs" || !(last.ends_with(".js") || last.ends_with(".mjs")) {
        return Err(forbidden("script must be a .js or .mjs module".to_string()));
    }
    Ok(rel)
}

extern "C" fn host_log_cb(opaque: *mut c_void, msg: *const c_char, len: usize) -> c_int {
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if opaque.is_null() {
            return 1;
        }
        let state = unsafe { &mut *(opaque as *mut HostState) };
        let bytes = unsafe { slice_bytes(msg, len) };
        let text = String::from_utf8_lossy(bytes);
        let ok = match state.logs.as_mut() {
            Some(logs) => logs.push_message(&text),
            None => true,
        };
        if !ok {
            state.log_exceeded = true;
            return 1;
        }
        0
    }));
    run.unwrap_or(1)
}

extern "C" fn host_fs_cb(
    opaque: *mut c_void,
    op: *const c_char,
    op_len: usize,
    p1: *const c_char,
    p1_len: usize,
    p2: *const c_char,
    p2_len: usize,
    data: *const c_char,
    data_len: usize,
    _data_is_bytes: c_int,
    flags: c_int,
    out_data: *mut *mut c_char,
    out_len: *mut usize,
    out_kind: *mut c_int,
    err_code: *mut *mut c_char,
    err_msg: *mut *mut c_char,
) -> c_int {
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if !out_data.is_null() {
            *out_data = ptr::null_mut();
        }
        if !out_len.is_null() {
            *out_len = 0;
        }
        if !out_kind.is_null() {
            *out_kind = 0;
        }
        if !err_code.is_null() {
            *err_code = ptr::null_mut();
        }
        if !err_msg.is_null() {
            *err_msg = ptr::null_mut();
        }
        if opaque.is_null() {
            return set_c_error(
                err_code,
                err_msg,
                CODE_SCRIPT_FAILED,
                "host state unavailable",
            );
        }
        let state = &mut *(opaque as *mut HostState);
        let op_s = match slice_str(op, op_len, "operation") {
            Ok(s) => s,
            Err(e) => return set_c_error(err_code, err_msg, &e.code, &e.message),
        };
        let p1_s = match slice_str(p1, p1_len, "path") {
            Ok(s) => s,
            Err(e) => return set_c_error(err_code, err_msg, &e.code, &e.message),
        };
        let p2_s = if p2.is_null() || p2_len == 0 {
            ""
        } else {
            match slice_str(p2, p2_len, "path") {
                Ok(s) => s,
                Err(e) => return set_c_error(err_code, err_msg, &e.code, &e.message),
            }
        };
        let data_s = slice_bytes(data, data_len);
        match state.fs_dispatch(op_s, p1_s, p2_s, data_s, flags) {
            Ok((bytes, kind)) => {
                set_out_bytes(out_data, out_len, out_kind, &bytes, kind);
                0
            }
            Err(e) => set_c_error(err_code, err_msg, &e.code, &e.message),
        }
    }));
    run.unwrap_or_else(|_| unsafe {
        set_c_error(
            err_code,
            err_msg,
            CODE_SCRIPT_FAILED,
            "internal host filesystem panic",
        )
    })
}

extern "C" fn host_process_cb(
    opaque: *mut c_void,
    request: *const c_char,
    request_len: usize,
    out_json: *mut *mut c_char,
    out_len: *mut usize,
    err_code: *mut *mut c_char,
    err_msg: *mut *mut c_char,
) -> c_int {
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if !out_json.is_null() {
            *out_json = ptr::null_mut();
        }
        if !out_len.is_null() {
            *out_len = 0;
        }
        if !err_code.is_null() {
            *err_code = ptr::null_mut();
        }
        if !err_msg.is_null() {
            *err_msg = ptr::null_mut();
        }
        if opaque.is_null() {
            return set_c_error(
                err_code,
                err_msg,
                CODE_PROCESS_FAILED,
                "host state unavailable",
            );
        }
        let state = &*(opaque as *const HostState);
        let request_s = match slice_str(request, request_len, "process request") {
            Ok(s) => s,
            Err(e) => return set_c_error(err_code, err_msg, &e.code, &e.message),
        };
        match state.process_run(request_s) {
            Ok(value) => {
                let text = serde_json::to_vec(&value).unwrap_or_else(|_| b"null".to_vec());
                if !out_json.is_null() {
                    *out_json = alloc_c(&text);
                }
                if !out_len.is_null() {
                    *out_len = text.len();
                }
                0
            }
            Err(e) => set_c_error(err_code, err_msg, &e.code, &e.message),
        }
    }));
    run.unwrap_or_else(|_| unsafe {
        set_c_error(
            err_code,
            err_msg,
            CODE_PROCESS_FAILED,
            "internal process panic",
        )
    })
}

extern "C" fn host_module_check_cb(
    opaque: *mut c_void,
    base: *const c_char,
    base_len: usize,
    name: *const c_char,
    name_len: usize,
    out_canonical: *mut *mut c_char,
    err_code: *mut *mut c_char,
    err_msg: *mut *mut c_char,
) -> c_int {
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if !out_canonical.is_null() {
            *out_canonical = ptr::null_mut();
        }
        if !err_code.is_null() {
            *err_code = ptr::null_mut();
        }
        if !err_msg.is_null() {
            *err_msg = ptr::null_mut();
        }
        if opaque.is_null() {
            return set_c_error(
                err_code,
                err_msg,
                CODE_SCRIPT_MODULE_FORBIDDEN,
                "host state unavailable",
            );
        }
        let state = &mut *(opaque as *mut HostState);
        let base_s = match slice_str(base, base_len, "module base") {
            Ok(s) => s,
            Err(e) => return set_c_error(err_code, err_msg, &e.code, &e.message),
        };
        let name_s = match slice_str(name, name_len, "module name") {
            Ok(s) => s,
            Err(e) => return set_c_error(err_code, err_msg, &e.code, &e.message),
        };
        match state.resolve_module(base_s, name_s) {
            Ok(canon) => {
                if !out_canonical.is_null() {
                    *out_canonical = alloc_c(canon.as_bytes());
                }
                0
            }
            Err(e) => set_c_error(err_code, err_msg, &e.code, &e.message),
        }
    }));
    run.unwrap_or_else(|_| unsafe {
        set_c_error(
            err_code,
            err_msg,
            CODE_SCRIPT_MODULE_FORBIDDEN,
            "internal module resolver panic",
        )
    })
}

extern "C" fn host_module_load_cb(
    opaque: *mut c_void,
    path: *const c_char,
    path_len: usize,
    out_source: *mut *mut c_char,
    out_len: *mut usize,
    err_code: *mut *mut c_char,
    err_msg: *mut *mut c_char,
) -> c_int {
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if !out_source.is_null() {
            *out_source = ptr::null_mut();
        }
        if !out_len.is_null() {
            *out_len = 0;
        }
        if !err_code.is_null() {
            *err_code = ptr::null_mut();
        }
        if !err_msg.is_null() {
            *err_msg = ptr::null_mut();
        }
        if opaque.is_null() {
            return set_c_error(
                err_code,
                err_msg,
                CODE_SCRIPT_MODULE_FORBIDDEN,
                "host state unavailable",
            );
        }
        let state = &mut *(opaque as *mut HostState);
        let path_s = match slice_str(path, path_len, "module path") {
            Ok(s) => s,
            Err(e) => return set_c_error(err_code, err_msg, &e.code, &e.message),
        };
        match state.read_module_source(path_s) {
            Ok(src) => {
                if !out_source.is_null() {
                    *out_source = alloc_c(&src);
                }
                if !out_len.is_null() {
                    *out_len = src.len();
                }
                0
            }
            Err(e) => set_c_error(err_code, err_msg, &e.code, &e.message),
        }
    }));
    run.unwrap_or_else(|_| unsafe {
        set_c_error(
            err_code,
            err_msg,
            CODE_SCRIPT_MODULE_FORBIDDEN,
            "internal module loader panic",
        )
    })
}

extern "C" fn cancel_cb(opaque: *mut c_void) -> c_int {
    if opaque.is_null() {
        return 0;
    }
    let flag = unsafe { &*(opaque as *const AtomicBool) };
    if flag.load(Ordering::Relaxed) {
        1
    } else {
        0
    }
}

struct RawEngine {
    raw: *mut PoQjs,
}

impl RawEngine {
    fn new(memory_limit: usize, stack_limit: usize) -> Option<Self> {
        let raw = unsafe { po_qjs_new(memory_limit, stack_limit) };
        if raw.is_null() {
            None
        } else {
            Some(Self { raw })
        }
    }
}

impl Drop for RawEngine {
    fn drop(&mut self) {
        unsafe { po_qjs_free(self.raw) };
    }
}

unsafe fn take_output_string(p: *mut c_char) -> Option<String> {
    if p.is_null() {
        None
    } else {
        let s = CStr::from_ptr(p).to_string_lossy().into_owned();
        po_qjs_free_str(p);
        Some(s)
    }
}

unsafe fn take_error_outputs(
    code: *mut c_char,
    msg: *mut c_char,
    stack: *mut c_char,
) -> (Option<String>, Option<String>, Option<String>) {
    (
        take_output_string(code),
        take_output_string(msg),
        take_output_string(stack),
    )
}

fn metadata_for(spec: &ScriptTaskSpec) -> ScriptMetadata {
    ScriptMetadata {
        engine_version: engine_version().to_string(),
        seed: spec.seed,
        fixed_clock: spec.fixed_clock,
        platform: platform_id(),
    }
}

fn make_error(
    metadata: ScriptMetadata,
    secrets: &[(String, String)],
    logs: Vec<String>,
    code: Option<String>,
    message: Option<String>,
    stack: Option<String>,
    default_code: &str,
) -> ScriptError {
    let raw_message = message
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| "JavaScript task failed".to_string());
    let raw_stack = stack
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| raw_message.clone());
    let mut code = code.unwrap_or_default();
    if code.is_empty() {
        if raw_message.contains("out of memory")
            || raw_message.contains("stack overflow")
            || raw_message.contains("interrupted")
        {
            code = CODE_SCRIPT_LIMIT_EXCEEDED.to_string();
        } else {
            code = default_code.to_string();
        }
    }
    let message = redact_text(secrets, &raw_message);
    let stack = redact_text(secrets, &raw_stack);
    let diagnostics = vec![ScriptDiagnostic {
        code: code.clone(),
        severity: "error".to_string(),
        message: message.clone(),
    }];
    ScriptError {
        code,
        message,
        stack,
        exit_code: 1,
        logs,
        diagnostics,
        metadata,
    }
}

#[allow(clippy::result_large_err)]
fn run_script_inner(
    spec: &ScriptTaskSpec,
    cancel: Option<&AtomicBool>,
) -> Result<ScriptResult, ScriptError> {
    let metadata = metadata_for(spec);
    let mut secrets: Vec<(String, String)> = Vec::new();
    for name in spec.secret_names.iter().chain(spec.pass_env_names.iter()) {
        if let Some(value) = spec.env.get(name) {
            if !secrets.iter().any(|(n, _)| n == name) {
                secrets.push((name.clone(), value.clone()));
            }
        }
    }

    let fail_early = |code: &str, msg: String| -> ScriptError {
        let message = redact_text(&secrets, &msg);
        ScriptError {
            code: code.to_string(),
            message: message.clone(),
            stack: message.clone(),
            exit_code: 1,
            logs: Vec::new(),
            diagnostics: vec![ScriptDiagnostic {
                code: code.to_string(),
                severity: "error".to_string(),
                message,
            }],
            metadata: metadata.clone(),
        }
    };

    let root = match FsRoot::open(&spec.workspace_root) {
        Ok(r) => r,
        Err(e) => {
            return Err(fail_early(
                e.code(),
                format!(
                    "workspace root '{}' unavailable: {}",
                    spec.workspace_root.display(),
                    e.diagnostic.message
                ),
            ))
        }
    };
    let mut declared_outputs = Vec::new();
    for out in &spec.declared_outputs {
        match normalize_rel(out) {
            Ok(n) if n != "." => declared_outputs.push(n),
            Ok(_) => {}
            Err(e) => return Err(fail_early(&e.code, e.message)),
        }
    }
    let entry_rel = match normalize_entry_path(&spec.script_path) {
        Ok(r) => r,
        Err(e) => return Err(fail_early(&e.code, e.message)),
    };

    let mut host = Box::new(HostState {
        root,
        declared_outputs,
        logs: Some(LogCollector::new(&secrets, spec.limits.log_buffer_bytes)),
        log_exceeded: false,
        permissions: spec.permissions.clone(),
        env: spec.env.clone(),
        secret_names: spec.secret_names.clone(),
        pass_env_names: spec.pass_env_names.clone(),
        secrets: secrets.clone(),
        cancel: cancel
            .map(|c| c as *const AtomicBool)
            .unwrap_or(ptr::null()),
        default_timeout_ms: spec.limits.time_ms.max(1),
    });

    let source_bytes: Vec<u8> = match &spec.source {
        Some(src) => {
            if src.contains('\0') {
                return Err(fail_early(
                    CODE_SCRIPT_FAILED,
                    "script source contains NUL byte".to_string(),
                ));
            }
            src.as_bytes().to_vec()
        }
        None => match host.read_module_source(&entry_rel) {
            Ok(src) => src,
            Err(e) => return Err(fail_early(&e.code, e.message)),
        },
    };

    let secrets_map: serde_json::Map<String, serde_json::Value> = spec
        .secret_names
        .iter()
        .filter_map(|name| {
            spec.env
                .get(name)
                .map(|value| (name.clone(), serde_json::Value::String(value.clone())))
        })
        .collect();
    let task_json_value = serde_json::json!({
        "id": spec.id,
        "kind": spec.kind,
        "cwd": spec.cwd,
        "platform": metadata.platform,
        "inputs": spec.inputs,
        "outputs": spec.declared_outputs,
        "args": spec.args,
        "env": spec.env,
        "secretNames": spec.secret_names,
        "secrets": secrets_map,
    });
    let task_json = match serde_json::to_string(&task_json_value) {
        Ok(s) => s,
        Err(e) => {
            return Err(fail_early(
                CODE_SCRIPT_FAILED,
                format!("cannot serialize task context: {e}"),
            ))
        }
    };
    let task_json_c = match CString::new(task_json) {
        Ok(s) => s,
        Err(_) => {
            return Err(fail_early(
                CODE_SCRIPT_FAILED,
                "task context contains NUL byte".to_string(),
            ))
        }
    };
    let filename_c = match CString::new(entry_rel.as_str()) {
        Ok(s) => s,
        Err(_) => {
            return Err(fail_early(
                CODE_SCRIPT_MODULE_FORBIDDEN,
                "script path contains NUL byte".to_string(),
            ))
        }
    };

    let engine = match RawEngine::new(spec.limits.memory_limit, spec.limits.stack_size) {
        Some(e) => e,
        None => {
            return Err(fail_early(
                CODE_SCRIPT_LIMIT_EXCEEDED,
                "failed to create embedded script runtime".to_string(),
            ))
        }
    };

    let host_ptr: *mut HostState = (&mut *host) as *mut HostState;
    let po_host = PoHost {
        opaque: host_ptr as *mut c_void,
        log: Some(host_log_cb),
        fs_op: Some(host_fs_cb),
        module_check: Some(host_module_check_cb),
        module_load: Some(host_module_load_cb),
        process_run: Some(host_process_cb),
    };
    let cancel_opaque = cancel
        .map(|c| (c as *const AtomicBool) as *mut c_void)
        .unwrap_or(ptr::null_mut());
    let cancel_fn: Option<extern "C" fn(*mut c_void) -> c_int> = if cancel.is_some() {
        Some(cancel_cb)
    } else {
        None
    };
    unsafe {
        po_qjs_set_host(engine.raw, &po_host);
        po_qjs_configure(
            engine.raw,
            spec.limits.time_ms,
            spec.limits.interrupt_ticks,
            spec.seed,
            spec.fixed_clock,
            cancel_fn,
            cancel_opaque,
        );
        po_qjs_configure_loader(engine.raw);
    }

    let mut ec: *mut c_char = ptr::null_mut();
    let mut em: *mut c_char = ptr::null_mut();
    let mut es: *mut c_char = ptr::null_mut();
    let install_rc =
        unsafe { po_qjs_install_api(engine.raw, task_json_c.as_ptr(), &mut ec, &mut em, &mut es) };
    if install_rc != 0 {
        let (code, msg, stack) = unsafe { take_error_outputs(ec, em, es) };
        let logs = host.logs.take().map(|l| l.finish().0).unwrap_or_default();
        return Err(make_error(
            metadata,
            &secrets,
            logs,
            code,
            msg,
            stack,
            CODE_SCRIPT_ERROR,
        ));
    }

    let mut ec: *mut c_char = ptr::null_mut();
    let mut em: *mut c_char = ptr::null_mut();
    let mut es: *mut c_char = ptr::null_mut();
    let run_rc = unsafe {
        po_qjs_run_module(
            engine.raw,
            source_bytes.as_ptr() as *const c_char,
            source_bytes.len(),
            filename_c.as_ptr(),
            &mut ec,
            &mut em,
            &mut es,
        )
    };
    drop(engine);
    let (logs, log_exceeded) = host
        .logs
        .take()
        .map(|l| l.finish())
        .unwrap_or((Vec::new(), false));
    let log_exceeded = log_exceeded || host.log_exceeded;
    if run_rc != 0 {
        let (code, msg, stack) = unsafe { take_error_outputs(ec, em, es) };
        let mut code = code;
        if log_exceeded {
            code = Some(CODE_LOG_LIMIT_EXCEEDED.to_string());
        }
        let msg = msg.or_else(|| Some("JavaScript task failed".to_string()));
        return Err(make_error(
            metadata,
            &secrets,
            logs,
            code,
            msg,
            stack,
            CODE_SCRIPT_ERROR,
        ));
    }
    if log_exceeded {
        return Err(make_error(
            metadata,
            &secrets,
            logs,
            Some(CODE_LOG_LIMIT_EXCEEDED.to_string()),
            Some("task log buffer limit exceeded".to_string()),
            None,
            CODE_LOG_LIMIT_EXCEEDED,
        ));
    }
    Ok(ScriptResult {
        exit_code: 0,
        logs,
        diagnostics: Vec::new(),
        metadata,
    })
}

/// Run one isolated script task in-process.
#[allow(clippy::result_large_err)]
pub fn run_script(spec: impl Borrow<ScriptTaskSpec>) -> Result<ScriptResult, ScriptError> {
    run_script_inner(spec.borrow(), None)
}

/// Run one isolated script task with cooperative cancellation.
#[allow(clippy::result_large_err)]
pub fn run_script_with_cancel(
    spec: impl Borrow<ScriptTaskSpec>,
    cancel: &AtomicBool,
) -> Result<ScriptResult, ScriptError> {
    run_script_inner(spec.borrow(), Some(cancel))
}

/// Deterministic `polyorch.d.ts` for the host API surface.
pub fn generate_dts() -> &'static str {
    r#"// Generated by PolyOrch for the embedded script runtime.
declare namespace Polyorch {
  interface TaskContext {
    readonly id: string;
    readonly kind: string;
    readonly cwd: string;
    readonly platform: string;
    readonly inputs: readonly string[];
    readonly outputs: readonly string[];
    readonly args: readonly string[];
    readonly env: Readonly<Record<string, string>>;
    readonly secretNames: readonly string[];
    readonly secrets: Readonly<Record<string, string>>;
  }
  interface ReadFileOptions {
    binary?: boolean;
    encoding?: "utf8" | "binary" | "bytes";
  }
  interface StatResult {
    readonly isFile: boolean;
    readonly isDirectory: boolean;
    readonly isSymbolicLink: boolean;
    readonly isSymlink: boolean;
    readonly size: number;
    readonly mode: number;
  }
  interface RemoveOptions {
    recursive?: boolean;
  }
  interface CopyOptions {
    replace?: boolean;
  }
  interface RenameOptions {
    replace?: boolean;
  }
  interface LinkOptions {
    mode?: "symlink" | "hardlink";
    replace?: boolean;
  }
  interface Fs {
    readFile(path: string, options?: ReadFileOptions | "binary" | "bytes" | boolean): string | Uint8Array;
    writeFile(path: string, data: string | Uint8Array | ArrayBuffer): void;
    mkdir(path: string, options?: { recursive?: boolean } | boolean): void;
    readDir(path: string): string[];
    stat(path: string): StatResult;
    remove(path: string, options?: RemoveOptions | boolean): void;
    rename(from: string, to: string, options?: RenameOptions | false): void;
    copy(from: string, to: string, options?: CopyOptions | true): void;
    link(from: string, to: string, options?: LinkOptions | "symlink" | "hardlink" | true): void;
  }
  interface ProcessRequest {
    program: string;
    args?: readonly string[];
    cwd?: string;
    env?: Readonly<Record<string, string>>;
    /** Must be present in the action `pass_env` allowlist; values are redacted. */
    passEnv?: readonly string[];
    secrets?: readonly string[];
    timeoutMs?: number;
  }
  interface ProcessResult {
    readonly code: number;
    readonly success: boolean;
    readonly stdout: string;
    readonly stderr: string;
    readonly stdoutTruncated: boolean;
    readonly stderrTruncated: boolean;
  }
  interface Process {
    /** Requires the explicit `process` action permission; argv-only, no shell. */
    run(request: ProcessRequest): ProcessResult;
  }
  interface Polyorch {
    readonly task: TaskContext;
    readonly fs: Fs;
    readonly process: Process;
    log(...args: unknown[]): void;
    fail(message: string): never;
    clockNow(): number;
    random(): number;
  }
  interface Console {
    log(...args: unknown[]): void;
    info(...args: unknown[]): void;
    warn(...args: unknown[]): void;
    error(...args: unknown[]): void;
    debug(...args: unknown[]): void;
  }
}
declare const polyorch: Polyorch.Polyorch;
declare const console: Polyorch.Console;
"#
}

/// Same-binary runner entry: read a `ScriptTaskSpec` JSON file (or stdin for
/// `-`), execute it, print the JSON result, and return the process exit code.
pub fn run_runner(spec_json_path: &str) -> i32 {
    let text_result = if spec_json_path == "-" {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).map(|_| s)
    } else {
        fs::read_to_string(spec_json_path)
    };
    let text = match text_result {
        Ok(t) => t,
        Err(e) => {
            let out = serde_json::json!({
                "schemaVersion": 1,
                "exitCode": 2,
                "logs": [],
                "diagnostics": [],
                "code": "POLYORCH_TASK_SCRIPT_FAILED",
                "message": format!("cannot read runner spec: {e}"),
            });
            println!("{}", out);
            let _ = std::io::stdout().flush();
            return 2;
        }
    };
    let spec: ScriptTaskSpec = match serde_json::from_str(&text) {
        Ok(s) => s,
        Err(e) => {
            let out = serde_json::json!({
                "schemaVersion": 1,
                "exitCode": 2,
                "logs": [],
                "diagnostics": [],
                "code": "POLYORCH_TASK_SCRIPT_FAILED",
                "message": format!("invalid runner spec: {e}"),
            });
            println!("{}", out);
            let _ = std::io::stdout().flush();
            return 2;
        }
    };
    let (exit_code, out) = match run_script(&spec) {
        Ok(res) => (
            res.exit_code,
            serde_json::json!({
                "schemaVersion": 1,
                "exitCode": res.exit_code,
                "logs": res.logs,
                "diagnostics": res.diagnostics,
                "metadata": res.metadata,
            }),
        ),
        Err(err) => (
            err.exit_code,
            serde_json::json!({
                "schemaVersion": 1,
                "exitCode": err.exit_code,
                "code": err.code,
                "message": err.message,
                "stack": err.stack,
                "logs": err.logs,
                "diagnostics": err.diagnostics,
                "metadata": err.metadata,
            }),
        ),
    };
    println!("{}", out);
    let _ = std::io::stdout().flush();
    exit_code
}

/// Compatibility hook for the CLI front door. Runner dispatch is restricted to
/// the explicit `__script-runner <spec-json-path>` subcommand handled by the
/// CLI; ambient environment variables never select the runner.
pub fn run_runner_from_env() -> Option<i32> {
    None
}

#[cfg(test)]
mod tests;
