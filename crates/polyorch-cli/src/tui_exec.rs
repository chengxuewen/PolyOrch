//! TUI execution command parsing, safety gating, line classification, and
//! streaming child execution over the existing CLI engine.

#[cfg(test)]
use std::cell::Cell;
#[cfg(test)]
use std::collections::VecDeque;
use std::io::{self, IsTerminal, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use polyorch_core::event_log::{format_record, project_event_line};
use serde_json::Value;

use crate::tui::{render_error, render_query, sanitize_terminal_text};
use crate::{query_data, Flags};

const EXEC_VERBS: &[&str] = &polyorch_config::action_meta::STANDARD_VERBS;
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

#[cfg(test)]
pub(crate) static TEST_RUN_SERIAL: Mutex<()> = Mutex::new(());

#[cfg(test)]
pub(crate) fn test_serial_lock() -> std::sync::MutexGuard<'static, ()> {
    TEST_RUN_SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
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
        if pgid > 0 {
            let sent = unsafe { libc::kill(-pgid, libc::SIGKILL) == 0 };
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
            while std::time::Instant::now() < deadline {
                let mut status = 0;
                let rc = unsafe { libc::waitpid(pgid, &mut status, libc::WNOHANG) };
                if rc == pgid || rc < 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            return sent;
        }
    }
    false
}

pub(crate) fn cancel_running_child() -> bool {
    #[cfg(unix)]
    {
        signal_active_child(libc::SIGINT)
    }
    #[cfg(not(unix))]
    {
        false
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct TuiExecRequest {
    pub(crate) verb: String,
    pub(crate) selector: String,
    pub(crate) device: Option<String>,
    pub(crate) confirm: bool,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StreamLine {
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
        verb: verb.to_string(),
        selector: selector.to_string(),
        device: None,
        confirm: false,
    })
}

pub(crate) fn device_subcommand(verb: &str) -> Option<&'static str> {
    match verb {
        "device-run" => Some("run"),
        "device-install" => Some("install"),
        "device-stop-app" => Some("stop-app"),
        "device-stop" => Some("stop"),
        "device-start" => Some("start"),
        "device-uninstall" => Some("uninstall"),
        "device-erase" => Some("erase"),
        "device-delete" => Some("delete"),
        "device-logs" => Some("logs"),
        _ => None,
    }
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
                Some(reason) => TuiAction::Print(disabled_error(&request.verb, reason)),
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

fn valid_device_id(device: &str) -> bool {
    !device.is_empty()
        && !device.starts_with('-')
        && !device.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn device_child_args(
    request: &TuiExecRequest,
    flags: &Flags,
    sub: &str,
) -> Result<Vec<String>, String> {
    if flags.frozen {
        return Err("frozen disables device actions".to_string());
    }
    if request.selector.trim().is_empty() {
        return Err("selector is required".to_string());
    }
    let mut args = vec![
        "device".to_string(),
        sub.to_string(),
        request.selector.clone(),
    ];
    if matches!(sub, "run" | "install" | "stop-app" | "uninstall" | "logs") {
        if let Some(device) = &request.device {
            if !valid_device_id(device) {
                return Err("invalid device id".to_string());
            }
            args.push("--device".to_string());
            args.push(device.clone());
        }
    } else if let Some(device) = &request.device {
        if !valid_device_id(device) {
            return Err("invalid device id".to_string());
        }
    }
    args.push("--json".to_string());
    if let Some(manifest) = &flags.manifest {
        args.push("--manifest".to_string());
        args.push(manifest.clone());
    }
    if let Some(platform) = &flags.platform {
        args.push("--platform".to_string());
        args.push(platform.clone());
    }
    if let Some(env_id) = &flags.env {
        args.push("--env".to_string());
        args.push(env_id.clone());
    }
    if let Some(toolchain) = &flags.toolchain {
        args.push("--toolchain".to_string());
        args.push(toolchain.clone());
    }
    if request.confirm {
        args.push("--confirm".to_string());
    }
    Ok(args)
}

pub(crate) fn child_args(request: &TuiExecRequest, flags: &Flags) -> Result<Vec<String>, String> {
    if flags.locked && flags.frozen {
        return Err("--locked and --frozen are mutually exclusive".to_string());
    }
    if flags.dry_run {
        return Err("dry-run execution is disabled".to_string());
    }
    if let Some(sub) = device_subcommand(&request.verb) {
        return device_child_args(request, flags, sub);
    }
    let deps_verify = request.verb == "deps-verify";
    let mut args = if request.verb == "deps-install" || deps_verify {
        let mut args = vec!["deps".to_string(), "install".to_string()];
        if deps_verify {
            args.push("--frozen".to_string());
        }
        args.push(request.selector.clone());
        args.push("--json".to_string());
        args
    } else {
        vec![
            request.verb.to_string(),
            request.selector.clone(),
            "--json".to_string(),
        ]
    };
    if !deps_verify {
        if flags.locked {
            args.push("--locked".to_string());
        } else if flags.frozen {
            args.push("--frozen".to_string());
        }
    }
    if let Some(manifest) = &flags.manifest {
        args.push("--manifest".to_string());
        args.push(manifest.clone());
    }
    if let Some(platform) = &flags.platform {
        args.push("--platform".to_string());
        args.push(platform.clone());
    }
    if let Some(env_id) = &flags.env {
        args.push("--env".to_string());
        args.push(env_id.clone());
    }
    if let Some(toolchain) = &flags.toolchain {
        args.push("--toolchain".to_string());
        args.push(toolchain.clone());
    }
    if let Some(source) = &flags.source {
        args.push("--source".to_string());
        args.push(source.clone());
    }
    if let Some(jobs) = flags.jobs {
        args.push("--jobs".to_string());
        args.push(match jobs {
            polyorch_config::ParallelSetting::Auto => "auto".to_string(),
            polyorch_config::ParallelSetting::Fixed(n) => n.to_string(),
        });
    }
    if let Some(workers) = flags.workers {
        args.push("--workers".to_string());
        args.push(match workers {
            polyorch_config::ParallelSetting::Auto => "auto".to_string(),
            polyorch_config::ParallelSetting::Fixed(n) => n.to_string(),
        });
    }
    if flags.keep_going {
        args.push("--keep-going".to_string());
    }
    if request.verb == "deploy" {
        args.push("--confirm".to_string());
    }
    if request.verb == "install" && flags.replace {
        args.push("--replace".to_string());
    }
    if let Some(out_dir) = &flags.out_dir {
        args.push("--out-dir".to_string());
        args.push(out_dir.clone());
    }
    if let Some(prefix) = &flags.prefix {
        args.push("--prefix".to_string());
        args.push(prefix.clone());
    }
    if let Some(destination) = &flags.destination {
        args.push("--destination".to_string());
        args.push(destination.clone());
    }
    Ok(args)
}

pub(crate) fn render_event_line(line: &str) -> Vec<String> {
    project_event_line(line)
        .into_iter()
        .map(|record| format_record(&record))
        .collect()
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

const STREAM_IDLE_WAIT: Duration = Duration::from_millis(20);

#[cfg(test)]
thread_local! {
    static IDLE_WAIT_COUNT: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_idle_wait_count() {
    IDLE_WAIT_COUNT.with(|count| count.set(0));
}

#[cfg(test)]
pub(crate) fn take_idle_wait_count() -> usize {
    IDLE_WAIT_COUNT.with(|count| count.replace(0))
}

fn bump_idle_wait_counter() {
    #[cfg(test)]
    IDLE_WAIT_COUNT.with(|count| count.set(count.get() + 1));
}

pub(crate) fn stream_idle_wait_step(bump: &mut impl FnMut(), sleep: &mut impl FnMut(Duration)) {
    sleep(STREAM_IDLE_WAIT);
    bump();
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum StreamEvent {
    Data(Vec<u8>),
    Eof,
    Pending,
}

trait StreamSource {
    fn poll_read(&mut self, timeout: Duration) -> io::Result<StreamEvent>;
}

struct FdStreamSource<R: Read + AsRawFd> {
    reader: R,
    fd: RawFd,
}

impl<R: Read + AsRawFd> FdStreamSource<R> {
    fn new(reader: R) -> Self {
        let fd = reader.as_raw_fd();
        Self { reader, fd }
    }
}

impl<R: Read + AsRawFd> StreamSource for FdStreamSource<R> {
    fn poll_read(&mut self, timeout: Duration) -> io::Result<StreamEvent> {
        let mut pfd = libc::pollfd {
            fd: self.fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let timeout_ms = timeout.as_millis().min(i32::MAX as u128) as i32;
        let rc = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
        if rc < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                return Ok(StreamEvent::Pending);
            }
            return Err(err);
        }
        if rc == 0 {
            return Ok(StreamEvent::Pending);
        }
        if pfd.revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) == 0 {
            return Ok(StreamEvent::Pending);
        }
        let mut chunk = [0u8; 8192];
        match self.reader.read(&mut chunk) {
            Ok(0) => Ok(StreamEvent::Eof),
            Ok(n) => Ok(StreamEvent::Data(chunk[..n].to_vec())),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => Ok(StreamEvent::Pending),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
struct ScriptedStreamSource {
    script: VecDeque<io::Result<StreamEvent>>,
}

#[cfg(test)]
impl ScriptedStreamSource {
    fn new(script: Vec<io::Result<StreamEvent>>) -> Self {
        Self {
            script: script.into(),
        }
    }
}

#[cfg(test)]
impl StreamSource for ScriptedStreamSource {
    fn poll_read(&mut self, _timeout: Duration) -> io::Result<StreamEvent> {
        self.script.pop_front().unwrap_or(Ok(StreamEvent::Eof))
    }
}

fn read_bounded_lines<S: StreamSource>(
    mut source: S,
    stream: StreamKind,
    tx: SyncSender<StreamLine>,
    stop: std::sync::Arc<AtomicBool>,
) {
    let mut buf: Vec<u8> = Vec::with_capacity(8192);
    let mut truncated = false;

    let send_line = |text: String| -> bool {
        let mut line = StreamLine { stream, text };
        loop {
            if stop.load(Ordering::SeqCst) {
                return false;
            }
            match tx.try_send(line) {
                Ok(()) => return true,
                Err(mpsc::TrySendError::Full(returned)) => {
                    line = returned;
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(mpsc::TrySendError::Disconnected(_)) => return false,
            }
        }
    };
    let flush_final = |buf: &mut Vec<u8>, truncated: &mut bool| {
        if !buf.is_empty() || *truncated {
            let mut text = String::from_utf8_lossy(buf).into_owned();
            if *truncated {
                text.push_str(TRUNCATED_MARKER);
            }
            let _ = send_line(text);
            buf.clear();
            *truncated = false;
        }
    };

    loop {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        match source.poll_read(Duration::from_millis(50)) {
            Ok(StreamEvent::Pending) => continue,
            Ok(StreamEvent::Eof) => {
                flush_final(&mut buf, &mut truncated);
                return;
            }
            Ok(StreamEvent::Data(chunk)) => {
                for &byte in &chunk {
                    if byte == b'\n' {
                        let mut text = String::from_utf8_lossy(&buf).into_owned();
                        if truncated {
                            text.push_str(TRUNCATED_MARKER);
                        }
                        if !send_line(text) {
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
            Err(_) => {
                flush_final(&mut buf, &mut truncated);
                return;
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum StreamPoll {
    Item(StreamLine),
    Idle,
    Disconnected,
}

pub(crate) fn poll_stream_rx(
    rx: &mut Option<Receiver<StreamLine>>,
    rx_closed: &mut bool,
    timeout: Duration,
) -> StreamPoll {
    if *rx_closed {
        bump_idle_wait_counter();
        return StreamPoll::Idle;
    }
    let Some(receiver) = rx.as_ref() else {
        *rx_closed = true;
        bump_idle_wait_counter();
        return StreamPoll::Disconnected;
    };
    match receiver.recv_timeout(timeout) {
        Ok(item) => StreamPoll::Item(item),
        Err(RecvTimeoutError::Timeout) => {
            bump_idle_wait_counter();
            StreamPoll::Idle
        }
        Err(RecvTimeoutError::Disconnected) => {
            *rx_closed = true;
            bump_idle_wait_counter();
            StreamPoll::Disconnected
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

#[cfg(unix)]
struct ChildPidGuard {
    pgid: i32,
    armed: bool,
}

#[cfg(unix)]
impl ChildPidGuard {
    fn arm(pgid: i32) -> Self {
        CHILD_PGID.store(pgid, Ordering::SeqCst);
        Self { pgid, armed: true }
    }

    fn disarm(mut self) {
        self.armed = false;
        let _ = CHILD_PGID.compare_exchange(self.pgid, 0, Ordering::SeqCst, Ordering::SeqCst);
    }
}

#[cfg(unix)]
impl Drop for ChildPidGuard {
    fn drop(&mut self) {
        if self.armed {
            unsafe {
                libc::kill(-self.pgid, libc::SIGKILL);
            }
            let deadline = Instant::now() + Duration::from_millis(500);
            while Instant::now() < deadline {
                let mut status = 0;
                let rc = unsafe { libc::waitpid(self.pgid, &mut status, libc::WNOHANG) };
                if rc == self.pgid || rc < 0 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let _ = CHILD_PGID.compare_exchange(self.pgid, 0, Ordering::SeqCst, Ordering::SeqCst);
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StreamSignalMode {
    Managed,
    External,
}

fn emit_stream_item(
    item: StreamLine,
    output: &mut dyn Write,
    saw_run_finished: &mut bool,
    observer: &mut dyn FnMut(&Value),
    render_events: bool,
) -> bool {
    let lines = match item.stream {
        StreamKind::Stdout => {
            if event_type_is(&item.text, "runFinished") {
                *saw_run_finished = true;
            }
            let mut is_event = false;
            if let Ok(value) = serde_json::from_str::<Value>(&item.text) {
                if value.is_object() {
                    is_event = true;
                    observer(&value);
                }
            }
            if is_event && !render_events {
                Vec::new()
            } else {
                render_event_line(&item.text)
            }
        }
        StreamKind::Stderr => {
            vec![format!("stderr: {}", sanitize_terminal_text(&item.text))]
        }
    };
    for line in lines {
        if !write_stream_line(output, &line) {
            return false;
        }
    }
    true
}

#[cfg(test)]
pub(crate) fn run_stream(
    program: &Path,
    args: &[String],
    verb: &str,
    output: &mut dyn Write,
) -> i32 {
    run_stream_with_mode(program, args, verb, output, StreamSignalMode::Managed)
}

#[cfg(test)]
pub(crate) fn run_stream_with_mode(
    program: &Path,
    args: &[String],
    verb: &str,
    output: &mut dyn Write,
    mode: StreamSignalMode,
) -> i32 {
    run_stream_with_mode_observer(program, args, verb, output, mode, &mut |_| {})
}

#[cfg(test)]
pub(crate) fn run_stream_with_mode_observer(
    program: &Path,
    args: &[String],
    verb: &str,
    output: &mut dyn Write,
    mode: StreamSignalMode,
    observer: &mut dyn FnMut(&Value),
) -> i32 {
    run_stream_with_mode_observer_render(program, args, verb, output, mode, observer, true)
}

#[allow(clippy::too_many_arguments)]
fn run_stream_with_mode_observer_render(
    program: &Path,
    args: &[String],
    verb: &str,
    output: &mut dyn Write,
    mode: StreamSignalMode,
    observer: &mut dyn FnMut(&Value),
    render_events: bool,
) -> i32 {
    let _lock = match STREAM_RUN_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    #[cfg(unix)]
    let signal_guard = if mode == StreamSignalMode::Managed {
        Some(SignalGuard::install())
    } else {
        None
    };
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
    let pgid = child.id() as i32;
    #[cfg(unix)]
    let pid_guard = ChildPidGuard::arm(pgid);
    #[cfg(unix)]
    if mode == StreamSignalMode::Managed {
        let pending = PARENT_SIGNAL.swap(0, Ordering::SeqCst);
        if pending != 0 {
            unsafe {
                libc::kill(-pgid, pending);
            }
        }
    }
    if mode == StreamSignalMode::External
        && crate::tui_terminal::debug_hook_enabled("POLYORCH_TUI_TEST_WORKER_PANIC")
    {
        panic!("POLYORCH_TUI_TEST_WORKER_PANIC");
    }
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = mpsc::sync_channel::<StreamLine>(CHANNEL_BOUND);
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let mut write_failed = false;
    let mut saw_run_finished = false;
    let mut exit_status = None;
    let mut child_finished = false;
    let mut grace_deadline: Option<Instant> = None;
    let tx_err = tx.clone();
    let tx_out = tx;
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        if let Some(stdout) = stdout {
            let reader_stop = std::sync::Arc::clone(&stop);
            handles.push(scope.spawn(move || {
                read_bounded_lines(
                    FdStreamSource::new(stdout),
                    StreamKind::Stdout,
                    tx_out,
                    reader_stop,
                )
            }));
        } else {
            drop(tx_out);
        }
        if let Some(stderr) = stderr {
            let reader_stop = std::sync::Arc::clone(&stop);
            handles.push(scope.spawn(move || {
                read_bounded_lines(
                    FdStreamSource::new(stderr),
                    StreamKind::Stderr,
                    tx_err,
                    reader_stop,
                )
            }));
        } else {
            drop(tx_err);
        }
        let mut rx = Some(rx);
        let mut rx_closed = false;
        loop {
            let mut drained = 0usize;
            while drained < 1024 {
                match rx.as_ref().expect("rx present").try_recv() {
                    Ok(item) => {
                        drained += 1;
                        if !write_failed
                            && !emit_stream_item(
                                item,
                                output,
                                &mut saw_run_finished,
                                observer,
                                render_events,
                            )
                        {
                            write_failed = true;
                            break;
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        rx_closed = true;
                        break;
                    }
                }
            }
            if write_failed {
                #[cfg(unix)]
                unsafe {
                    libc::kill(-pgid, libc::SIGTERM);
                }
                let term_deadline = Instant::now() + Duration::from_secs(1);
                while Instant::now() < term_deadline {
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            exit_status = Some(status);
                            child_finished = true;
                            break;
                        }
                        Ok(None) => {}
                        Err(_) => break,
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                if exit_status.is_none() {
                    #[cfg(unix)]
                    unsafe {
                        libc::kill(-pgid, libc::SIGKILL);
                    }
                    if let Ok(status) = child.wait() {
                        exit_status = Some(status);
                        child_finished = true;
                    }
                }
                break;
            }
            if !child_finished && exit_status.is_none() {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        exit_status = Some(status);
                        child_finished = true;
                        grace_deadline = Some(Instant::now() + Duration::from_millis(250));
                    }
                    Ok(None) => {}
                    Err(_) => {
                        child_finished = true;
                        break;
                    }
                }
            }
            if child_finished && rx_closed {
                break;
            }
            if child_finished {
                if let Some(deadline) = grace_deadline {
                    if Instant::now() >= deadline {
                        break;
                    }
                }
            }
            if drained > 0 {
                continue;
            }
            match poll_stream_rx(&mut rx, &mut rx_closed, Duration::from_millis(20)) {
                StreamPoll::Item(item) => {
                    if !emit_stream_item(
                        item,
                        output,
                        &mut saw_run_finished,
                        observer,
                        render_events,
                    ) {
                        write_failed = true;
                    }
                }
                StreamPoll::Idle | StreamPoll::Disconnected => {
                    if !(child_finished && rx_closed) {
                        stream_idle_wait_step(&mut bump_idle_wait_counter, &mut |delay| {
                            std::thread::sleep(delay);
                        });
                    }
                }
            }
        }
        stop.store(true, Ordering::SeqCst);
        drop(rx);
        for handle in handles {
            let _ = handle.join();
        }
    });
    let exit = match exit_status {
        Some(status) => Ok(status),
        None => child.wait(),
    };
    #[cfg(unix)]
    {
        unsafe {
            libc::kill(-pgid, libc::SIGKILL);
        }
        pid_guard.disarm();
    }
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
    run_with_mode(flags, request, output, StreamSignalMode::Managed)
}

pub(crate) fn run_with_mode(
    flags: &Flags,
    request: &TuiExecRequest,
    output: &mut dyn Write,
    mode: StreamSignalMode,
) -> i32 {
    run_with_mode_observer(flags, request, output, mode, &mut |_| {})
}

pub(crate) fn run_with_mode_observer(
    flags: &Flags,
    request: &TuiExecRequest,
    output: &mut dyn Write,
    mode: StreamSignalMode,
    observer: &mut dyn FnMut(&Value),
) -> i32 {
    run_with_mode_observer_options(flags, request, output, mode, observer, false)
}

pub(crate) fn run_with_mode_observer_options(
    flags: &Flags,
    request: &TuiExecRequest,
    output: &mut dyn Write,
    mode: StreamSignalMode,
    observer: &mut dyn FnMut(&Value),
    suppress_event_lines: bool,
) -> i32 {
    if flags.dry_run {
        let _ = write_stream_line(output, &disabled_error(&request.verb, "dry-run"));
        return 1;
    }
    let args = match child_args(request, flags) {
        Ok(args) => args,
        Err(error) => {
            let _ = write_stream_line(
                output,
                &stream_error_line(&request.verb, &sanitize_terminal_text(&error)),
            );
            return 1;
        }
    };
    let program = match std::env::current_exe() {
        Ok(program) => program,
        Err(_) => {
            let _ = write_stream_line(
                output,
                &stream_error_line(&request.verb, "cannot locate current executable"),
            );
            return 1;
        }
    };
    run_stream_with_mode_observer_render(
        &program,
        &args,
        &request.verb,
        output,
        mode,
        observer,
        !suppress_event_lines,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    fn serial() -> std::sync::MutexGuard<'static, ()> {
        test_serial_lock()
    }

    fn request(verb: &'static str, selector: &str) -> TuiExecRequest {
        TuiExecRequest {
            verb: verb.to_string(),
            selector: selector.to_string(),
            device: None,
            confirm: false,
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

    fn collect_stream(rx: Receiver<StreamLine>) -> Vec<String> {
        let mut out = Vec::new();
        while let Ok(item) = rx.recv_timeout(Duration::from_millis(50)) {
            out.push(item.text);
        }
        out
    }

    #[test]
    fn read_bounded_lines_emits_unterminated_final_line_once_eof_and_error() {
        let _serial = serial();
        let (tx, rx) = mpsc::sync_channel(16);
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let source = ScriptedStreamSource::new(vec![
            Ok(StreamEvent::Data(b"x".to_vec())),
            Ok(StreamEvent::Eof),
        ]);
        read_bounded_lines(source, StreamKind::Stdout, tx, stop);
        assert_eq!(collect_stream(rx), vec!["x".to_string()]);

        let (tx, rx) = mpsc::sync_channel(16);
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let source = ScriptedStreamSource::new(vec![
            Ok(StreamEvent::Data(b"y".to_vec())),
            Err(io::Error::other("read failure")),
        ]);
        read_bounded_lines(source, StreamKind::Stdout, tx, stop);
        assert_eq!(collect_stream(rx), vec!["y".to_string()]);

        let (tx, rx) = mpsc::sync_channel(16);
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let long = vec![b'a'; MAX_LINE_BYTES + 10];
        let source = ScriptedStreamSource::new(vec![
            Ok(StreamEvent::Pending),
            Ok(StreamEvent::Data(long)),
            Ok(StreamEvent::Eof),
        ]);
        read_bounded_lines(source, StreamKind::Stdout, tx, stop);
        let lines = collect_stream(rx);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].ends_with(TRUNCATED_MARKER), "{}", lines[0].len());
    }

    #[test]
    fn poll_stream_rx_idle_on_closed_receiver_and_increments_wait_counter() {
        let _serial = serial();
        reset_idle_wait_count();
        let (_tx, rx) = mpsc::sync_channel::<StreamLine>(1);
        let mut rx = Some(rx);
        let mut closed = true;
        assert_eq!(
            poll_stream_rx(&mut rx, &mut closed, Duration::from_millis(1)),
            StreamPoll::Idle
        );
        assert_eq!(take_idle_wait_count(), 1);

        let (tx, rx) = mpsc::sync_channel::<StreamLine>(1);
        drop(tx);
        let mut rx = Some(rx);
        let mut closed = false;
        reset_idle_wait_count();
        assert_eq!(
            poll_stream_rx(&mut rx, &mut closed, Duration::from_millis(1)),
            StreamPoll::Disconnected
        );
        assert!(closed);
        assert_eq!(take_idle_wait_count(), 1);

        let (tx, rx) = mpsc::sync_channel::<StreamLine>(1);
        tx.send(StreamLine {
            stream: StreamKind::Stdout,
            text: "hello".into(),
        })
        .unwrap();
        let mut rx = Some(rx);
        let mut closed = false;
        match poll_stream_rx(&mut rx, &mut closed, Duration::from_millis(1)) {
            StreamPoll::Item(item) => assert_eq!(item.text, "hello"),
            other => panic!("unexpected poll result {other:?}"),
        }
        assert_eq!(
            poll_stream_rx(&mut rx, &mut closed, Duration::from_millis(1)),
            StreamPoll::Idle
        );
    }

    #[test]
    fn stream_idle_wait_step_uses_backoff_and_thread_local_count() {
        let _serial = serial();
        reset_idle_wait_count();
        let mut sleeps = Vec::new();
        let mut bumps = 0usize;
        stream_idle_wait_step(&mut || bumps += 1, &mut |delay| sleeps.push(delay));
        assert_eq!(sleeps, vec![Duration::from_millis(20)]);
        assert_eq!(bumps, 1);
        stream_idle_wait_step(&mut bump_idle_wait_counter, &mut |_| {});
        assert_eq!(take_idle_wait_count(), 1);
        stream_idle_wait_step(&mut bump_idle_wait_counter, &mut |_| {});
        let other = std::thread::spawn(|| {
            let before = take_idle_wait_count();
            stream_idle_wait_step(&mut bump_idle_wait_counter, &mut |_| {});
            let after = take_idle_wait_count();
            (before, after)
        })
        .join()
        .unwrap();
        assert_eq!(other, (0, 1));
        assert_eq!(take_idle_wait_count(), 1);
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
    fn child_args_never_forward_plain_mouse_or_color() {
        let flags = Flags {
            plain: true,
            no_mouse: true,
            no_color: true,
            ..Flags::default()
        };
        let request = parse_exec_request("build", Some("target:demo")).unwrap();
        let args = child_args(&request, &flags).unwrap();
        for forbidden in ["--plain", "--no-mouse", "--no-color"] {
            assert!(args.iter().all(|arg| arg != forbidden), "{args:?}");
        }
        assert_eq!(args, vec!["build", "target:demo", "--json"]);
    }

    #[test]
    fn child_args_dispatch_deps_actions_and_forward_toolchain() {
        let flags = Flags {
            toolchain: Some("pixi".into()),
            locked: true,
            ..Flags::default()
        };
        let install = TuiExecRequest {
            verb: "deps-install".to_string(),
            selector: "dv".into(),
            device: None,
            confirm: false,
        };
        assert_eq!(
            child_args(&install, &flags).unwrap(),
            vec![
                "deps",
                "install",
                "dv",
                "--json",
                "--locked",
                "--toolchain",
                "pixi"
            ]
        );
        let verify = TuiExecRequest {
            verb: "deps-verify".to_string(),
            selector: "dv".into(),
            device: None,
            confirm: false,
        };
        assert_eq!(
            child_args(&verify, &flags).unwrap(),
            vec![
                "deps",
                "install",
                "--frozen",
                "dv",
                "--json",
                "--toolchain",
                "pixi"
            ]
        );
        let build = parse_exec_request("build", Some("target:demo")).unwrap();
        assert_eq!(
            child_args(&build, &flags).unwrap(),
            vec![
                "build",
                "target:demo",
                "--json",
                "--locked",
                "--toolchain",
                "pixi"
            ]
        );
    }

    #[test]
    fn child_args_install_replace_is_scoped_to_install() {
        let flags = Flags {
            replace: true,
            ..Flags::default()
        };
        let install = request("install", "target:demo");
        let args = child_args(&install, &flags).unwrap();
        assert!(args.contains(&"--replace".to_string()), "{args:?}");
        let build = request("build", "target:demo");
        let build_args = child_args(&build, &flags).unwrap();
        assert!(
            !build_args.contains(&"--replace".to_string()),
            "{build_args:?}"
        );
    }

    #[test]
    fn child_args_forwards_env_override() {
        let aliases = ["--plain", "--no-mouse", "--no-color"];
        let flags = Flags {
            env: Some("clang".into()),
            plain: true,
            no_mouse: true,
            no_color: true,
            ..Flags::default()
        };
        let request = parse_exec_request("build", Some("target:demo")).unwrap();
        let args = child_args(&request, &flags).unwrap();
        assert_eq!(
            args,
            vec!["build", "target:demo", "--json", "--env", "clang"]
        );
        for forbidden in aliases {
            assert!(args.iter().all(|arg| arg != forbidden), "{args:?}");
        }
    }

    #[test]
    fn exec_verb_matrix_and_parser_errors() {
        for verb in polyorch_config::action_meta::STANDARD_VERBS {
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
                verb: "run".to_string(),
                selector: "task:hello".into(),
                device: None,
                confirm: false,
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
            jobs: Some(polyorch_config::ParallelSetting::Fixed(4)),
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
        let ts = "2026-12-27T12:27:15Z";
        let lines = render_event_line(
            &json!({"type":"runStarted","timestamp":ts,"command":"run","mode":"default","platform":"linux-x64","runId":"r1"}).to_string(),
        );
        assert_eq!(
            lines,
            vec![format!(
                "{ts} run start command=run mode=default platform=linux-x64 runId=r1"
            )]
        );
        let lines = render_event_line(
            &json!({"type":"runStarted","command":"run","mode":"default","platform":"linux-x64","runId":"r1"}).to_string(),
        );
        assert_eq!(
            lines,
            vec!["- run start command=run mode=default platform=linux-x64 runId=r1"]
        );

        let lines = render_event_line(
            &json!({"type":"taskStarted","timestamp":ts,"taskId":"build","kind":"native","ref":"target:a","verb":"test"}).to_string(),
        );
        assert_eq!(lines, vec![format!("{ts} task a#test start kind=native")]);
        let lines = render_event_line(
            &json!({"type":"taskStarted","timestamp":ts,"taskId":"build","kind":"native","ref":"target:a"})
                .to_string(),
        );
        assert_eq!(lines, vec![format!("{ts} task a start kind=native")]);

        let lines = render_event_line(
            &json!({"type":"taskLog","timestamp":ts,"taskId":"t","stream":"stdout","text":"one\n\ntwo\r\n"})
                .to_string(),
        );
        assert_eq!(
            lines,
            vec![
                format!("{ts} log t stdout: one"),
                format!("{ts} log t stdout: "),
                format!("{ts} log t stdout: two")
            ]
        );
        let lines = render_event_line(
            &json!({"type":"taskLog","timestamp":ts,"taskId":"t","stream":"stderr","text":""})
                .to_string(),
        );
        assert_eq!(lines, vec![format!("{ts} log t stderr: ")]);
        let lines = render_event_line(
            &json!({"type":"taskLog","timestamp":ts,"taskId":"t","stream":"stdout"}).to_string(),
        );
        assert_eq!(lines, vec![format!("{ts} log t stdout: -")]);
        let lines = render_event_line(
            &json!({"type":"taskLog","timestamp":ts,"taskId":"t","stream":"stdout","ref":"target:a","verb":"build","text":"ok"}).to_string(),
        );
        assert_eq!(lines, vec![format!("{ts} log t stdout: ok")]);

        let lines = render_event_line(
            &json!({"type":"taskDiagnostic","timestamp":ts,"taskId":"t","diagnostic":{"code":"POLYORCH_USAGE_INVALID_ARGUMENT","severity":"warning","message":"bad\u{1b}[31m"}}).to_string(),
        );
        assert_eq!(
            lines,
            vec![format!(
                "{ts} diagnostic warning t POLYORCH_USAGE_INVALID_ARGUMENT: bad\\x1b[31m"
            )]
        );
        let lines = render_event_line(
            &json!({"type":"taskDiagnostic","timestamp":ts,"taskId":"t","diagnostic":"bad"})
                .to_string(),
        );
        assert!(
            lines[0].starts_with(&format!("{ts} event: {{")),
            "{lines:?}"
        );

        let lines = render_event_line(
            &json!({"type":"taskArtifact","timestamp":ts,"taskId":"t","artifact":{"id":"artifact:a/lib"}})
                .to_string(),
        );
        assert_eq!(lines, vec![format!("{ts} artifact t artifact:a/lib")]);
        let lines = render_event_line(
            &json!({"type":"taskArtifact","timestamp":ts,"taskId":"t","artifact":{}}).to_string(),
        );
        assert_eq!(lines, vec![format!("{ts} artifact t -")]);

        for status in ["success", "failed", "skipped", "cancelled", "timed_out"] {
            let lines = render_event_line(
                &json!({"type":"taskFinished","timestamp":ts,"taskId":"t","status":status,"exitCode":1,"durationMs":7}).to_string(),
            );
            assert_eq!(
                lines,
                vec![format!("{ts} task t {status} exit=1 duration=7")]
            );
        }
        let lines = render_event_line(
            &json!({"type":"taskFinished","timestamp":ts,"taskId":"t","status":"failed","exitCode":"bad","durationMs":-1}).to_string(),
        );
        assert_eq!(
            lines,
            vec![format!("{ts} task t failed exit=- duration=-1")]
        );
        let lines = render_event_line(
            &json!({"type":"taskFinished","timestamp":ts,"taskId":"t","status":"success"})
                .to_string(),
        );
        assert_eq!(
            lines,
            vec![format!("{ts} task t success exit=- duration=-")]
        );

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
                &json!({"type":"runFinished","timestamp":ts,"status":status,"exitCode":0,"counts":{"tasks":2},"runDir":".polyorch/runs/r","provenancePath":".polyorch/runs/r/provenance.json","diagnostics":[]}).to_string(),
            );
            assert_eq!(
                lines,
                vec![format!(
                    "{ts} run {status} exitCode=0 tasks=2  runDir  provenance"
                )]
            );
        }
        let lines = render_event_line(
            &json!({"type":"runFinished","timestamp":ts,"status":"validation_failed","diagnostics":[{"code":"POLYORCH_USAGE_INVALID_ARGUMENT","severity":"warning","message":"no\u{7f}"},{"code":"E","severity":"error","message":"x"}]}).to_string(),
        );
        assert_eq!(
            lines,
            vec![
                format!("{ts} run validation_failed exitCode=- tasks=- runDir=- provenance=-"),
                format!("{ts} diagnostic warning POLYORCH_USAGE_INVALID_ARGUMENT: no\\x7f"),
                format!("{ts} diagnostic error E: x")
            ]
        );
        let lines = render_event_line(
            &json!({"type":"runFinished","timestamp":ts,"status":"failed","counts":{},"diagnostics":null})
                .to_string(),
        );
        assert_eq!(
            lines,
            vec![format!(
                "{ts} run failed exitCode=- tasks=- runDir=- provenance=-"
            )]
        );

        let raw = "not json\u{1b}[31m";
        assert_eq!(
            render_event_line(raw),
            vec!["- event: not json\\x1b[31m".to_string()]
        );
        assert_eq!(render_event_line("[]"), vec!["- event: []"]);
        assert_eq!(
            render_event_line(&json!({"type":"unknown","x":"a\nb\u{9b}"}).to_string()),
            vec!["- event: {\"type\":\"unknown\",\"x\":\"a\\nb\\u{009B}\"}"]
        );
        assert_eq!(render_event_line(""), vec!["- event: "]);
    }

    #[test]
    fn render_event_line_sanitizes_every_field() {
        let ts = "2026-12-27T12:27:15Z";
        let lines = render_event_line(
            &json!({"type":"runStarted","timestamp":ts,"command":"run\u{1b}[31m","mode":"default\r","platform":"linux-x64","runId":"a\u{202e}b"}).to_string(),
        );
        assert_eq!(
            lines,
            vec![format!("{ts} run start command=run\\x1b[31m mode=default\\r platform=linux-x64 runId=a\\u{{202E}}b")]
        );
        let lines = render_event_line(
            &json!({"type":"runFinished","timestamp":ts,"status":"failed","exitCode":1,"counts":{"tasks":1},"runDir":"dir\u{7f}","provenancePath":"p\u{9b}","diagnostics":[{"code":"POLYORCH_USAGE_INVALID_ARGUMENT","severity":"note","message":"m\u{2066}"}]}).to_string(),
        );
        assert_eq!(
            lines,
            vec![
                format!(
                    "{ts} run failed exitCode=1 tasks=1 runDir=dir\\x7f provenance=p\\u{{009B}}"
                ),
                format!("{ts} diagnostic note POLYORCH_USAGE_INVALID_ARGUMENT: m\\u{{2066}}")
            ]
        );
        let lines = render_event_line(
            &json!({"type":"taskLog","timestamp":ts,"taskId":"t","stream":"stderr","text":"a\u{1b}[31m\r\u{9b}"})
                .to_string(),
        );
        assert_eq!(
            lines,
            vec![format!("{ts} log t stderr: a\\x1b[31m\\r\\u{{009B}}")]
        );
    }

    #[test]
    fn run_stream_reports_spawn_and_missing_run_finished_fallbacks() {
        let _serial = serial();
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
        let _serial = serial();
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
        assert!(text.lines().any(|line| line.starts_with("- event: ")));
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
        let _serial = serial();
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
    fn run_stream_write_failure_kills_group_within_bounds() {
        let _serial = serial();
        let path = temp_script(
            "write-fail-external",
            "i=0; while [ $i -lt 2000 ]; do echo line-$i; i=$((i+1)); done; sleep 30",
        );
        let mut writer = FailingWriter { remaining: 0 };
        let started = Instant::now();
        let code = run_stream_with_mode(&path, &[], "run", &mut writer, StreamSignalMode::External);
        assert_eq!(code, 1);
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "write failure path took {:?}",
            started.elapsed()
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn run_stream_external_mode_does_not_install_signal_handlers() {
        let _serial = serial();
        let path = temp_script(
            "external-ok",
            r#"printf '{"type":"runFinished","status":"success","exitCode":0,"counts":{"tasks":1},"runDir":"r","provenancePath":"p","diagnostics":[]}
'"#,
        );
        let mut before: libc::sigaction = unsafe { std::mem::zeroed() };
        let mut after: libc::sigaction = unsafe { std::mem::zeroed() };
        unsafe {
            libc::sigaction(libc::SIGINT, std::ptr::null(), &mut before);
        }
        let mut out = Vec::new();
        let code = run_stream_with_mode(&path, &[], "run", &mut out, StreamSignalMode::External);
        assert_eq!(code, 0, "{}", String::from_utf8_lossy(&out));
        assert!(String::from_utf8_lossy(&out).contains("run success exitCode=0"));
        unsafe {
            libc::sigaction(libc::SIGINT, std::ptr::null(), &mut after);
        }
        assert_eq!(before.sa_sigaction, after.sa_sigaction);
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
    #[test]
    fn child_args_device_commands_forward_device_json_and_confirm() {
        let mut run = request("device-run", "target:app");
        run.device = Some("pixel_avd".into());
        assert_eq!(
            child_args(&run, &Flags::default()).unwrap(),
            vec![
                "device",
                "run",
                "target:app",
                "--device",
                "pixel_avd",
                "--json"
            ]
        );
        run.confirm = true;
        assert_eq!(
            child_args(&run, &Flags::default()).unwrap(),
            vec![
                "device",
                "run",
                "target:app",
                "--device",
                "pixel_avd",
                "--json",
                "--confirm"
            ]
        );
        let mut stop = request("device-stop", "pixel_avd");
        stop.confirm = true;
        assert_eq!(
            child_args(&stop, &Flags::default()).unwrap(),
            vec!["device", "stop", "pixel_avd", "--json", "--confirm"]
        );
        let install = request("device-install", "target:app");
        let flags = Flags {
            frozen: true,
            ..Flags::default()
        };
        assert_eq!(
            child_args(&install, &flags).unwrap_err(),
            "frozen disables device actions"
        );
        let mut bad = request("device-run", "target:app");
        bad.device = Some("-evil".into());
        assert_eq!(
            child_args(&bad, &Flags::default()).unwrap_err(),
            "invalid device id"
        );
    }

    #[test]
    fn render_event_line_parses_device_kind_events() {
        let ts = "2026-12-30T12:00:00Z";
        let started = render_event_line(
            &json!({"schemaVersion":1,"seq":1,"type":"taskStarted","timestamp":ts,"taskId":"device-install","kind":"device","ref":"target:app#device-run"}).to_string(),
        );
        assert_eq!(len_one(&started), 1);
        assert!(started[0].contains("kind=device"), "{started:?}");
        let finished = render_event_line(
            &json!({"schemaVersion":1,"seq":2,"type":"taskFinished","timestamp":ts,"taskId":"device-install","status":"success","exitCode":0,"durationMs":0,"ref":"target:app#device-run"}).to_string(),
        );
        assert_eq!(len_one(&finished), 1);
        assert!(finished[0].contains("success"), "{finished:?}");
    }

    fn len_one(lines: &[String]) -> usize {
        lines.len()
    }

    #[test]
    fn child_args_deploy_confirm_and_action_option_overrides() {
        let flags = Flags {
            out_dir: Some("dist/out".into()),
            prefix: Some("install/root".into()),
            destination: Some("registry.example/pkg".into()),
            ..Flags::default()
        };
        let deploy = request("deploy", "target:python");
        let args = child_args(&deploy, &flags).unwrap();
        assert_eq!(args[0], "deploy");
        assert_eq!(args[1], "target:python");
        assert!(args.contains(&"--confirm".to_string()), "{args:?}");
        assert_eq!(
            args.windows(2)
                .find(|pair| pair[0] == "--out-dir")
                .map(|pair| pair[1].as_str()),
            Some("dist/out")
        );
        assert_eq!(
            args.windows(2)
                .find(|pair| pair[0] == "--prefix")
                .map(|pair| pair[1].as_str()),
            Some("install/root")
        );
        assert_eq!(
            args.windows(2)
                .find(|pair| pair[0] == "--destination")
                .map(|pair| pair[1].as_str()),
            Some("registry.example/pkg")
        );
        let build = request("build", "target:python");
        let build_args = child_args(&build, &Flags::default()).unwrap();
        assert!(
            !build_args.contains(&"--confirm".to_string()),
            "{build_args:?}"
        );
        for verb in ["configure", "install", "deploy"] {
            let req = parse_exec_request(verb, Some("target:python")).unwrap();
            assert_eq!(req.verb, verb);
        }
    }
}
