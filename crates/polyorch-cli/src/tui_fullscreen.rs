//! Full-screen interactive TUI frontend over the existing query and execution
//! engine. Terminal/session ownership and rendering live here; scheduling and
//! secret redaction stay in the CLI child engine.

use std::cell::Cell;
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io::{self, IsTerminal, Write};
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::sync::{Once, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use polyorch_core::diag::PolyError;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::crossterm::terminal::{disable_raw_mode, enable_raw_mode};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use ratatui::{Frame, Terminal};
use serde_json::Value;

use crate::tui::{render_error, sanitize_terminal_text};
use crate::tui_exec::{
    abort_active_child, cancel_running_child, run_with_mode, signal_active_child, StreamSignalMode,
    TuiExecRequest,
};
use crate::{query_data, Flags};

static TERMINATE_REQUESTED: AtomicI32 = AtomicI32::new(0);
static PANIC_ACTIVE: AtomicBool = AtomicBool::new(false);
static PANIC_RAW: AtomicBool = AtomicBool::new(false);
static PANIC_ALT: AtomicBool = AtomicBool::new(false);
static PANIC_MOUSE: AtomicBool = AtomicBool::new(false);
static PANIC_HOOK: Once = Once::new();
static ORIGINAL_TERMIOS: OnceLock<libc::termios> = OnceLock::new();
static SUSPEND_REQUESTED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static IS_UI_THREAD: Cell<bool> = const { Cell::new(false) };
}

static TERM_ENTER_ALT: &[u8] = b"\x1b[?1049h";
static TERM_LEAVE_ALT: &[u8] = b"\x1b[?1049l";
static TERM_HIDE_CURSOR: &[u8] = b"\x1b[?25l";
static TERM_SHOW_CURSOR: &[u8] = b"\x1b[?25h";
static MOUSE_ENABLE: &[u8] = b"\x1b[?1000h\x1b[?1002h\x1b[?1015h\x1b[?1006h";
static MOUSE_DISABLE: &[u8] = b"\x1b[?1006l\x1b[?1015l\x1b[?1002l\x1b[?1000l";
static MOUSE_FIRST_ENABLE: &[u8] = b"\x1b[?1000h";

pub(crate) fn color_enabled(flag_no_color: bool, no_color_val: Option<&OsStr>) -> bool {
    if flag_no_color {
        return false;
    }
    !matches!(no_color_val, Some(value) if !value.is_empty())
}

trait TerminalOps {
    fn enable_raw(&mut self) -> io::Result<()>;
    fn disable_raw(&mut self) -> io::Result<()>;
    fn enter_alt(&mut self) -> io::Result<()>;
    fn leave_alt(&mut self) -> io::Result<()>;
    fn hide_cursor(&mut self) -> io::Result<()>;
    fn show_cursor(&mut self) -> io::Result<()>;
    fn enable_mouse(&mut self) -> io::Result<()>;
    fn disable_mouse(&mut self) -> io::Result<()>;
    fn disarm_panic(&mut self) {}
}

struct RealOps;

fn write_stdout(bytes: &[u8]) -> io::Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(bytes)?;
    out.flush()
}

impl TerminalOps for RealOps {
    fn enable_raw(&mut self) -> io::Result<()> {
        let mut term: libc::termios = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(libc::STDIN_FILENO, &mut term) } == 0 {
            let _ = ORIGINAL_TERMIOS.set(term);
        }
        enable_raw_mode()?;
        PANIC_RAW.store(true, Ordering::SeqCst);
        PANIC_ACTIVE.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn disable_raw(&mut self) -> io::Result<()> {
        let result = disable_raw_mode();
        if let Some(term) = ORIGINAL_TERMIOS.get() {
            unsafe {
                libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, term);
            }
        }
        PANIC_RAW.store(false, Ordering::SeqCst);
        result
    }

    fn enter_alt(&mut self) -> io::Result<()> {
        write_stdout(TERM_ENTER_ALT)?;
        PANIC_ALT.store(true, Ordering::SeqCst);
        PANIC_ACTIVE.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn leave_alt(&mut self) -> io::Result<()> {
        let result = write_stdout(TERM_LEAVE_ALT);
        PANIC_ALT.store(false, Ordering::SeqCst);
        result
    }

    fn hide_cursor(&mut self) -> io::Result<()> {
        write_stdout(TERM_HIDE_CURSOR)?;
        PANIC_ACTIVE.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn show_cursor(&mut self) -> io::Result<()> {
        write_stdout(TERM_SHOW_CURSOR)
    }

    fn enable_mouse(&mut self) -> io::Result<()> {
        if cfg!(debug_assertions)
            && std::env::var("POLYORCH_TUI_TEST_MOUSE_FAIL")
                .ok()
                .as_deref()
                == Some("1")
        {
            write_stdout(MOUSE_FIRST_ENABLE)?;
            return Err(io::Error::other("simulated mouse capture failure"));
        }
        write_stdout(MOUSE_ENABLE)?;
        PANIC_MOUSE.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn disable_mouse(&mut self) -> io::Result<()> {
        let result = write_stdout(MOUSE_DISABLE);
        PANIC_MOUSE.store(false, Ordering::SeqCst);
        result
    }

    fn disarm_panic(&mut self) {
        PANIC_ACTIVE.store(false, Ordering::SeqCst);
        PANIC_RAW.store(false, Ordering::SeqCst);
        PANIC_ALT.store(false, Ordering::SeqCst);
        PANIC_MOUSE.store(false, Ordering::SeqCst);
    }
}

struct TerminalSession<O: TerminalOps = RealOps> {
    ops: O,
    raw: bool,
    alt: bool,
    cursor_hidden: bool,
    mouse: bool,
    mouse_failed: bool,
    restored: bool,
}

impl<O: TerminalOps> TerminalSession<O> {
    fn enter_with(ops: O, mouse_requested: bool) -> io::Result<Self> {
        let mut session = Self {
            ops,
            raw: false,
            alt: false,
            cursor_hidden: false,
            mouse: false,
            mouse_failed: false,
            restored: false,
        };
        if let Err(error) = session.ops.enable_raw() {
            session.restore();
            return Err(error);
        }
        session.raw = true;
        if let Err(error) = session.ops.enter_alt() {
            session.restore();
            return Err(error);
        }
        session.alt = true;
        if let Err(error) = session.ops.hide_cursor() {
            session.restore();
            return Err(error);
        }
        session.cursor_hidden = true;
        if mouse_requested {
            if session.ops.enable_mouse().is_ok() {
                session.mouse = true;
            } else {
                let _ = session.ops.disable_mouse();
                session.mouse_failed = true;
            }
        }
        Ok(session)
    }

    fn mouse_enabled(&self) -> bool {
        self.mouse
    }

    fn mouse_failed(&self) -> bool {
        self.mouse_failed
    }

    fn restore(&mut self) {
        if self.restored {
            return;
        }
        self.restored = true;
        if self.mouse {
            let _ = self.ops.disable_mouse();
            self.mouse = false;
        }
        if self.raw {
            let _ = self.ops.disable_raw();
            self.raw = false;
        }
        if self.cursor_hidden {
            let _ = self.ops.show_cursor();
            self.cursor_hidden = false;
        }
        if self.alt {
            let _ = self.ops.leave_alt();
            self.alt = false;
        }
        self.ops.disarm_panic();
    }
}

impl<O: TerminalOps> Drop for TerminalSession<O> {
    fn drop(&mut self) {
        self.restore();
    }
}

fn emergency_restore() {
    if !PANIC_ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    if PANIC_MOUSE.swap(false, Ordering::SeqCst) {
        unsafe {
            libc::write(
                libc::STDOUT_FILENO,
                MOUSE_DISABLE.as_ptr() as *const libc::c_void,
                MOUSE_DISABLE.len(),
            );
        }
    }
    let bytes: &[u8] = b"\x1b[?25h\x1b[?1049l";
    unsafe {
        libc::write(
            libc::STDOUT_FILENO,
            bytes.as_ptr() as *const libc::c_void,
            bytes.len(),
        );
    }
    if PANIC_RAW.swap(false, Ordering::SeqCst) {
        if let Some(term) = ORIGINAL_TERMIOS.get() {
            unsafe {
                libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, term);
            }
        }
    }
    PANIC_ALT.store(false, Ordering::SeqCst);
}

fn install_panic_hook() {
    PANIC_HOOK.call_once(|| {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if IS_UI_THREAD.with(Cell::get) {
                emergency_restore();
                previous(info);
            } else if !PANIC_ACTIVE.load(Ordering::SeqCst) {
                previous(info);
            }
        }));
    });
}

#[cfg(unix)]
extern "C" fn request_terminate(signal: i32) {
    TERMINATE_REQUESTED.store(signal, Ordering::SeqCst);
    let _ = crate::tui_exec::signal_active_child(signal);
}

#[cfg(unix)]
extern "C" fn request_suspend(_signal: i32) {
    SUSPEND_REQUESTED.store(true, Ordering::SeqCst);
}

#[cfg(unix)]
struct SignalGuard {
    old_int: libc::sigaction,
    old_term: libc::sigaction,
    old_hup: libc::sigaction,
    old_tstp: libc::sigaction,
    installed_int: bool,
    installed_term: bool,
    installed_hup: bool,
    installed_tstp: bool,
    restored: bool,
}

#[cfg(unix)]
impl SignalGuard {
    fn install() -> Self {
        TERMINATE_REQUESTED.store(0, Ordering::SeqCst);
        SUSPEND_REQUESTED.store(false, Ordering::SeqCst);
        let mut guard = Self {
            old_int: unsafe { std::mem::zeroed() },
            old_term: unsafe { std::mem::zeroed() },
            old_hup: unsafe { std::mem::zeroed() },
            old_tstp: unsafe { std::mem::zeroed() },
            installed_int: false,
            installed_term: false,
            installed_hup: false,
            installed_tstp: false,
            restored: false,
        };
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = request_terminate as *const () as usize;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            if libc::sigaction(libc::SIGINT, &action, &mut guard.old_int) == 0 {
                guard.installed_int = true;
            }
            if libc::sigaction(libc::SIGTERM, &action, &mut guard.old_term) == 0 {
                guard.installed_term = true;
            }
            if libc::sigaction(libc::SIGHUP, &action, &mut guard.old_hup) == 0 {
                guard.installed_hup = true;
            }
            let mut suspend_action: libc::sigaction = std::mem::zeroed();
            suspend_action.sa_sigaction = request_suspend as *const () as usize;
            suspend_action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut suspend_action.sa_mask);
            if libc::sigaction(libc::SIGTSTP, &suspend_action, &mut guard.old_tstp) == 0 {
                guard.installed_tstp = true;
            }
        }
        guard
    }

    fn restore(&mut self) {
        if self.restored {
            return;
        }
        self.restored = true;
        unsafe {
            if self.installed_int {
                libc::sigaction(libc::SIGINT, &self.old_int, std::ptr::null_mut());
            }
            if self.installed_term {
                libc::sigaction(libc::SIGTERM, &self.old_term, std::ptr::null_mut());
            }
            if self.installed_hup {
                libc::sigaction(libc::SIGHUP, &self.old_hup, std::ptr::null_mut());
            }
            if self.installed_tstp {
                libc::sigaction(libc::SIGTSTP, &self.old_tstp, std::ptr::null_mut());
            }
        }
    }
}

#[cfg(unix)]
impl Drop for SignalGuard {
    fn drop(&mut self) {
        self.restore();
    }
}

#[cfg(not(unix))]
struct SignalGuard;

#[cfg(not(unix))]
impl SignalGuard {
    fn install() -> Self {
        Self
    }
    fn restore(&mut self) {}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TargetState {
    Idle,
    Running,
    Ok,
    Failed,
}

#[derive(Clone, Debug)]
struct TargetInfo {
    id: String,
    selector: String,
    adapter: String,
    needs: Vec<String>,
    platforms: Vec<String>,
    platform_set: Option<String>,
    state: TargetState,
}

fn sanitize_or_dash(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        "-".to_string()
    } else {
        sanitize_terminal_text(trimmed)
    }
}

fn join_ids(ids: &[String]) -> String {
    if ids.is_empty() {
        "-".to_string()
    } else {
        ids.iter()
            .map(|id| sanitize_or_dash(id))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn string_list(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn detail_lines(target: &TargetInfo) -> Vec<String> {
    vec![
        format!("selector: {}", sanitize_or_dash(&target.selector)),
        format!("adapter: {}", sanitize_or_dash(&target.adapter)),
        format!("needs: {}", join_ids(&target.needs)),
        format!("platforms: {}", join_ids(&target.platforms)),
        format!(
            "platformSet: {}",
            target
                .platform_set
                .as_deref()
                .map(sanitize_or_dash)
                .unwrap_or_else(|| "-".to_string())
        ),
    ]
}

fn target_from_describe(
    selector: &str,
    described: Result<Value, PolyError>,
) -> (TargetInfo, Option<String>) {
    match described {
        Ok(data) => {
            let id = data
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_default();
            let info = TargetInfo {
                id,
                selector: data
                    .get("selector")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| selector.to_string()),
                adapter: data
                    .get("adapter")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_default(),
                needs: string_list(&data, "needs"),
                platforms: string_list(&data, "platforms"),
                platform_set: data
                    .get("platformSet")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                state: TargetState::Idle,
            };
            (info, None)
        }
        Err(error) => (
            TargetInfo {
                id: selector
                    .strip_prefix("target:")
                    .unwrap_or(selector)
                    .to_string(),
                selector: selector.to_string(),
                adapter: "?".to_string(),
                needs: Vec::new(),
                platforms: Vec::new(),
                platform_set: None,
                state: TargetState::Idle,
            },
            Some(render_error("describe", &error)),
        ),
    }
}

const MAX_LOG_LINES: usize = 5000;
const MAX_LOG_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Default)]
struct LogBuffer {
    lines: VecDeque<String>,
    bytes: usize,
}

impl LogBuffer {
    fn push(&mut self, line: String) {
        self.bytes = self.bytes.saturating_add(line.len());
        self.lines.push_back(line);
        while self.lines.len() > MAX_LOG_LINES || self.bytes > MAX_LOG_BYTES {
            let Some(removed) = self.lines.pop_front() else {
                break;
            };
            self.bytes = self.bytes.saturating_sub(removed.len());
        }
    }

    fn len(&self) -> usize {
        self.lines.len()
    }

    fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    fn visible(&self, scroll: usize, height: usize) -> Vec<String> {
        if self.lines.is_empty() || height == 0 {
            return Vec::new();
        }
        let len = self.lines.len();
        let max_scroll = len.saturating_sub(height);
        let scroll = scroll.min(max_scroll);
        let end = len - scroll;
        let start = end.saturating_sub(height);
        self.lines
            .iter()
            .skip(start)
            .take(end - start)
            .cloned()
            .collect()
    }
}

const UI_CHANNEL_BOUND: usize = 256;
const MAX_DRAIN_PER_TICK: usize = 256;

enum UiEvent {
    Line(String),
    Done {
        verb: &'static str,
        selector: String,
        code: i32,
    },
}

struct EventWriter {
    tx: SyncSender<UiEvent>,
    buf: Vec<u8>,
}

impl EventWriter {
    fn new(tx: SyncSender<UiEvent>) -> Self {
        Self {
            tx,
            buf: Vec::new(),
        }
    }

    fn send_line(&mut self, line: String) -> io::Result<()> {
        self.tx
            .send(UiEvent::Line(line))
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "UI receiver closed"))
    }
}

impl Write for EventWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(data);
        while let Some(position) = self.buf.iter().position(|byte| *byte == b'\n') {
            let mut line: Vec<u8> = self.buf.drain(..=position).collect();
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            let line = String::from_utf8_lossy(&line).into_owned();
            self.send_line(line)?;
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for EventWriter {
    fn drop(&mut self) {
        if !self.buf.is_empty() {
            let line = String::from_utf8_lossy(&self.buf).into_owned();
            let _ = self.tx.send(UiEvent::Line(line));
            self.buf.clear();
        }
    }
}

#[cfg(unix)]
const SIG_INT: i32 = libc::SIGINT;
#[cfg(unix)]
const SIG_TERM: i32 = libc::SIGTERM;
#[cfg(unix)]
const SIG_KILL: i32 = libc::SIGKILL;
#[cfg(not(unix))]
const SIG_INT: i32 = 2;
#[cfg(not(unix))]
const SIG_TERM: i32 = 15;
#[cfg(not(unix))]
const SIG_KILL: i32 = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CancelAction {
    None,
    Signal(i32),
    Force,
}

#[derive(Debug, Default)]
struct CancelState {
    pending: bool,
    quit_after_done: bool,
    start_ms: Option<u64>,
    stage: u8,
}

impl CancelState {
    fn request(&mut self, now_ms: u64, quit_after_done: bool) {
        if !self.pending {
            self.start_ms = Some(now_ms);
            self.stage = 0;
        }
        self.pending = true;
        self.quit_after_done |= quit_after_done;
    }

    fn poll(&mut self, now_ms: u64) -> CancelAction {
        if !self.pending {
            return CancelAction::None;
        }
        let started = self.start_ms.unwrap_or(now_ms);
        let elapsed = now_ms.saturating_sub(started);
        if elapsed >= 5000 {
            return CancelAction::Force;
        }
        if elapsed >= 2000 {
            if self.stage < 2 {
                self.stage = 2;
                return CancelAction::Signal(SIG_KILL);
            }
            return CancelAction::None;
        }
        if elapsed >= 1000 {
            if self.stage < 1 {
                self.stage = 1;
                return CancelAction::Signal(SIG_TERM);
            }
            return CancelAction::None;
        }
        if self.stage == 0 {
            return CancelAction::Signal(SIG_INT);
        }
        CancelAction::None
    }

    fn pending(&self) -> bool {
        self.pending
    }

    fn wants_quit(&self) -> bool {
        self.quit_after_done
    }
}

struct RunningJob {
    verb: &'static str,
    selector: String,
    target_index: Option<usize>,
    rx: Receiver<UiEvent>,
    cancel: CancelState,
    retry_signal: Option<i32>,
    handle: Option<JoinHandle<()>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Targets,
    Logs,
}

struct App {
    target_count: usize,
    task_count: usize,
    env_count: usize,
    disabled: Option<&'static str>,
    targets: Vec<TargetInfo>,
    selected: usize,
    focus: Focus,
    logs: LogBuffer,
    log_scroll: usize,
    help_open: bool,
    status: String,
    running: Option<RunningJob>,
    external_exit: bool,
    mouse_requested: bool,
    mouse_failed: bool,
    color: bool,
}

impl App {
    fn load(flags: &Flags, list: &Value) -> Self {
        let target_ids: Vec<String> = list
            .get("targets")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let task_count = list
            .get("tasks")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        let env_count = list
            .get("envs")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        let mut targets = Vec::new();
        let mut logs = LogBuffer::default();
        for id in &target_ids {
            let selector = format!("target:{id}");
            let described = query_data("describe", Some(&selector), flags);
            let (info, error) = target_from_describe(&selector, described);
            targets.push(info);
            if let Some(line) = error {
                logs.push(sanitize_terminal_text(&line));
            }
        }
        Self {
            target_count: target_ids.len(),
            task_count,
            env_count,
            disabled: crate::tui_exec::disabled_reason(flags),
            targets,
            selected: 0,
            focus: Focus::Targets,
            logs,
            log_scroll: 0,
            help_open: false,
            status: String::new(),
            running: None,
            external_exit: false,
            mouse_requested: !flags.no_mouse,
            mouse_failed: false,
            color: color_enabled(flags.no_color, std::env::var_os("NO_COLOR").as_deref()),
        }
    }

    fn mouse_label(&self) -> &'static str {
        if !self.mouse_requested {
            "mouse:off (--no-mouse)"
        } else if self.mouse_failed {
            "mouse:unavailable (keys)"
        } else {
            "mouse:on"
        }
    }

    fn current_target(&self) -> Option<&TargetInfo> {
        self.targets.get(self.selected)
    }

    fn execution_status(&self) -> String {
        match self.disabled {
            Some(reason) => format!("execution: disabled ({})", sanitize_terminal_text(reason)),
            None => "execution: enabled".to_string(),
        }
    }

    fn select_next(&mut self) {
        if self.targets.is_empty() {
            return;
        }
        if self.selected + 1 < self.targets.len() {
            self.selected += 1;
        }
        self.log_scroll = 0;
    }

    fn select_previous(&mut self) {
        if self.targets.is_empty() {
            return;
        }
        self.selected = self.selected.saturating_sub(1);
        self.log_scroll = 0;
    }

    fn target_state_label(state: TargetState) -> &'static str {
        match state {
            TargetState::Idle => "",
            TargetState::Running => " [running]",
            TargetState::Ok => " [ok]",
            TargetState::Failed => " [failed]",
        }
    }

    fn start_execution(&mut self, verb: &'static str, flags: &Flags) {
        if self.running.is_some() {
            self.status = "execution already running".to_string();
            return;
        }
        let Some(index) = self.targets.get(self.selected).map(|_| self.selected) else {
            self.status = "no target selected".to_string();
            return;
        };
        let target_id = self.targets[index].id.clone();
        let selector = format!("target:{target_id}");
        let flags_clone = flags.clone();
        let worker_selector = selector.clone();
        let (tx, rx) = mpsc::sync_channel::<UiEvent>(UI_CHANNEL_BOUND);
        let handle = std::thread::spawn(move || {
            let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
                let request = TuiExecRequest {
                    verb,
                    selector: worker_selector.clone(),
                };
                let mut writer = EventWriter::new(tx.clone());
                let code = run_with_mode(
                    &flags_clone,
                    &request,
                    &mut writer,
                    StreamSignalMode::External,
                );
                drop(writer);
                code
            }));
            let code = match outcome {
                Ok(code) => code,
                Err(_) => {
                    let line = format!(
                        "error {}: worker panic; child group aborted",
                        sanitize_terminal_text(verb)
                    );
                    let _ = tx.send(UiEvent::Line(line));
                    1
                }
            };
            let _ = tx.send(UiEvent::Done {
                verb,
                selector: worker_selector,
                code,
            });
        });
        self.targets[index].state = TargetState::Running;
        self.status = format!("running {verb} {selector}");
        self.running = Some(RunningJob {
            verb,
            selector,
            target_index: Some(index),
            rx,
            cancel: CancelState::default(),
            retry_signal: None,
            handle: Some(handle),
        });
    }

    fn request_cancel(&mut self, now_ms: u64, quit_after_done: bool) {
        if let Some(job) = self.running.as_mut() {
            job.cancel.request(now_ms, quit_after_done);
        }
    }
}

fn draw_help(frame: &mut Frame, area: Rect) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let width = area.width.saturating_sub(4).clamp(1, 78).min(area.width);
    let height = area.height.saturating_sub(2).clamp(1, 20).min(area.height);
    let x = area.x + (area.width - width) / 2;
    let y = area.y + (area.height - height) / 2;
    let popup = Rect::new(x, y, width, height);
    let lines = vec![
        Line::from("Keybindings"),
        Line::from("↑↓/j k     select target / scroll logs"),
        Line::from("Tab        toggle Targets/Logs focus"),
        Line::from("PgUp/PgDn  Home/End scroll logs"),
        Line::from("b/t/p/r/c  build/test/pack/run/clean selected target"),
        Line::from("x/Ctrl-C   cancel running execution"),
        Line::from("?/Esc      toggle/close help or clear status"),
        Line::from("q          quit (cancels and reaps a running child)"),
        Line::from(""),
        Line::from("Thin frontend: existing engine/NDJSON, child redaction/cleanup."),
        Line::from("Line mode: --plain or non-TTY/CI/TERM/dry-run."),
    ];
    let help = Paragraph::new(lines)
        .wrap(Wrap { trim: true })
        .block(Block::default().borders(Borders::ALL).title("Help"));
    frame.render_widget(ratatui::widgets::Clear, popup);
    frame.render_widget(help, popup);
}

fn draw_layout(area: Rect) -> Option<(Rect, Rect, Rect, [Rect; 3])> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .split(area);
    if chunks.len() < 3 {
        return None;
    }
    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(22),
            Constraint::Percentage(34),
            Constraint::Percentage(44),
        ])
        .split(chunks[1]);
    if body.len() < 3 {
        return None;
    }
    Some((chunks[0], chunks[1], chunks[2], [body[0], body[1], body[2]]))
}

fn draw(frame: &mut Frame, app: &App) {
    let _color_enabled = app.color;
    let area = frame.area();
    let Some((header_area, _body_area, footer_area, body)) = draw_layout(area) else {
        return;
    };
    let header = Paragraph::new(vec![
        Line::from("PolyOrch TUI"),
        Line::from(format!(
            "targets: {}  tasks: {}  envs: {}",
            app.target_count, app.task_count, app.env_count
        )),
        Line::from(app.execution_status()),
    ]);
    frame.render_widget(header, header_area);

    let mut target_lines: Vec<Line> = Vec::new();
    if app.targets.is_empty() {
        target_lines.push(Line::from("no targets"));
    } else {
        for (index, target) in app.targets.iter().enumerate() {
            let marker = if index == app.selected { "▸ " } else { "  " };
            target_lines.push(Line::from(format!(
                "{}{}{}",
                marker,
                sanitize_or_dash(&target.id),
                App::target_state_label(target.state)
            )));
        }
    }
    let targets_pane = Paragraph::new(target_lines).block(
        Block::default()
            .borders(Borders::ALL)
            .title(format!("Targets ({})", app.targets.len())),
    );
    frame.render_widget(targets_pane, body[0]);

    let detail = match app.current_target() {
        Some(target) => detail_lines(target)
            .into_iter()
            .map(Line::from)
            .collect::<Vec<_>>(),
        None => vec![Line::from("no target selected")],
    };
    let details_pane = Paragraph::new(detail)
        .wrap(Wrap { trim: true })
        .block(Block::default().borders(Borders::ALL).title("Details"));
    frame.render_widget(details_pane, body[1]);

    let events_height = body[2].height.saturating_sub(2) as usize;
    let event_lines: Vec<Line> = if app.logs.is_empty() {
        vec![Line::from("no events yet")]
    } else {
        app.logs
            .visible(app.log_scroll, events_height.max(1))
            .into_iter()
            .map(Line::from)
            .collect()
    };
    let events_pane = Paragraph::new(event_lines).block(
        Block::default()
            .borders(Borders::ALL)
            .title(format!("Events ({} lines)", app.logs.len())),
    );
    frame.render_widget(events_pane, body[2]);

    let footer_base = if app.status.is_empty() {
        "q quit  ? help  Tab focus  b/t/p/r/c execute  x cancel".to_string()
    } else {
        sanitize_terminal_text(&app.status)
    };
    let footer_text = format!("{footer_base}  {}", app.mouse_label());
    let footer = Paragraph::new(Line::from(footer_text));
    frame.render_widget(footer, footer_area);

    if app.help_open {
        draw_help(frame, area);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyOutcome {
    Continue,
    Quit,
    Suspend,
}

fn handle_key(app: &mut App, key: KeyEvent, flags: &Flags, now_ms: u64) -> KeyOutcome {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    if ctrl && matches!(key.code, KeyCode::Char('z') | KeyCode::Char('Z')) {
        return KeyOutcome::Suspend;
    }
    if ctrl && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C')) {
        if app.running.is_some() {
            app.request_cancel(now_ms, false);
            return KeyOutcome::Continue;
        }
        return KeyOutcome::Quit;
    }
    if key.code == KeyCode::Char('q') {
        if app.running.is_some() {
            app.request_cancel(now_ms, true);
            return KeyOutcome::Continue;
        }
        return KeyOutcome::Quit;
    }
    if key.code == KeyCode::Char('?') {
        app.help_open = !app.help_open;
        return KeyOutcome::Continue;
    }
    if key.code == KeyCode::Esc {
        if app.help_open {
            app.help_open = false;
        } else {
            app.status.clear();
        }
        return KeyOutcome::Continue;
    }
    if app.help_open {
        return KeyOutcome::Continue;
    }
    match key.code {
        KeyCode::Tab | KeyCode::BackTab => {
            app.focus = match app.focus {
                Focus::Targets => Focus::Logs,
                Focus::Logs => Focus::Targets,
            };
        }
        KeyCode::Up | KeyCode::Char('k') => match app.focus {
            Focus::Targets => app.select_previous(),
            Focus::Logs => {
                app.log_scroll = (app.log_scroll + 1).min(app.logs.len());
            }
        },
        KeyCode::Down | KeyCode::Char('j') => match app.focus {
            Focus::Targets => app.select_next(),
            Focus::Logs => {
                app.log_scroll = app.log_scroll.saturating_sub(1);
            }
        },
        KeyCode::PageUp => {
            app.log_scroll = (app.log_scroll + 10).min(app.logs.len());
        }
        KeyCode::PageDown => {
            app.log_scroll = app.log_scroll.saturating_sub(10);
        }
        KeyCode::Home => app.log_scroll = app.logs.len(),
        KeyCode::End => app.log_scroll = 0,
        KeyCode::Char('x') => {
            if app.running.is_some() {
                app.request_cancel(now_ms, false);
            } else {
                app.status = "no running execution".to_string();
            }
        }
        KeyCode::Char('b') => {
            if app.current_target().is_some() {
                app.start_execution("build", flags);
            } else {
                app.status = "no target selected".to_string();
            }
        }
        KeyCode::Char('t') => {
            if app.current_target().is_some() {
                app.start_execution("test", flags);
            } else {
                app.status = "no target selected".to_string();
            }
        }
        KeyCode::Char('p') => {
            if app.current_target().is_some() {
                app.start_execution("pack", flags);
            } else {
                app.status = "no target selected".to_string();
            }
        }
        KeyCode::Char('r') => {
            if app.current_target().is_some() {
                app.start_execution("run", flags);
            } else {
                app.status = "no target selected".to_string();
            }
        }
        KeyCode::Char('c') => {
            if app.current_target().is_some() {
                app.start_execution("clean", flags);
            } else {
                app.status = "no target selected".to_string();
            }
        }
        _ => {}
    }
    KeyOutcome::Continue
}

fn service_running(app: &mut App, now_ms: u64) -> Option<i32> {
    let mut job = app.running.take()?;
    let mut done: Option<(&'static str, String, i32)> = None;
    for _ in 0..MAX_DRAIN_PER_TICK {
        match job.rx.try_recv() {
            Ok(UiEvent::Line(line)) => {
                let panic_line = line.starts_with("task ") && line.contains(" start ");
                app.logs.push(line);
                if cfg!(debug_assertions)
                    && panic_line
                    && std::env::var("POLYORCH_TUI_TEST_PANIC").ok().as_deref()
                        == Some("after-child-start")
                {
                    std::thread::sleep(Duration::from_millis(300));
                    panic!("POLYORCH_TUI_TEST_PANIC after-child-start");
                }
            }
            Ok(UiEvent::Done {
                verb,
                selector,
                code,
            }) => {
                done = Some((verb, selector, code));
                break;
            }
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => {
                app.logs.push(format!(
                    "error {}: execution channel disconnected",
                    job.verb
                ));
                done = Some((job.verb, job.selector.clone(), 1));
                break;
            }
        }
    }
    match job.cancel.poll(now_ms) {
        CancelAction::Signal(signal) => {
            let delivered = if signal == SIG_INT {
                cancel_running_child()
            } else {
                signal_active_child(signal)
            };
            job.retry_signal = if delivered { None } else { Some(signal) };
        }
        CancelAction::Force => {
            let _ = abort_active_child();
            if let Some(handle) = job.handle.take() {
                let _ = handle.join();
            }
            app.status = format!("{} {} aborted after force deadline", job.verb, job.selector);
            return Some(1);
        }
        CancelAction::None => {}
    }
    if let Some(signal) = job.retry_signal {
        let delivered = if signal == SIG_INT {
            cancel_running_child()
        } else {
            signal_active_child(signal)
        };
        if delivered {
            job.retry_signal = None;
        }
    }
    if let Some((verb, selector, code)) = done {
        if let Some(handle) = job.handle.take() {
            let _ = handle.join();
        }
        if let Some(index) = job.target_index {
            if let Some(target) = app.targets.get_mut(index) {
                target.state = if code == 0 {
                    TargetState::Ok
                } else {
                    TargetState::Failed
                };
            }
        }
        let status = format!("{verb} {selector} exited {code}");
        app.logs.push(status.clone());
        app.status = status;
        if job.cancel.pending() && job.cancel.wants_quit() {
            return Some(if app.external_exit { 1 } else { 0 });
        }
        if job.cancel.pending() {
            app.status = format!("{verb} {selector} cancelled");
        }
        if app.external_exit {
            return Some(1);
        }
        return None;
    }
    app.running = Some(job);
    None
}

fn poll_event(timeout: Duration) -> io::Result<Option<Event>> {
    loop {
        match event::poll(timeout) {
            Ok(true) => match event::read() {
                Ok(ev) => return Ok(Some(ev)),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            },
            Ok(false) => return Ok(None),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SuspendOutcome {
    Reentered,
    Terminate,
}

fn perform_suspend<O: TerminalOps>(
    session: &mut TerminalSession<O>,
    mouse_requested: bool,
    new_ops: impl FnOnce() -> io::Result<O>,
    raise_stop: impl FnOnce(),
) -> Result<SuspendOutcome, String> {
    session.restore();
    raise_stop();
    if TERMINATE_REQUESTED.load(Ordering::SeqCst) != 0 {
        return Ok(SuspendOutcome::Terminate);
    }
    let ops = new_ops()
        .map_err(|error| format!("error tui: {}", sanitize_terminal_text(&error.to_string())))?;
    let fresh = TerminalSession::enter_with(ops, mouse_requested)
        .map_err(|error| format!("error tui: {}", sanitize_terminal_text(&error.to_string())))?;
    *session = fresh;
    Ok(SuspendOutcome::Reentered)
}

fn report_suspend_error(error: &str) -> i32 {
    eprintln!("{error}");
    1
}

fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    flags: &Flags,
    session: &mut TerminalSession<RealOps>,
    mouse_requested: bool,
) -> io::Result<i32> {
    let clock_start = Instant::now();
    let mut first_draw = true;
    loop {
        let now_ms = clock_start.elapsed().as_millis() as u64;
        let external = TERMINATE_REQUESTED.swap(0, Ordering::SeqCst);
        if external != 0 {
            if app.running.is_some() {
                app.external_exit = true;
                app.request_cancel(now_ms, true);
            } else {
                return Ok(1);
            }
        }
        let mut suspend = SUSPEND_REQUESTED.swap(false, Ordering::SeqCst);
        let timeout = if app.running.is_some() {
            Duration::from_millis(20)
        } else {
            Duration::from_millis(50)
        };
        if let Some(ev) = poll_event(timeout)? {
            match ev {
                Event::Key(key)
                    if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) =>
                {
                    match handle_key(app, key, flags, now_ms) {
                        KeyOutcome::Quit => return Ok(0),
                        KeyOutcome::Suspend => suspend = true,
                        KeyOutcome::Continue => {}
                    }
                }
                Event::Resize(_, _) => {}
                _ => {}
            }
        }
        if suspend {
            if app.running.is_some() {
                app.status = "cannot suspend while execution is running; cancel first".to_string();
            } else {
                let outcome = perform_suspend(
                    session,
                    mouse_requested,
                    || Ok(RealOps),
                    || {
                        #[cfg(unix)]
                        unsafe {
                            libc::raise(libc::SIGSTOP);
                        }
                    },
                );
                match outcome {
                    Ok(SuspendOutcome::Terminate) => return Ok(1),
                    Ok(SuspendOutcome::Reentered) => {
                        app.mouse_failed =
                            session.mouse_failed() || (mouse_requested && !session.mouse_enabled());
                        if app.mouse_failed {
                            app.status = "mouse unavailable; keyboard only".to_string();
                        }
                        let _ = terminal.clear();
                    }
                    Err(error) => return Ok(report_suspend_error(&error)),
                }
            }
        }
        if let Some(code) = service_running(app, now_ms) {
            return Ok(code);
        }
        terminal.draw(|frame| draw(frame, app))?;
        if first_draw {
            first_draw = false;
            if cfg!(debug_assertions) {
                if let Some("1") = std::env::var("POLYORCH_TUI_TEST_PANIC").ok().as_deref() {
                    panic!("POLYORCH_TUI_TEST_PANIC");
                }
                if std::env::var("POLYORCH_TUI_TEST_DRAW_ERROR")
                    .ok()
                    .as_deref()
                    == Some("1")
                {
                    return Err(io::Error::other("POLYORCH_TUI_TEST_DRAW_ERROR"));
                }
            }
        }
    }
}

pub(crate) fn run(flags: &Flags) -> i32 {
    let list = match query_data("list", None, flags) {
        Ok(data) => data,
        Err(error) => {
            eprintln!("{}", render_error("list", &error));
            return 1;
        }
    };
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return 1;
    }
    let mouse_requested = !flags.no_mouse;
    let mut app = App::load(flags, &list);
    install_panic_hook();
    let mut signal_guard = SignalGuard::install();
    let mut session = match TerminalSession::enter_with(RealOps, mouse_requested) {
        Ok(session) => session,
        Err(error) => {
            signal_guard.restore();
            eprintln!("error tui: {}", sanitize_terminal_text(&error.to_string()));
            return 1;
        }
    };
    app.mouse_failed = session.mouse_failed() || (mouse_requested && !session.mouse_enabled());
    if app.mouse_failed {
        app.status = "mouse unavailable; keyboard only".to_string();
    }
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = match Terminal::new(backend) {
        Ok(terminal) => terminal,
        Err(error) => {
            session.restore();
            signal_guard.restore();
            eprintln!("error tui: {}", sanitize_terminal_text(&error.to_string()));
            return 1;
        }
    };
    IS_UI_THREAD.with(|flag| flag.set(true));
    let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
        event_loop(
            &mut terminal,
            &mut app,
            flags,
            &mut session,
            mouse_requested,
        )
    }));
    IS_UI_THREAD.with(|flag| flag.set(false));
    drop(terminal);
    session.restore();
    signal_guard.restore();
    match outcome {
        Ok(Ok(code)) => code,
        Ok(Err(error)) => {
            eprintln!("error tui: {}", sanitize_terminal_text(&error.to_string()));
            1
        }
        Err(_) => {
            let _ = abort_active_child();
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use polyorch_core::diag::Diagnostic;
    use std::cell::RefCell;
    use std::rc::Rc;

    struct FakeOps {
        calls: Rc<RefCell<Vec<&'static str>>>,
        fail_at: Option<&'static str>,
    }

    impl FakeOps {
        fn new(fail_at: Option<&'static str>) -> (Self, Rc<RefCell<Vec<&'static str>>>) {
            let calls = Rc::new(RefCell::new(Vec::new()));
            (
                Self {
                    calls: Rc::clone(&calls),
                    fail_at,
                },
                calls,
            )
        }

        fn record(&mut self, name: &'static str) -> io::Result<()> {
            self.calls.borrow_mut().push(name);
            if self.fail_at == Some(name) {
                Err(io::Error::other(name))
            } else {
                Ok(())
            }
        }
    }

    impl TerminalOps for FakeOps {
        fn enable_raw(&mut self) -> io::Result<()> {
            self.record("raw_on")
        }
        fn disable_raw(&mut self) -> io::Result<()> {
            self.record("raw_off")
        }
        fn enter_alt(&mut self) -> io::Result<()> {
            self.record("alt_on")
        }
        fn leave_alt(&mut self) -> io::Result<()> {
            self.record("alt_off")
        }
        fn hide_cursor(&mut self) -> io::Result<()> {
            self.record("cursor_on")
        }
        fn show_cursor(&mut self) -> io::Result<()> {
            self.record("cursor_off")
        }
        fn enable_mouse(&mut self) -> io::Result<()> {
            self.record("mouse_on")
        }
        fn disable_mouse(&mut self) -> io::Result<()> {
            self.record("mouse_off")
        }
        fn disarm_panic(&mut self) {
            self.calls.borrow_mut().push("disarm");
        }
    }

    #[test]
    fn terminal_session_restore_is_idempotent() {
        let (ops, calls) = FakeOps::new(None);
        let mut session = TerminalSession::enter_with(ops, true).unwrap();
        assert_eq!(
            *calls.borrow(),
            vec!["raw_on", "alt_on", "cursor_on", "mouse_on"]
        );
        assert!(session.mouse_enabled());
        assert!(!session.mouse_failed());
        session.restore();
        assert_eq!(
            *calls.borrow(),
            vec![
                "raw_on",
                "alt_on",
                "cursor_on",
                "mouse_on",
                "mouse_off",
                "raw_off",
                "cursor_off",
                "alt_off",
                "disarm"
            ]
        );
        session.restore();
        drop(session);
        assert_eq!(calls.borrow().len(), 9);
    }

    #[test]
    fn terminal_session_partial_init_rolls_back() {
        for (fail_at, expected) in [
            ("alt_on", vec!["raw_on", "alt_on", "raw_off", "disarm"]),
            (
                "cursor_on",
                vec![
                    "raw_on",
                    "alt_on",
                    "cursor_on",
                    "raw_off",
                    "alt_off",
                    "disarm",
                ],
            ),
            ("raw_on", vec!["raw_on", "disarm"]),
        ] {
            let (ops, calls) = FakeOps::new(Some(fail_at));
            assert!(TerminalSession::enter_with(ops, true).is_err());
            assert_eq!(*calls.borrow(), expected, "fail_at={fail_at}");
        }
    }

    #[test]
    fn terminal_session_mouse_failure_degrades_and_cleans_up() {
        let (ops, calls) = FakeOps::new(Some("mouse_on"));
        let session = TerminalSession::enter_with(ops, true).unwrap();
        assert!(!session.mouse_enabled());
        assert!(session.mouse_failed());
        assert_eq!(
            *calls.borrow(),
            vec!["raw_on", "alt_on", "cursor_on", "mouse_on", "mouse_off"]
        );
        drop(session);
        assert_eq!(
            *calls.borrow(),
            vec![
                "raw_on",
                "alt_on",
                "cursor_on",
                "mouse_on",
                "mouse_off",
                "raw_off",
                "cursor_off",
                "alt_off",
                "disarm"
            ]
        );
    }

    #[test]
    fn terminal_session_no_mouse_never_enables_capture() {
        let (ops, calls) = FakeOps::new(None);
        let mut session = TerminalSession::enter_with(ops, false).unwrap();
        assert!(!session.mouse_enabled());
        assert!(!session.mouse_failed());
        session.restore();
        assert_eq!(
            *calls.borrow(),
            vec![
                "raw_on",
                "alt_on",
                "cursor_on",
                "raw_off",
                "cursor_off",
                "alt_off",
                "disarm"
            ]
        );
        assert!(calls
            .borrow()
            .iter()
            .all(|call| !call.starts_with("mouse_")));
    }

    #[test]
    fn terminal_session_restore_failure_continues_cleanup() {
        for fail_at in ["mouse_off", "raw_off", "cursor_off", "alt_off"] {
            let (ops, calls) = FakeOps::new(Some(fail_at));
            let mut session = TerminalSession::enter_with(ops, true).unwrap();
            session.restore();
            let recorded = calls.borrow();
            assert_eq!(
                recorded.last().copied(),
                Some("disarm"),
                "fail_at={fail_at} calls={recorded:?}"
            );
            for expected in ["mouse_off", "raw_off", "cursor_off", "alt_off", "disarm"] {
                assert!(
                    recorded.contains(&expected),
                    "fail_at={fail_at} missing {expected}: {recorded:?}"
                );
            }
            let positions: Vec<usize> = ["mouse_off", "raw_off", "cursor_off", "alt_off", "disarm"]
                .iter()
                .map(|name| recorded.iter().position(|call| call == name).unwrap())
                .collect();
            assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
        }
    }

    #[test]
    fn color_enabled_precedence() {
        use std::ffi::OsString;
        assert!(color_enabled(false, None));
        assert!(color_enabled(false, Some(OsStr::new(""))));
        assert!(!color_enabled(false, Some(OsStr::new("1"))));
        assert!(!color_enabled(true, None));
        assert!(!color_enabled(true, Some(OsStr::new(""))));
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let non_utf8 = OsString::from_vec(vec![0xff, 0xfe]);
            assert!(!color_enabled(false, Some(non_utf8.as_os_str())));
        }
    }

    #[test]
    fn suspend_reenter_failure_reports_error_and_exits_one() {
        TERMINATE_REQUESTED.store(0, Ordering::SeqCst);
        let (ops, calls) = FakeOps::new(None);
        let mut session = TerminalSession::enter_with(ops, true).unwrap();
        let result = perform_suspend(
            &mut session,
            true,
            || Err(io::Error::other("reenter boom \x1b[31m")),
            || {},
        );
        let error = result.expect_err("reenter failure must error");
        assert!(error.starts_with("error tui:"), "{error}");
        assert!(!error.contains('\x1b'), "raw escape leaked: {error:?}");
        assert!(error.contains("\\x1b[31m"), "{error}");
        assert_eq!(report_suspend_error(&error), 1);
        let recorded = calls.borrow();
        let positions: Vec<usize> = ["mouse_off", "raw_off", "cursor_off", "alt_off", "disarm"]
            .iter()
            .map(|name| recorded.iter().position(|call| call == name).unwrap())
            .collect();
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn describe_error_marks_unknown_adapter_and_sanitizes_event() {
        let error = PolyError::validation(Diagnostic::error(
            "POLYORCH_TEST_DESCRIBE",
            "bad \x1b[31m adapter",
        ));
        let (target, event) = target_from_describe("target:demo", Err(error));
        assert_eq!(target.adapter, "?");
        assert_eq!(target.selector, "target:demo");
        let event = event.expect("event line");
        assert!(!event.contains('\x1b'), "{event:?}");
        assert!(event.contains("\\x1b"), "{event:?}");
        let details = detail_lines(&target);
        assert!(details.contains(&"adapter: ?".to_string()));
        assert!(details.contains(&"needs: -".to_string()));
        assert!(details.contains(&"platforms: -".to_string()));
        assert!(details.contains(&"platformSet: -".to_string()));
    }

    #[test]
    fn detail_lines_render_all_fields_with_dashes_for_absent() {
        let target = TargetInfo {
            id: "demo".into(),
            selector: "target:demo".into(),
            adapter: "process".into(),
            needs: vec!["task:secret".into(), "target:alpha".into()],
            platforms: Vec::new(),
            platform_set: None,
            state: TargetState::Idle,
        };
        let lines = detail_lines(&target);
        assert_eq!(lines[0], "selector: target:demo");
        assert_eq!(lines[1], "adapter: process");
        assert_eq!(lines[2], "needs: task:secret, target:alpha");
        assert_eq!(lines[3], "platforms: -");
        assert_eq!(lines[4], "platformSet: -");
    }

    fn test_app(targets: Vec<TargetInfo>, logs: &[&str]) -> App {
        let mut buffer = LogBuffer::default();
        for line in logs {
            buffer.push((*line).to_string());
        }
        App {
            target_count: targets.len(),
            task_count: 0,
            env_count: 1,
            disabled: None,
            targets,
            selected: 0,
            focus: Focus::Targets,
            logs: buffer,
            log_scroll: 0,
            help_open: false,
            status: String::new(),
            running: None,
            external_exit: false,
            mouse_requested: true,
            mouse_failed: false,
            color: true,
        }
    }

    fn app_with_targets() -> App {
        test_app(
            vec![
                TargetInfo {
                    id: "alpha".into(),
                    selector: "target:alpha".into(),
                    adapter: "process".into(),
                    needs: Vec::new(),
                    platforms: Vec::new(),
                    platform_set: None,
                    state: TargetState::Idle,
                },
                TargetInfo {
                    id: "beta".into(),
                    selector: "target:beta".into(),
                    adapter: "process".into(),
                    needs: vec!["target:alpha".into()],
                    platforms: vec!["linux-x64".into()],
                    platform_set: Some("linux".into()),
                    state: TargetState::Idle,
                },
            ],
            &[],
        )
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn press(app: &mut App, code: KeyCode) -> KeyOutcome {
        handle_key(app, key(code), &Flags::default(), 0)
    }

    fn buffer_text(terminal: &Terminal<ratatui::backend::TestBackend>) -> String {
        let buffer = terminal.backend().buffer();
        let area = buffer.area;
        let mut out = String::new();
        for y in 0..area.height {
            for x in 0..area.width {
                if let Some(cell) = buffer.cell((x, y)) {
                    out.push_str(cell.symbol());
                }
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn log_buffer_visible_clamps_for_empty_short_and_long_logs() {
        let empty = LogBuffer::default();
        assert!(empty.visible(0, 5).is_empty());
        assert!(empty.visible(99, 5).is_empty());

        let mut buffer = LogBuffer::default();
        for line in ["one", "two", "three"] {
            buffer.push(line.to_string());
        }
        assert_eq!(buffer.visible(0, 5), vec!["one", "two", "three"]);
        assert_eq!(buffer.visible(0, 2), vec!["two", "three"]);
        assert_eq!(buffer.visible(1, 2), vec!["one", "two"]);
        assert_eq!(buffer.visible(99, 2), vec!["one", "two"]);
        assert!(buffer.visible(0, 0).is_empty());

        let mut long = LogBuffer::default();
        for i in 0..20 {
            long.push(format!("line-{i}"));
        }
        assert_eq!(long.visible(0, 3), vec!["line-17", "line-18", "line-19"]);
        assert_eq!(long.visible(19, 3), vec!["line-0", "line-1", "line-2"]);
    }

    #[test]
    fn log_buffer_retains_bounded_lines_and_bytes() {
        let mut buffer = LogBuffer::default();
        for i in 0..(MAX_LOG_LINES + 10) {
            buffer.push(format!("line-{i}"));
        }
        assert_eq!(buffer.len(), MAX_LOG_LINES);
        assert!(buffer.lines.iter().next().unwrap().starts_with("line-10"));

        let mut bytes = LogBuffer::default();
        let big = "x".repeat(1024 * 1024);
        for _ in 0..10 {
            bytes.push(big.clone());
        }
        assert!(bytes.len() <= MAX_LOG_BYTES / big.len());
        assert_eq!(bytes.len(), 8);
    }

    #[test]
    fn layout_helpers_are_safe_for_tiny_and_zero_areas() {
        assert!(draw_layout(Rect::new(0, 0, 0, 0)).is_none());
        assert!(draw_layout(Rect::new(0, 0, 1, 1)).is_some());
        let (header, body, footer, panes) = draw_layout(Rect::new(0, 0, 40, 10)).unwrap();
        assert_eq!(header.height, 3);
        assert_eq!(footer.height, 1);
        assert_eq!(body.height, 6);
        assert!(panes.iter().all(|pane| pane.height == 6));
    }

    #[test]
    fn navigation_focus_scroll_and_help_transitions() {
        let mut app = app_with_targets();
        assert_eq!(app.selected, 0);
        press(&mut app, KeyCode::Char('j'));
        assert_eq!(app.selected, 1);
        press(&mut app, KeyCode::Down);
        assert_eq!(app.selected, 1);
        press(&mut app, KeyCode::Char('k'));
        assert_eq!(app.selected, 0);
        press(&mut app, KeyCode::Up);
        assert_eq!(app.selected, 0);
        assert_eq!(app.focus, Focus::Targets);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, Focus::Logs);
        press(&mut app, KeyCode::BackTab);
        assert_eq!(app.focus, Focus::Targets);
        app.log_scroll = 100;
        press(&mut app, KeyCode::End);
        assert_eq!(app.log_scroll, 0);
        press(&mut app, KeyCode::Home);
        assert_eq!(app.log_scroll, app.logs.len());
        press(&mut app, KeyCode::PageDown);
        assert_eq!(app.log_scroll, 0);
        press(&mut app, KeyCode::Char('?'));
        assert!(app.help_open);
        press(&mut app, KeyCode::Char('?'));
        assert!(!app.help_open);
        press(&mut app, KeyCode::Char('?'));
        press(&mut app, KeyCode::Esc);
        assert!(!app.help_open);
        app.status = "x".into();
        press(&mut app, KeyCode::Esc);
        assert!(app.status.is_empty());
    }

    #[test]
    fn empty_targets_navigation_and_execute_keys_are_safe() {
        let mut app = test_app(Vec::new(), &[]);
        press(&mut app, KeyCode::Char('j'));
        press(&mut app, KeyCode::Char('k'));
        press(&mut app, KeyCode::Char('b'));
        assert_eq!(app.selected, 0);
        assert!(app.current_target().is_none());
    }

    #[test]
    fn draw_renders_shell_and_help_without_panicking_at_small_sizes() {
        for (width, height) in [(40, 10), (1, 1)] {
            let app = app_with_targets();
            let backend = ratatui::backend::TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &app)).unwrap();
            if width >= 40 {
                let text = buffer_text(&terminal);
                assert!(text.contains("PolyOrch TUI"), "{text}");
                assert!(text.contains("targets: 2"), "{text}");
            }
        }
        let mut app = app_with_targets();
        app.help_open = true;
        let backend = ratatui::backend::TestBackend::new(40, 10);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let text = buffer_text(&terminal);
        assert!(text.contains("Keybindings"), "{text}");
    }

    #[test]
    fn draw_renders_empty_targets_and_events_state() {
        let app = test_app(Vec::new(), &[]);
        let backend = ratatui::backend::TestBackend::new(80, 20);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let text = buffer_text(&terminal);
        assert!(text.contains("Targets (0)"), "{text}");
        assert!(text.contains("no events yet"), "{text}");
        assert!(text.contains("no target selected"), "{text}");
    }

    #[test]
    fn event_writer_splits_lines_and_flushes_partial_on_drop() {
        let (tx, rx) = mpsc::sync_channel::<UiEvent>(8);
        {
            let mut writer = EventWriter::new(tx.clone());
            writer.write_all(b"one\ntwo\npart").unwrap();
            writer.flush().unwrap();
            match rx.try_recv().unwrap() {
                UiEvent::Line(line) => assert_eq!(line, "one"),
                UiEvent::Done { .. } => panic!("unexpected done"),
            }
            match rx.try_recv().unwrap() {
                UiEvent::Line(line) => assert_eq!(line, "two"),
                UiEvent::Done { .. } => panic!("unexpected done"),
            }
            assert!(rx.try_recv().is_err(), "partial line sent before drop");
        }
        match rx.try_recv().unwrap() {
            UiEvent::Line(line) => assert_eq!(line, "part"),
            UiEvent::Done { .. } => panic!("unexpected done"),
        }
        tx.send(UiEvent::Done {
            verb: "build",
            selector: "target:alpha".into(),
            code: 0,
        })
        .unwrap();
        match rx.try_recv().unwrap() {
            UiEvent::Done { verb, code, .. } => {
                assert_eq!(verb, "build");
                assert_eq!(code, 0);
            }
            UiEvent::Line(_) => panic!("expected done"),
        }
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn event_writer_applies_bounded_channel_backpressure() {
        let (tx, rx) = mpsc::sync_channel::<UiEvent>(4);
        let finished = std::sync::Arc::new(AtomicBool::new(false));
        let thread_finished = std::sync::Arc::clone(&finished);
        let handle = std::thread::spawn(move || {
            let mut writer = EventWriter::new(tx);
            for i in 0..10 {
                writer.write_all(format!("line-{i}\n").as_bytes()).unwrap();
            }
            drop(writer);
            thread_finished.store(true, Ordering::SeqCst);
        });
        match rx.recv_timeout(Duration::from_secs(2)).unwrap() {
            UiEvent::Line(line) => assert_eq!(line, "line-0"),
            UiEvent::Done { .. } => panic!("unexpected done"),
        }
        std::thread::sleep(Duration::from_millis(30));
        assert!(
            !finished.load(Ordering::SeqCst),
            "writer bypassed bounded channel backpressure"
        );
        for expected in 1..10 {
            match rx.recv_timeout(Duration::from_secs(2)).unwrap() {
                UiEvent::Line(line) => assert_eq!(line, format!("line-{expected}")),
                UiEvent::Done { .. } => panic!("unexpected done"),
            }
        }
        handle.join().unwrap();
        assert!(finished.load(Ordering::SeqCst));
    }

    #[test]
    fn cancel_state_retries_and_escalates_on_synthetic_clock() {
        let mut state = CancelState::default();
        assert_eq!(state.poll(0), CancelAction::None);
        assert!(!state.pending());
        state.request(100, false);
        assert!(state.pending());
        assert!(!state.wants_quit());
        assert_eq!(state.poll(100), CancelAction::Signal(SIG_INT));
        assert_eq!(state.poll(600), CancelAction::Signal(SIG_INT));
        assert_eq!(state.poll(1100), CancelAction::Signal(SIG_TERM));
        assert_eq!(state.poll(1500), CancelAction::None);
        assert_eq!(state.poll(2100), CancelAction::Signal(SIG_KILL));
        assert_eq!(state.poll(4999), CancelAction::None);
        assert_eq!(state.poll(5100), CancelAction::Force);
        assert_eq!(state.poll(6000), CancelAction::Force);

        let mut quit = CancelState::default();
        quit.request(0, true);
        assert!(quit.wants_quit());
        assert_eq!(quit.poll(0), CancelAction::Signal(SIG_INT));
    }

    #[test]
    fn drain_caps_per_tick_and_flushes_lines_before_done() {
        let (tx, rx) = mpsc::sync_channel::<UiEvent>(512);
        for i in 0..300 {
            tx.send(UiEvent::Line(format!("line-{i}"))).unwrap();
        }
        tx.send(UiEvent::Done {
            verb: "build",
            selector: "target:alpha".into(),
            code: 0,
        })
        .unwrap();
        let mut app = app_with_targets();
        app.targets[0].state = TargetState::Running;
        app.running = Some(RunningJob {
            verb: "build",
            selector: "target:alpha".into(),
            target_index: Some(0),
            rx,
            cancel: CancelState::default(),
            retry_signal: None,
            handle: None,
        });
        assert_eq!(service_running(&mut app, 0), None);
        assert_eq!(app.logs.len(), MAX_DRAIN_PER_TICK);
        assert!(app.running.is_some());
        assert_eq!(app.targets[0].state, TargetState::Running);
        assert_eq!(service_running(&mut app, 0), None);
        assert!(app.running.is_none());
        assert_eq!(app.logs.len(), 301);
        assert_eq!(app.targets[0].state, TargetState::Ok);
        assert_eq!(app.status, "build target:alpha exited 0");
        assert_eq!(app.logs.lines.back().unwrap(), &app.status);
    }

    #[test]
    fn service_running_exits_on_pending_quit_after_done() {
        let (tx, rx) = mpsc::sync_channel::<UiEvent>(8);
        let mut app = app_with_targets();
        app.running = Some(RunningJob {
            verb: "build",
            selector: "target:alpha".into(),
            target_index: Some(0),
            rx,
            cancel: CancelState::default(),
            retry_signal: None,
            handle: None,
        });
        app.request_cancel(0, true);
        tx.send(UiEvent::Done {
            verb: "build",
            selector: "target:alpha".into(),
            code: 1,
        })
        .unwrap();
        assert_eq!(service_running(&mut app, 10), Some(0));
        assert!(app.running.is_none());
        assert_eq!(app.targets[0].state, TargetState::Failed);
    }
}
