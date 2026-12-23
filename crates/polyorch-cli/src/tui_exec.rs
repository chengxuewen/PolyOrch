//! TUI execution command parsing, safety gating, line classification, and
//! streaming child execution over the existing CLI engine.

use std::io::{self, IsTerminal, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::Mutex;

use serde_json::Value;

use crate::tui::{render_error, render_query, sanitize_terminal_text};
use crate::{query_data, Flags};

const EXEC_VERBS: &[&str] = &["build", "test", "pack", "run", "clean"];
const READ_ONLY_COMMANDS: &[&str] = &[
    "schema",
    "list",
    "graph",
    "plan",
    "describe",
    "doctor",
    "artifacts",
    "explain",
    "dependents",
];
const MAX_LINE_BYTES: usize = 64 * 1024;
const CHANNEL_BOUND: usize = 256;
const TRUNCATED_MARKER: &str = "<truncated>";

static STREAM_RUN_LOCK: Mutex<()> = Mutex::new(());
static CHILD_PGID: AtomicI32 = AtomicI32::new(0);
static PARENT_SIGNAL: AtomicI32 = AtomicI32::new(0);

pub(crate) fn signal_active_child(signal: i32) -> bool {
    #[cfg(unix)]
    {
        let pgid = CHILD_PGID.load(Ordering::SeqCst);
        if pgid > 0 && unsafe { libc::kill(-pgid, signal) } == 0 {
            return true;
        }
    }
    let _ = signal;
    false
}

pub(crate) fn abort_active_child() -> bool {
    #[cfg(unix)]
    {
        let pgid = CHILD_PGID.load(Ordering::SeqCst);
        if pgid > 0 && unsafe { libc::kill(-pgid, libc::SIGKILL) } == 0 {
            return true;
        }
    }
    false
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct TuiExecRequest {
    pub(crate) verb: &'static str,
    pub(crate) selector: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TuiAction {
    None,
    Quit,
    Print(String),
    Exec(TuiExecRequest),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StreamKind {
    Stdout,
    Stderr,
}

struct StreamLine {
    stream: StreamKind,
    text: String,
}

pub(crate) fn is_exec_verb(cmd: &str) -> bool {
    EXEC_VERBS.contains(&cmd)
}

fn canonical_verb(cmd: &str) -> Option<&'static str> {
    EXEC_VERBS.iter().copied().find(|verb| *verb == cmd)
}

pub(crate) fn parse_exec_request(
    cmd: &str,
    selector: Option<&str>,
) -> Result<TuiExecRequest, String> {
    let verb = canonical_verb(cmd).ok_or_else(|| "unknown execution verb".to_string())?;
    let selector = selector.unwrap_or("");
    if selector.trim().is_empty() {
        return Err("selector is required".to_string());
    }
    if selector.starts_with('-') || selector.chars().any(char::is_control) {
        return Err("invalid selector".to_string());
    }
    if selector.chars().any(char::is_whitespace) {
        return Err("unexpected argument".to_string());
    }
    Ok(TuiExecRequest {
        verb,
        selector: selector.to_string(),
    })
}

pub(crate) fn disabled_reason_for(
    dry_run: bool,
    ci: bool,
    stdin_tty: bool,
    stdout_tty: bool,
    term: Option<&str>,
) -> Option<&'static str> {
    if dry_run {
        return Some("dry-run");
    }
    if ci {
        return Some("CI");
    }
    let term_ok = matches!(term, Some(value) if !value.is_empty() && value != "dumb");
    if !term_ok {
        return Some("TERM unavailable or dumb");
    }
    if !stdin_tty || !stdout_tty {
        return Some("non-TTY");
    }
    None
}

pub(crate) fn disabled_reason(flags: &Flags) -> Option<&'static str> {
    let ci = std::env::var("CI")
        .map(|value| !value.is_empty())
        .unwrap_or(false);
    let term = std::env::var("TERM").ok();
    disabled_reason_for(
        flags.dry_run,
        ci,
        io::stdin().is_terminal(),
        io::stdout().is_terminal(),
        term.as_deref(),
    )
}

pub(crate) fn disabled_error(verb: &str, reason: &str) -> String {
    format!(
        "error {}: execution disabled ({})",
        sanitize_terminal_text(verb),
        sanitize_terminal_text(reason)
    )
}

fn selector_command(cmd: &str) -> bool {
    matches!(cmd, "plan" | "describe" | "explain" | "dependents")
}

pub(crate) fn classify_line(line: &str, flags: &Flags, disabled: Option<&str>) -> TuiAction {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return TuiAction::None;
    }
    if matches!(trimmed, "q" | "quit" | "exit") {
        return TuiAction::Quit;
    }
    if trimmed == "help" {
        return TuiAction::Print(crate::tui::render_help(disabled));
    }
    let (cmd, selector) = match trimmed.split_once(char::is_whitespace) {
        Some((cmd, rest)) => (cmd, Some(rest.trim()).filter(|value| !value.is_empty())),
        None => (trimmed, None),
    };
    if is_exec_verb(cmd) {
        return match parse_exec_request(cmd, selector) {
            Err(error) => {
                TuiAction::Print(format!("error {}: {}", sanitize_terminal_text(cmd), error))
            }
            Ok(request) => match disabled {
                Some(reason) => TuiAction::Print(disabled_error(request.verb, reason)),
                None => TuiAction::Exec(request),
            },
        };
    }
    if !READ_ONLY_COMMANDS.contains(&cmd) {
        return TuiAction::Print(format!(
            "error {}: unknown TUI command; type help for commands",
            sanitize_terminal_text(cmd)
        ));
    }
    if selector_command(cmd) && selector.is_none() {
        return TuiAction::Print(format!(
            "error {}: selector is required",
            sanitize_terminal_text(cmd)
        ));
    }
    if !selector_command(cmd) && selector.is_some() {
        return TuiAction::Print(format!(
            "error {}: unexpected argument",
            sanitize_terminal_text(cmd)
        ));
    }
    match query_data(cmd, selector, flags) {
        Ok(data) => TuiAction::Print(render_query(cmd, &data)),
        Err(error) => TuiAction::Print(render_error(cmd, &error)),
    }
}

pub(crate) fn child_args(request: &TuiExecRequest, flags: &Flags) -> Result<Vec<String>, String> {
    if flags.locked && flags.frozen {
        return Err("--locked and --frozen are mutually exclusive".to_string());
    }
    if flags.dry_run {
        return Err("dry-run execution is disabled".to_string());
    }
    let mut args = vec![
        request.verb.to_string(),
        request.selector.clone(),
        "--json".to_string(),
    ];
    if flags.locked {
        args.push("--locked".to_string());
    } else if flags.frozen {
        args.push("--frozen".to_string());
    }
    if let Some(manifest) = &flags.manifest {
        args.push("--manifest".to_string());
        args.push(manifest.clone());
    }
    if let Some(platform) = &flags.platform {
        args.push("--platform".to_string());
        args.push(platform.clone());
    }
    if let Some(source) = &flags.source {
        args.push("--source".to_string());
        args.push(source.clone());
    }
    if let Some(jobs) = flags.jobs {
        args.push("--jobs".to_string());
        args.push(jobs.to_string());
    }
    if flags.keep_going {
        args.push("--keep-going".to_string());
    }
    Ok(args)
}

fn field_str(obj: &serde_json::Map<String, Value>, key: &str) -> String {
    obj.get(key)
        .and_then(Value::as_str)
        .map(sanitize_terminal_text)
        .unwrap_or_else(|| "-".to_string())
}

fn field_i64(obj: &serde_json::Map<String, Value>, key: &str) -> String {
    obj.get(key)
        .and_then(Value::as_i64)
        .map(|value| value.to_string())
        .unwrap_or_else(|| "-".to_string())
}

fn nested_field(obj: &serde_json::Map<String, Value>, key: &str, field: &str) -> String {
    obj.get(key)
        .and_then(Value::as_object)
        .and_then(|value| value.get(field))
        .and_then(Value::as_str)
        .map(sanitize_terminal_text)
        .unwrap_or_else(|| "-".to_string())
}

fn raw_event_line(line: &str) -> Vec<String> {
    vec![format!("event: {}", sanitize_terminal_text(line))]
}

pub(crate) fn render_event_line(line: &str) -> Vec<String> {
    let value: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(_) => return raw_event_line(line),
    };
    let obj = match value.as_object() {
        Some(obj) => obj,
        None => return raw_event_line(line),
    };
    let event_type = match obj.get("type").and_then(Value::as_str) {
        Some(value) => value,
        None => return raw_event_line(line),
    };
    match event_type {
        "runStarted" => vec![format!(
            "run start command={} mode={} platform={} runId={}",
            field_str(obj, "command"),
            field_str(obj, "mode"),
            field_str(obj, "platform"),
            field_str(obj, "runId")
        )],
        "taskStarted" => {
            let mut out = format!(
                "task {} start kind={} ref={}",
                field_str(obj, "taskId"),
                field_str(obj, "kind"),
                field_str(obj, "ref")
            );
            if obj.contains_key("verb") {
                out.push_str(&format!(" verb={}", field_str(obj, "verb")));
            }
            vec![out]
        }
        "taskLog" => {
            let prefix = format!(
                "log {} {}: ",
                field_str(obj, "taskId"),
                field_str(obj, "stream")
            );
            let text = obj
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("-")
                .replace("\r\n", "\n");
            let mut parts: Vec<&str> = text.split('\n').collect();
            if parts.len() > 1 && parts.last() == Some(&"") {
                parts.pop();
            }
            if parts.is_empty() {
                parts.push("");
            }
            parts
                .into_iter()
                .map(|part| format!("{}{}", prefix, sanitize_terminal_text(part)))
                .collect()
        }
        "taskDiagnostic" => vec![format!(
            "diagnostic {} {}: {}",
            field_str(obj, "taskId"),
            nested_field(obj, "diagnostic", "code"),
            nested_field(obj, "diagnostic", "message")
        )],
        "taskArtifact" => vec![format!(
            "artifact {} {}",
            field_str(obj, "taskId"),
            nested_field(obj, "artifact", "id")
        )],
        "taskFinished" => vec![format!(
            "task {} {} exit={} duration={}",
            field_str(obj, "taskId"),
            field_str(obj, "status"),
            field_i64(obj, "exitCode"),
            field_i64(obj, "durationMs")
        )],
        "runFinished" => {
            let tasks = obj
                .get("counts")
                .and_then(Value::as_object)
                .and_then(|counts| counts.get("tasks"))
                .and_then(Value::as_i64)
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string());
            let mut lines = vec![format!(
                "run {} exitCode={} tasks={} runDir={} provenance={}",
                field_str(obj, "status"),
                field_i64(obj, "exitCode"),
                tasks,
                field_str(obj, "runDir"),
                field_str(obj, "provenancePath")
            )];
            if let Some(diagnostics) = obj.get("diagnostics").and_then(Value::as_array) {
                for diagnostic in diagnostics {
                    let map = diagnostic.as_object();
                    let (code, message) = match map {
                        Some(map) => (field_str(map, "code"), field_str(map, "message")),
                        None => ("-".to_string(), "-".to_string()),
                    };
                    lines.push(format!("diagnostic {}: {}", code, message));
                }
            }
            lines
        }
        _ => raw_event_line(line),
    }
}

fn event_type_is(line: &str, expected: &str) -> bool {
    serde_json::from_str::<Value>(line)
        .ok()
        .and_then(|value| {
            value
                .get("type")
                .and_then(Value::as_str)
                .map(|kind| kind == expected)
        })
        .unwrap_or(false)
}

fn read_bounded_lines<R: Read>(mut reader: R, stream: StreamKind, tx: SyncSender<StreamLine>) {
    let mut buf: Vec<u8> = Vec::with_capacity(8192);
    let mut chunk = [0u8; 8192];
    let mut truncated = false;
    loop {
        let n = match reader.read(&mut chunk) {
            Ok(0) => {
                if !buf.is_empty() || truncated {
                    let mut text = String::from_utf8_lossy(&buf).into_owned();
                    if truncated {
                        text.push_str(TRUNCATED_MARKER);
                    }
                    let _ = tx.send(StreamLine { stream, text });
                }
                break;
            }
            Ok(n) => n,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        for &byte in &chunk[..n] {
            if byte == b'\n' {
                let mut text = String::from_utf8_lossy(&buf).into_owned();
                if truncated {
                    text.push_str(TRUNCATED_MARKER);
                }
                if tx.send(StreamLine { stream, text }).is_err() {
                    return;
                }
                buf.clear();
                truncated = false;
            } else if buf.len() < MAX_LINE_BYTES {
                buf.push(byte);
            } else {
                truncated = true;
            }
        }
    }
}

fn write_stream_line(output: &mut dyn Write, line: &str) -> bool {
    output
        .write_all(line.as_bytes())
        .and_then(|_| output.write_all(b"\n"))
        .and_then(|_| output.flush())
        .is_ok()
}

fn stream_error_line(verb: &str, message: &str) -> String {
    format!("error {}: {}", sanitize_terminal_text(verb), message)
}

#[cfg(unix)]
extern "C" fn forward_parent_signal(signal: i32) {
    PARENT_SIGNAL.store(signal, Ordering::SeqCst);
    let pgid = CHILD_PGID.load(Ordering::SeqCst);
    if pgid > 0 {
        unsafe {
            libc::kill(-pgid, signal);
        }
    }
}

#[cfg(unix)]
struct SignalGuard {
    old_int: libc::sigaction,
    old_term: libc::sigaction,
    installed: bool,
}

#[cfg(unix)]
impl SignalGuard {
    fn install() -> Self {
        let mut guard = Self {
            old_int: unsafe { std::mem::zeroed() },
            old_term: unsafe { std::mem::zeroed() },
            installed: false,
        };
        CHILD_PGID.store(0, Ordering::SeqCst);
        PARENT_SIGNAL.store(0, Ordering::SeqCst);
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = forward_parent_signal as *const () as usize;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            let int_ok = libc::sigaction(libc::SIGINT, &action, &mut guard.old_int) == 0;
            let term_ok = libc::sigaction(libc::SIGTERM, &action, &mut guard.old_term) == 0;
            if int_ok && term_ok {
                guard.installed = true;
            } else {
                if int_ok {
                    libc::sigaction(libc::SIGINT, &guard.old_int, std::ptr::null_mut());
                }
            }
        }
        guard
    }
}

#[cfg(unix)]
impl Drop for SignalGuard {
    fn drop(&mut self) {
        CHILD_PGID.store(0, Ordering::SeqCst);
        PARENT_SIGNAL.store(0, Ordering::SeqCst);
        if self.installed {
            unsafe {
                libc::sigaction(libc::SIGINT, &self.old_int, std::ptr::null_mut());
                libc::sigaction(libc::SIGTERM, &self.old_term, std::ptr::null_mut());
            }
        }
    }
}

fn spawn_stream_child(program: &Path, args: &[String]) -> io::Result<std::process::Child> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
        unsafe {
            command.pre_exec(|| {
                libc::signal(libc::SIGINT, libc::SIG_DFL);
                libc::signal(libc::SIGTERM, libc::SIG_DFL);
                #[cfg(target_os = "linux")]
                {
                    let _ = libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                }
                Ok(())
            });
        }
    }
    command.spawn()
}

pub(crate) fn run_stream(
    program: &Path,
    args: &[String],
    verb: &str,
    output: &mut dyn Write,
) -> i32 {
    let _lock = match STREAM_RUN_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    #[cfg(unix)]
    let signal_guard = SignalGuard::install();
    let mut child = match spawn_stream_child(program, args) {
        Ok(child) => child,
        Err(_) => {
            let _ = write_stream_line(
                output,
                &stream_error_line(verb, "cannot start polyorch child"),
            );
            #[cfg(unix)]
            drop(signal_guard);
            return 1;
        }
    };
    #[cfg(unix)]
    {
        let pgid = child.id() as i32;
        CHILD_PGID.store(pgid, Ordering::SeqCst);
        let pending = PARENT_SIGNAL.swap(0, Ordering::SeqCst);
        if pending != 0 {
            unsafe {
                libc::kill(-pgid, pending);
            }
        }
    }
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = mpsc::sync_channel::<StreamLine>(CHANNEL_BOUND);
    let mut write_failed = false;
    let mut saw_run_finished = false;
    let tx_err = tx.clone();
    let tx_out = tx;
    std::thread::scope(|scope| {
        if let Some(stdout) = stdout {
            scope.spawn(move || read_bounded_lines(stdout, StreamKind::Stdout, tx_out));
        } else {
            drop(tx_out);
        }
        if let Some(stderr) = stderr {
            scope.spawn(move || read_bounded_lines(stderr, StreamKind::Stderr, tx_err));
        } else {
            drop(tx_err);
        }
        for item in rx {
            if write_failed {
                continue;
            }
            let lines = match item.stream {
                StreamKind::Stdout => {
                    if event_type_is(&item.text, "runFinished") {
                        saw_run_finished = true;
                    }
                    render_event_line(&item.text)
                }
                StreamKind::Stderr => {
                    vec![format!("stderr: {}", sanitize_terminal_text(&item.text))]
                }
            };
            for line in lines {
                if !write_stream_line(output, &line) {
                    write_failed = true;
                    let _ = child.kill();
                    break;
                }
            }
        }
    });
    let exit = child.wait();
    #[cfg(unix)]
    drop(signal_guard);
    if write_failed {
        return 1;
    }
    match exit {
        Err(_) => {
            let _ = write_stream_line(output, &stream_error_line(verb, "wait failed"));
            1
        }
        Ok(status) => {
            let code = status.code();
            #[cfg(unix)]
            let signal = {
                use std::os::unix::process::ExitStatusExt;
                status.signal()
            };
            #[cfg(not(unix))]
            let signal: Option<i32> = None;
            if !saw_run_finished {
                let message = if let Some(code) = code {
                    if code == 0 {
                        "child ended without runFinished".to_string()
                    } else {
                        format!("child exited with status {code} without runFinished")
                    }
                } else if let Some(signal) = signal {
                    format!("child exited with signal {signal} without runFinished")
                } else {
                    "child ended without runFinished".to_string()
                };
                let _ = write_stream_line(output, &stream_error_line(verb, &message));
            }
            code.unwrap_or(1)
        }
    }
}

pub(crate) fn run(flags: &Flags, request: &TuiExecRequest, output: &mut dyn Write) -> i32 {
    if flags.dry_run {
        let _ = write_stream_line(output, &disabled_error(request.verb, "dry-run"));
        return 1;
    }
    let args = match child_args(request, flags) {
        Ok(args) => args,
        Err(error) => {
            let _ = write_stream_line(
                output,
                &stream_error_line(request.verb, &sanitize_terminal_text(&error)),
            );
            return 1;
        }
    };
    let program = match std::env::current_exe() {
        Ok(program) => program,
        Err(_) => {
            let _ = write_stream_line(
                output,
                &stream_error_line(request.verb, "cannot locate current executable"),
            );
            return 1;
        }
    };
    run_stream(&program, &args, request.verb, output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    fn request(verb: &'static str, selector: &str) -> TuiExecRequest {
        TuiExecRequest {
            verb,
            selector: selector.to_string(),
        }
    }

    fn temp_script(tag: &str, body: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "polyorch-tui-script-{tag}-{}-{}.sh",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        let mut perms = fs::metadata(&path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&path, perms).unwrap();
        path
    }

    fn run_script(tag: &str, body: &str) -> (i32, String, Duration) {
        let path = temp_script(tag, body);
        let mut out = Vec::new();
        let started = Instant::now();
        let code = run_stream(&path, &[], "run", &mut out);
        let elapsed = started.elapsed();
        let _ = fs::remove_file(&path);
        (code, String::from_utf8_lossy(&out).into_owned(), elapsed)
    }

    #[test]
    fn child_args_never_forward_plain_flag() {
        let flags = Flags {
            plain: true,
            ..Flags::default()
        };
        let request = parse_exec_request("build", Some("target:demo")).unwrap();
        let args = child_args(&request, &flags).unwrap();
        assert!(args.iter().all(|arg| arg != "--plain"), "{args:?}");
        assert_eq!(args[0], "build");
        assert_eq!(args[1], "target:demo");
    }

    #[test]
    fn exec_verb_matrix_and_parser_errors() {
        for verb in ["build", "test", "pack", "run", "clean"] {
            assert!(is_exec_verb(verb));
            let req = parse_exec_request(verb, Some("target:python")).unwrap();
            assert_eq!(req.verb, verb);
            assert_eq!(req.selector, "target:python");
        }
        for verb in ["schema", "list", "graph", "help", "quit", "unknown", ""] {
            assert!(!is_exec_verb(verb));
        }
        assert_eq!(
            parse_exec_request("build", None).unwrap_err(),
            "selector is required"
        );
        assert_eq!(
            parse_exec_request("build", Some("  ")).unwrap_err(),
            "selector is required"
        );
        assert_eq!(
            parse_exec_request("build", Some("-dry")).unwrap_err(),
            "invalid selector"
        );
        assert_eq!(
            parse_exec_request("build", Some("target:a\x1b")).unwrap_err(),
            "invalid selector"
        );
        assert_eq!(
            parse_exec_request("build", Some("target:a extra")).unwrap_err(),
            "unexpected argument"
        );
        assert_eq!(
            parse_exec_request("schema", Some("target:a")).unwrap_err(),
            "unknown execution verb"
        );
    }

    #[test]
    fn gate_precedence_and_reasons_are_exact() {
        assert_eq!(
            disabled_reason_for(false, false, true, true, Some("xterm")),
            None
        );
        assert_eq!(
            disabled_reason_for(true, true, false, false, None),
            Some("dry-run")
        );
        assert_eq!(
            disabled_reason_for(false, true, true, true, Some("xterm")),
            Some("CI")
        );
        assert_eq!(
            disabled_reason_for(false, true, false, false, None),
            Some("CI")
        );
        assert_eq!(
            disabled_reason_for(false, false, true, true, None),
            Some("TERM unavailable or dumb")
        );
        assert_eq!(
            disabled_reason_for(false, false, true, true, Some("")),
            Some("TERM unavailable or dumb")
        );
        assert_eq!(
            disabled_reason_for(false, false, true, true, Some("dumb")),
            Some("TERM unavailable or dumb")
        );
        assert_eq!(
            disabled_reason_for(false, false, false, true, Some("xterm")),
            Some("non-TTY")
        );
        assert_eq!(
            disabled_reason_for(false, false, true, false, Some("xterm")),
            Some("non-TTY")
        );
        assert_eq!(
            disabled_reason_for(false, false, true, false, None),
            Some("TERM unavailable or dumb")
        );
        assert_eq!(
            disabled_error("run", "non-TTY"),
            "error run: execution disabled (non-TTY)"
        );
        assert_eq!(
            disabled_error("build", "dry-run"),
            "error build: execution disabled (dry-run)"
        );
    }

    #[test]
    fn classify_line_routes_queries_exec_and_help() {
        let flags = Flags::default();
        assert_eq!(classify_line("", &flags, None), TuiAction::None);
        assert_eq!(classify_line("quit", &flags, None), TuiAction::Quit);
        assert!(matches!(
            classify_line("help", &flags, Some("CI")),
            TuiAction::Print(text) if text.contains("execution: disabled (CI)")
        ));
        assert_eq!(
            classify_line("build target:a", &flags, Some("non-TTY")),
            TuiAction::Print("error build: execution disabled (non-TTY)".into())
        );
        assert_eq!(
            classify_line("build -x", &flags, None),
            TuiAction::Print("error build: invalid selector".into())
        );
        assert_eq!(
            classify_line("run task:hello", &flags, None),
            TuiAction::Exec(TuiExecRequest {
                verb: "run",
                selector: "task:hello".into()
            })
        );
        assert!(matches!(
            classify_line("frobnicate", &flags, None),
            TuiAction::Print(text) if text.contains("unknown TUI command")
        ));
    }

    #[test]
    fn child_args_forwards_each_flag_and_rejects_invalid_modes() {
        let req = request("run", "task:hello");
        assert_eq!(
            child_args(&req, &Flags::default()).unwrap(),
            vec!["run", "task:hello", "--json"]
        );
        let mut flags = Flags {
            locked: true,
            manifest: Some("polyorch.toml".into()),
            platform: Some("linux-x64".into()),
            jobs: Some(4),
            keep_going: true,
            ..Flags::default()
        };
        assert_eq!(
            child_args(&req, &flags).unwrap(),
            vec![
                "run",
                "task:hello",
                "--json",
                "--locked",
                "--manifest",
                "polyorch.toml",
                "--platform",
                "linux-x64",
                "--jobs",
                "4",
                "--keep-going"
            ]
        );
        flags.locked = false;
        flags.frozen = true;
        flags.source = Some("override".into());
        assert!(child_args(&req, &flags)
            .unwrap()
            .contains(&"--frozen".to_string()));
        flags.frozen = false;
        flags.source = None;
        flags.manifest = None;
        flags.platform = None;
        flags.jobs = None;
        flags.keep_going = false;
        flags.locked = true;
        flags.frozen = true;
        assert_eq!(
            child_args(&req, &flags).unwrap_err(),
            "--locked and --frozen are mutually exclusive"
        );
        flags.locked = false;
        flags.frozen = false;
        flags.dry_run = true;
        assert_eq!(
            child_args(&req, &flags).unwrap_err(),
            "dry-run execution is disabled"
        );
    }

    #[test]
    fn render_event_line_covers_all_events_and_fallbacks() {
        let lines = render_event_line(
            &json!({"type":"runStarted","command":"run","mode":"default","platform":"linux-x64","runId":"r1"}).to_string(),
        );
        assert_eq!(
            lines,
            vec!["run start command=run mode=default platform=linux-x64 runId=r1"]
        );

        let lines = render_event_line(
            &json!({"type":"taskStarted","taskId":"build","kind":"native","ref":"target:a","verb":"test"}).to_string(),
        );
        assert_eq!(
            lines,
            vec!["task build start kind=native ref=target:a verb=test"]
        );
        let lines = render_event_line(
            &json!({"type":"taskStarted","taskId":"build","kind":"native","ref":"target:a"})
                .to_string(),
        );
        assert_eq!(lines, vec!["task build start kind=native ref=target:a"]);

        let lines = render_event_line(
            &json!({"type":"taskLog","taskId":"t","stream":"stdout","text":"one\n\ntwo\r\n"})
                .to_string(),
        );
        assert_eq!(
            lines,
            vec!["log t stdout: one", "log t stdout: ", "log t stdout: two"]
        );
        let lines = render_event_line(
            &json!({"type":"taskLog","taskId":"t","stream":"stderr","text":""}).to_string(),
        );
        assert_eq!(lines, vec!["log t stderr: "]);
        let lines = render_event_line(
            &json!({"type":"taskLog","taskId":"t","stream":"stdout"}).to_string(),
        );
        assert_eq!(lines, vec!["log t stdout: -"]);

        let lines = render_event_line(
            &json!({"type":"taskDiagnostic","taskId":"t","diagnostic":{"code":"POLYORCH_USAGE_INVALID_ARGUMENT","message":"bad\u{1b}[31m"}}).to_string(),
        );
        assert_eq!(
            lines,
            vec!["diagnostic t POLYORCH_USAGE_INVALID_ARGUMENT: bad\\x1b[31m"]
        );
        let lines = render_event_line(
            &json!({"type":"taskDiagnostic","taskId":"t","diagnostic":"bad"}).to_string(),
        );
        assert_eq!(lines, vec!["diagnostic t -: -"]);

        let lines = render_event_line(
            &json!({"type":"taskArtifact","taskId":"t","artifact":{"id":"artifact:a/lib"}})
                .to_string(),
        );
        assert_eq!(lines, vec!["artifact t artifact:a/lib"]);
        let lines = render_event_line(
            &json!({"type":"taskArtifact","taskId":"t","artifact":{}}).to_string(),
        );
        assert_eq!(lines, vec!["artifact t -"]);

        for status in ["success", "failed", "skipped", "cancelled", "timed_out"] {
            let lines = render_event_line(
                &json!({"type":"taskFinished","taskId":"t","status":status,"exitCode":1,"durationMs":7}).to_string(),
            );
            assert_eq!(lines, vec![format!("task t {status} exit=1 duration=7")]);
        }
        let lines = render_event_line(
            &json!({"type":"taskFinished","taskId":"t","status":"failed","exitCode":"bad","durationMs":-1}).to_string(),
        );
        assert_eq!(lines, vec!["task t failed exit=- duration=-1"]);
        let lines = render_event_line(
            &json!({"type":"taskFinished","taskId":"t","status":"success"}).to_string(),
        );
        assert_eq!(lines, vec!["task t success exit=- duration=-"]);

        for status in [
            "success",
            "success_with_skips",
            "failed",
            "cancelled",
            "timed_out",
            "skipped",
            "validation_failed",
        ] {
            let lines = render_event_line(
                &json!({"type":"runFinished","status":status,"exitCode":0,"counts":{"tasks":2},"runDir":".polyorch/runs/r","provenancePath":".polyorch/runs/r/provenance.json","diagnostics":[]}).to_string(),
            );
            assert_eq!(
                lines,
                vec![format!(
                    "run {status} exitCode=0 tasks=2 runDir=.polyorch/runs/r provenance=.polyorch/runs/r/provenance.json"
                )]
            );
        }
        let lines = render_event_line(
            &json!({"type":"runFinished","status":"validation_failed","diagnostics":[{"code":"POLYORCH_USAGE_INVALID_ARGUMENT","message":"no\u{7f}"},{"code":5,"message":"x"}]}).to_string(),
        );
        assert_eq!(
            lines,
            vec![
                "run validation_failed exitCode=- tasks=- runDir=- provenance=-",
                "diagnostic POLYORCH_USAGE_INVALID_ARGUMENT: no\\x7f",
                "diagnostic -: x"
            ]
        );
        let lines = render_event_line(
            &json!({"type":"runFinished","status":"failed","counts":{},"diagnostics":null})
                .to_string(),
        );
        assert_eq!(
            lines,
            vec!["run failed exitCode=- tasks=- runDir=- provenance=-"]
        );

        let raw = "not json\u{1b}[31m";
        assert_eq!(
            render_event_line(raw),
            vec!["event: not json\\x1b[31m".to_string()]
        );
        assert_eq!(render_event_line("[]"), vec!["event: []"]);
        assert_eq!(
            render_event_line(&json!({"type":"unknown","x":"a\nb\u{9b}"}).to_string()),
            vec!["event: {\"type\":\"unknown\",\"x\":\"a\\nb\\u{009B}\"}"]
        );
        assert_eq!(render_event_line(""), vec!["event: "]);
    }

    #[test]
    fn render_event_line_sanitizes_every_field() {
        let lines = render_event_line(
            &json!({"type":"runStarted","command":"run\u{1b}[31m","mode":"default\r","platform":"linux-x64","runId":"a\u{202e}b"}).to_string(),
        );
        assert_eq!(
            lines,
            vec!["run start command=run\\x1b[31m mode=default\\r platform=linux-x64 runId=a\\u{202E}b"]
        );
        let lines = render_event_line(
            &json!({"type":"runFinished","status":"failed","exitCode":1,"counts":{"tasks":1},"runDir":"dir\u{7f}","provenancePath":"p\u{9b}","diagnostics":[{"code":"POLYORCH_USAGE_INVALID_ARGUMENT","message":"m\u{2066}"}]}).to_string(),
        );
        assert_eq!(
            lines,
            vec![
                "run failed exitCode=1 tasks=1 runDir=dir\\x7f provenance=p\\u{009B}",
                "diagnostic POLYORCH_USAGE_INVALID_ARGUMENT: m\\u{2066}"
            ]
        );
        let lines = render_event_line(
            &json!({"type":"taskLog","taskId":"t","stream":"stderr","text":"a\u{1b}[31m\r\u{9b}"})
                .to_string(),
        );
        assert_eq!(lines, vec!["log t stderr: a\\x1b[31m\\r\\u{009B}"]);
    }

    #[test]
    fn run_stream_reports_spawn_and_missing_run_finished_fallbacks() {
        let mut out = Vec::new();
        let code = run_stream(
            Path::new("/definitely/missing/polyorch-child"),
            &[],
            "run",
            &mut out,
        );
        assert_eq!(code, 1);
        assert_eq!(
            String::from_utf8_lossy(&out),
            "error run: cannot start polyorch child\n"
        );

        let (code, text, _) = run_script("exit7", "exit 7");
        assert_eq!(code, 7);
        assert_eq!(
            text,
            "error run: child exited with status 7 without runFinished\n"
        );

        let (code, text, _) = run_script("signal", "kill -TERM $$");
        assert_eq!(code, 1);
        assert!(
            text.contains("error run: child exited with signal 15 without runFinished"),
            "{text}"
        );

        let (code, text, _) = run_script("sigkill", "kill -KILL $$");
        assert_eq!(code, 1);
        assert!(
            text.contains("error run: child exited with signal 9 without runFinished"),
            "{text}"
        );

        let (code, text, _) = run_script("exit0", "true");
        assert_eq!(code, 0);
        assert_eq!(text, "error run: child ended without runFinished\n");

        let (code, text, _) = run_script(
            "malformed",
            r#"printf 'not-json\n{"type":"runFinished"' ; exit 3"#,
        );
        assert_eq!(code, 3);
        assert!(text.contains("event: not-json"), "{text}");
        assert!(text.contains("event: {\"type\":\"runFinished\""), "{text}");
        assert!(
            text.contains("error run: child exited with status 3 without runFinished"),
            "{text}"
        );
    }

    #[test]
    fn run_stream_streams_large_stderr_truncates_long_lines_and_renders_finished() {
        let (code, text, elapsed) = run_script(
            "stderr",
            r#"i=0; while [ $i -lt 2500 ]; do echo "err-line-$i" >&2; i=$((i+1)); done; exit 0"#,
        );
        assert_eq!(code, 0, "{text}");
        assert!(elapsed < Duration::from_secs(10), "took {elapsed:?}");
        assert!(text.contains("stderr: err-line-0"), "{text}");
        assert!(text.contains("stderr: err-line-2499"), "{text}");
        assert!(text.contains("child ended without runFinished"), "{text}");

        let (code, text, elapsed) = run_script(
            "long",
            r#"printf '{"type":"runFinished","status":"success","exitCode":0,"counts":{"tasks":1},"runDir":".polyorch/runs/r","provenancePath":"p","diagnostics":[]}\n'; head -c 100000 /dev/zero | tr '\0' 'a'; echo"#,
        );
        assert_eq!(code, 0);
        assert!(elapsed < Duration::from_secs(10), "took {elapsed:?}");
        assert!(text.contains("run success exitCode=0 tasks=1"), "{text}");
        assert!(text.contains("<truncated>"), "missing truncation marker");
        assert!(text.lines().any(|line| line.starts_with("event: ")));
        assert!(text.len() < 200_000, "output unbounded: {}", text.len());

        let (code, text, _) = run_script("stderr-escape", r#"printf 'bad\033[31m\a\n' >&2; true"#);
        assert_eq!(code, 0);
        assert!(text.contains("stderr: bad\\x1b[31m\\x07"), "{text}");
        assert!(!text.contains('\x1b'));
    }

    struct FailingWriter {
        remaining: usize,
    }

    impl Write for FailingWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.remaining == 0 {
                return Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"));
            }
            let n = buf.len().min(self.remaining);
            self.remaining -= n;
            Ok(n)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn run_stream_handles_broken_pipe_without_hanging() {
        let path = temp_script(
            "broken-pipe",
            r#"i=0; while [ $i -lt 5000 ]; do echo "line-$i"; i=$((i+1)); done; exit 0"#,
        );
        let mut writer = FailingWriter { remaining: 8 };
        let started = Instant::now();
        let code = run_stream(&path, &[], "run", &mut writer);
        assert_eq!(code, 1);
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "broken pipe path hung"
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn run_refuses_dry_run_without_spawning() {
        let flags = Flags {
            dry_run: true,
            ..Flags::default()
        };
        let mut out = Vec::new();
        let code = run(&flags, &request("run", "task:hello"), &mut out);
        assert_eq!(code, 1);
        assert_eq!(
            String::from_utf8_lossy(&out),
            "error run: execution disabled (dry-run)\n"
        );
    }
}
