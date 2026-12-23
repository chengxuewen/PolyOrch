//! Full-screen interactive TUI frontend over the existing query and execution
//! engine. Terminal/session ownership and rendering live here; scheduling and
//! secret redaction stay in the CLI child engine.

use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsStr;
use std::io::{self, IsTerminal, Write};
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::sync::{Once, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum NodeKind {
    Target,
    Task,
}

impl NodeKind {
    fn prefix(self) -> &'static str {
        match self {
            NodeKind::Target => "target",
            NodeKind::Task => "task",
        }
    }

    fn title(self) -> &'static str {
        match self {
            NodeKind::Target => "Targets",
            NodeKind::Task => "Tasks",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct NodeKey {
    kind: NodeKind,
    id: String,
}

impl NodeKey {
    fn new(kind: NodeKind, id: impl Into<String>) -> Self {
        Self {
            kind,
            id: id.into(),
        }
    }

    fn selector(&self) -> String {
        format!("{}:{}", self.kind.prefix(), self.id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NodeState {
    Idle,
    Running,
    Ok,
    Failed,
}

impl NodeState {
    fn label(self) -> &'static str {
        match self {
            NodeState::Idle => "",
            NodeState::Running => " [running]",
            NodeState::Ok => " [ok]",
            NodeState::Failed => " [failed]",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DependentRef {
    source: NodeKey,
    raw: String,
    raw_refs: Vec<String>,
}

#[derive(Clone, Debug)]
struct NodeInfo {
    needs_raw: Vec<String>,
}

#[derive(Clone, Debug, Default)]
struct WorkspaceModel {
    target_ids: Vec<String>,
    task_ids: Vec<String>,
    env_count: usize,
    nodes: HashMap<NodeKey, NodeInfo>,
    dependents_direct: HashMap<NodeKey, Vec<DependentRef>>,
}

fn value_ids(value: Option<&Value>) -> Vec<String> {
    let mut ids: Vec<String> = value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| match item {
                    Value::String(text) => Some(text.clone()),
                    Value::Object(map) => map.get("id").and_then(Value::as_str).map(str::to_string),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    ids.dedup();
    ids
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

fn parse_reference_target(raw: &str) -> Option<NodeKey> {
    if let Some(rest) = raw.strip_prefix("target:") {
        let id = rest.split('#').next().unwrap_or(rest);
        if !id.is_empty() {
            return Some(NodeKey::new(NodeKind::Target, id));
        }
    }
    if let Some(rest) = raw.strip_prefix("task:") {
        let id = rest.split('#').next().unwrap_or(rest);
        if !id.is_empty() {
            return Some(NodeKey::new(NodeKind::Task, id));
        }
    }
    None
}

fn normalize_reference(raw: &str, nodes: &HashMap<NodeKey, NodeInfo>) -> Option<NodeKey> {
    if let Some(key) = parse_reference_target(raw) {
        return nodes.contains_key(&key).then_some(key);
    }
    if let Some(rest) = raw.strip_prefix("artifact:") {
        let producer = rest.split('/').next().unwrap_or(rest);
        if !producer.is_empty() {
            let key = NodeKey::new(NodeKind::Target, producer);
            return nodes.contains_key(&key).then_some(key);
        }
    }
    None
}

fn graph_edges_reverse(
    nodes: &HashMap<NodeKey, NodeInfo>,
    edges: Option<&Value>,
) -> HashMap<NodeKey, Vec<DependentRef>> {
    let mut collected: HashMap<NodeKey, HashMap<NodeKey, Vec<String>>> = HashMap::new();
    let items = edges.and_then(Value::as_array).cloned().unwrap_or_default();
    for edge in items {
        let Some(from_raw) = edge.get("from").and_then(Value::as_str) else {
            continue;
        };
        let Some(to_raw) = edge.get("to").and_then(Value::as_str) else {
            continue;
        };
        let Some(source) = parse_reference_target(from_raw) else {
            continue;
        };
        if !nodes.contains_key(&source) {
            continue;
        }
        let Some(target) = normalize_reference(to_raw, nodes) else {
            continue;
        };
        collected
            .entry(target)
            .or_default()
            .entry(source)
            .or_default()
            .push(to_raw.to_string());
    }
    let mut result: HashMap<NodeKey, Vec<DependentRef>> = HashMap::new();
    for (target, sources) in collected {
        let mut row: Vec<DependentRef> = sources
            .into_iter()
            .map(|(source, mut raw_refs)| {
                raw_refs.sort();
                raw_refs.dedup();
                let raw = source.selector();
                DependentRef {
                    source,
                    raw,
                    raw_refs,
                }
            })
            .collect();
        row.sort_by(|a, b| (a.source.kind, &a.source.id).cmp(&(b.source.kind, &b.source.id)));
        result.insert(target, row);
    }
    result
}

impl WorkspaceModel {
    fn build(list: &Value, graph: Result<Value, String>) -> (Self, Option<String>) {
        let target_ids = value_ids(list.get("targets"));
        let task_ids = value_ids(list.get("tasks"));
        let env_count = list
            .get("envs")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        let mut model = Self {
            target_ids: target_ids.clone(),
            task_ids: task_ids.clone(),
            env_count,
            nodes: HashMap::new(),
            dependents_direct: HashMap::new(),
        };
        for id in target_ids {
            let key = NodeKey::new(NodeKind::Target, id);
            model.nodes.insert(
                key.clone(),
                NodeInfo {
                    needs_raw: Vec::new(),
                },
            );
        }
        for id in task_ids {
            let key = NodeKey::new(NodeKind::Task, id);
            model.nodes.insert(
                key.clone(),
                NodeInfo {
                    needs_raw: Vec::new(),
                },
            );
        }
        match graph {
            Ok(data) => {
                if let Some(nodes) = data.get("nodes").and_then(Value::as_array) {
                    for node in nodes {
                        let kind = match node.get("kind").and_then(Value::as_str) {
                            Some("target") => NodeKind::Target,
                            Some("task") => NodeKind::Task,
                            _ => continue,
                        };
                        let Some(id) = node.get("id").and_then(Value::as_str) else {
                            continue;
                        };
                        let key = NodeKey::new(kind, id);
                        if let Some(info) = model.nodes.get_mut(&key) {
                            info.needs_raw = string_list(node, "needs");
                        }
                    }
                }
                model.dependents_direct = graph_edges_reverse(&model.nodes, data.get("edges"));
                (model, None)
            }
            Err(error) => (model, Some(error)),
        }
    }

    fn ids(&self, kind: NodeKind) -> &[String] {
        match kind {
            NodeKind::Target => &self.target_ids,
            NodeKind::Task => &self.task_ids,
        }
    }

    fn needs(&self, key: &NodeKey) -> &[String] {
        self.nodes
            .get(key)
            .map(|node| node.needs_raw.as_slice())
            .unwrap_or(&[])
    }

    fn dependents(&self, key: &NodeKey) -> &[DependentRef] {
        self.dependents_direct
            .get(key)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DescribeInfo {
    selector: String,
    kind: String,
    id: String,
    adapter: Option<String>,
    needs: Option<Vec<String>>,
    platforms: Vec<String>,
    platform_set: Option<String>,
}

impl DescribeInfo {
    fn from_value(data: &Value, selector: &str) -> Self {
        let adapter = data
            .get("adapter")
            .and_then(Value::as_str)
            .map(str::to_string);
        let needs = data.get("needs").and_then(Value::as_array).map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect::<Vec<_>>()
        });
        Self {
            selector: data
                .get("selector")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| selector.to_string()),
            kind: data
                .get("kind")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| "-".to_string()),
            id: data
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| "-".to_string()),
            adapter,
            needs,
            platforms: string_list(data, "platforms"),
            platform_set: data
                .get("platformSet")
                .and_then(Value::as_str)
                .map(str::to_string),
        }
    }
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

fn dependents_text(model: &WorkspaceModel, key: &NodeKey) -> String {
    let deps = model.dependents(key);
    if deps.is_empty() {
        "-".to_string()
    } else {
        deps.iter()
            .map(|dep| sanitize_or_dash(&dep.source.selector()))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn detail_lines_for_node(
    key: &NodeKey,
    described: Option<&Result<DescribeInfo, String>>,
    model: &WorkspaceModel,
) -> Vec<String> {
    match described {
        Some(Ok(info)) => {
            let needs = info
                .needs
                .as_deref()
                .filter(|items| !items.is_empty())
                .unwrap_or_else(|| model.needs(key));
            vec![
                format!("selector: {}", sanitize_or_dash(&info.selector)),
                format!("kind: {}", sanitize_or_dash(&info.kind)),
                format!(
                    "adapter: {}",
                    info.adapter
                        .as_deref()
                        .map(sanitize_or_dash)
                        .unwrap_or_else(|| "-".to_string())
                ),
                format!("needs: {}", join_ids(needs)),
                format!("dependents: {}", dependents_text(model, key)),
                format!(
                    "platforms: {}",
                    if info.platforms.is_empty() {
                        "-".to_string()
                    } else {
                        join_ids(&info.platforms)
                    }
                ),
                format!(
                    "platformSet: {}",
                    info.platform_set
                        .as_deref()
                        .map(sanitize_or_dash)
                        .unwrap_or_else(|| "-".to_string())
                ),
            ]
        }
        Some(Err(_)) => vec![
            format!("selector: {}", sanitize_or_dash(&key.selector())),
            format!("kind: {}", key.kind.prefix()),
            "adapter: ?".to_string(),
            format!("needs: {}", join_ids(model.needs(key))),
            format!("dependents: {}", dependents_text(model, key)),
            "platforms: -".to_string(),
            "platformSet: -".to_string(),
        ],
        None => vec![
            format!("selector: {}", sanitize_or_dash(&key.selector())),
            format!("kind: {}", key.kind.prefix()),
            "adapter: -".to_string(),
            format!("needs: {}", join_ids(model.needs(key))),
            format!("dependents: {}", dependents_text(model, key)),
            "platforms: -".to_string(),
            "platformSet: -".to_string(),
        ],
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
    node_key: Option<NodeKey>,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum RefGroup {
    Needs,
    UsedBy,
}

impl RefGroup {
    fn title(self) -> &'static str {
        match self {
            RefGroup::Needs => "Needs",
            RefGroup::UsedBy => "Used by",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Row {
    Section {
        kind: NodeKind,
        total: usize,
        visible: usize,
        filtered: bool,
    },
    Node(NodeKey),
    ReferenceGroup {
        from: NodeKey,
        group: RefGroup,
    },
    Reference {
        from: NodeKey,
        group: RefGroup,
        raw: String,
        resolved: Option<NodeKey>,
    },
    Inert(String),
}

impl Row {
    fn focusable(&self) -> bool {
        matches!(
            self,
            Row::Section { .. } | Row::Node(_) | Row::Reference { .. }
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Selection {
    Section(NodeKind),
    Node(NodeKey),
    Reference {
        from: NodeKey,
        group: RefGroup,
        raw: String,
    },
}

fn selection_for_row(row: &Row) -> Option<Selection> {
    match row {
        Row::Section { kind, .. } => Some(Selection::Section(*kind)),
        Row::Node(key) => Some(Selection::Node(key.clone())),
        Row::Reference {
            from, group, raw, ..
        } => Some(Selection::Reference {
            from: from.clone(),
            group: *group,
            raw: raw.clone(),
        }),
        _ => None,
    }
}

fn section_heading(kind: NodeKind, total: usize, visible: usize, filtered: bool) -> String {
    if filtered {
        format!("{} ({}/{})", kind.title(), visible, total)
    } else {
        format!("{} ({})", kind.title(), total)
    }
}

struct App {
    model: WorkspaceModel,
    disabled: Option<&'static str>,
    selection: Selection,
    focus: Focus,
    states: HashMap<NodeKey, NodeState>,
    details: HashMap<NodeKey, Result<DescribeInfo, String>>,
    expanded: HashMap<NodeKey, bool>,
    targets_section_expanded: bool,
    tasks_section_expanded: bool,
    filter_query: String,
    filter_active: bool,
    outline_scroll: usize,
    detail_scroll: usize,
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
    fn from_queries(flags: &Flags, list: &Value, graph: Result<Value, String>) -> Self {
        let (model, graph_error) = WorkspaceModel::build(list, graph);
        let selection = if let Some(id) = model.target_ids.first() {
            Selection::Node(NodeKey::new(NodeKind::Target, id.clone()))
        } else if let Some(id) = model.task_ids.first() {
            Selection::Node(NodeKey::new(NodeKind::Task, id.clone()))
        } else {
            Selection::Section(NodeKind::Target)
        };
        let mut app = Self {
            model,
            disabled: crate::tui_exec::disabled_reason(flags),
            selection,
            focus: Focus::Targets,
            states: HashMap::new(),
            details: HashMap::new(),
            expanded: HashMap::new(),
            targets_section_expanded: true,
            tasks_section_expanded: true,
            filter_query: String::new(),
            filter_active: false,
            outline_scroll: 0,
            detail_scroll: 0,
            logs: LogBuffer::default(),
            log_scroll: 0,
            help_open: false,
            status: String::new(),
            running: None,
            external_exit: false,
            mouse_requested: !flags.no_mouse,
            mouse_failed: false,
            color: color_enabled(flags.no_color, std::env::var_os("NO_COLOR").as_deref()),
        };
        if let Some(error) = graph_error {
            app.append_error_line(error);
        }
        app
    }

    fn ensure_selected_describe(&mut self, flags: &Flags) {
        if let Selection::Node(key) = self.selection.clone() {
            self.ensure_describe(&key, flags);
        }
    }

    fn append_error_line(&mut self, line: String) {
        let line = sanitize_terminal_text(&line);
        self.logs.push(line.clone());
        self.status = line;
    }

    fn target_count(&self) -> usize {
        self.model.target_ids.len()
    }

    fn task_count(&self) -> usize {
        self.model.task_ids.len()
    }

    fn env_count(&self) -> usize {
        self.model.env_count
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

    fn execution_status(&self) -> String {
        match self.disabled {
            Some(reason) => format!("execution: disabled ({})", sanitize_terminal_text(reason)),
            None => "execution: enabled".to_string(),
        }
    }

    #[cfg(test)]
    fn section_expanded_set_for_test(&mut self, kind: NodeKind, expanded: bool) {
        match kind {
            NodeKind::Target => self.targets_section_expanded = expanded,
            NodeKind::Task => self.tasks_section_expanded = expanded,
        }
    }

    fn section_expanded(&self, kind: NodeKind) -> bool {
        match kind {
            NodeKind::Target => self.targets_section_expanded,
            NodeKind::Task => self.tasks_section_expanded,
        }
    }

    fn set_section_expanded(&mut self, kind: NodeKind, expanded: bool) {
        match kind {
            NodeKind::Target => self.targets_section_expanded = expanded,
            NodeKind::Task => self.tasks_section_expanded = expanded,
        }
        self.cancel_drag();
    }

    fn has_children(&self, key: &NodeKey) -> bool {
        !self.model.needs(key).is_empty() || !self.model.dependents(key).is_empty()
    }

    fn node_expanded(&self, key: &NodeKey) -> bool {
        *self.expanded.get(key).unwrap_or(&false)
    }

    fn node_matches_filter(&self, key: &NodeKey) -> bool {
        if self.filter_query.is_empty() {
            return true;
        }
        let query = self.filter_query.to_lowercase();
        key.id.to_lowercase().contains(&query)
            || key.selector().to_lowercase().contains(&query)
            || key.kind.prefix().contains(&query)
    }

    fn flatten_rows(&self) -> Vec<Row> {
        let filtered = !self.filter_query.is_empty();
        let mut rows = Vec::new();
        for kind in [NodeKind::Target, NodeKind::Task] {
            let ids = self.model.ids(kind);
            let visible: Vec<&String> = ids
                .iter()
                .filter(|id| self.node_matches_filter(&NodeKey::new(kind, (*id).clone())))
                .collect();
            rows.push(Row::Section {
                kind,
                total: ids.len(),
                visible: visible.len(),
                filtered,
            });
            if !self.section_expanded(kind) {
                continue;
            }
            if filtered && visible.is_empty() {
                rows.push(Row::Inert("no matches".to_string()));
                continue;
            }
            if ids.is_empty() {
                rows.push(Row::Inert(match kind {
                    NodeKind::Target => "no targets".to_string(),
                    NodeKind::Task => "no tasks".to_string(),
                }));
                continue;
            }
            for id in visible {
                let key = NodeKey::new(kind, id.clone());
                rows.push(Row::Node(key.clone()));
                if !self.node_expanded(&key) || !self.has_children(&key) {
                    continue;
                }
                let mut seen = HashSet::new();
                let mut need_refs = Vec::new();
                for raw in self.model.needs(&key) {
                    if seen.insert(raw.clone()) {
                        need_refs.push(raw.clone());
                    }
                }
                if !need_refs.is_empty() {
                    rows.push(Row::ReferenceGroup {
                        from: key.clone(),
                        group: RefGroup::Needs,
                    });
                    for raw in need_refs {
                        let resolved = normalize_reference(&raw, &self.model.nodes);
                        rows.push(Row::Reference {
                            from: key.clone(),
                            group: RefGroup::Needs,
                            raw,
                            resolved,
                        });
                    }
                }
                let deps = self.model.dependents(&key);
                if !deps.is_empty() {
                    rows.push(Row::ReferenceGroup {
                        from: key.clone(),
                        group: RefGroup::UsedBy,
                    });
                    for dep in deps {
                        rows.push(Row::Reference {
                            from: key.clone(),
                            group: RefGroup::UsedBy,
                            raw: dep.raw.clone(),
                            resolved: Some(dep.source.clone()),
                        });
                    }
                }
            }
        }
        rows
    }

    fn selected_row_index(&self, rows: &[Row]) -> Option<usize> {
        rows.iter().position(|row| match (&self.selection, row) {
            (Selection::Section(kind), Row::Section { kind: row_kind, .. }) => kind == row_kind,
            (Selection::Node(key), Row::Node(row_key)) => key == row_key,
            (
                Selection::Reference { from, group, raw },
                Row::Reference {
                    from: row_from,
                    group: row_group,
                    raw: row_raw,
                    ..
                },
            ) => from == row_from && group == row_group && raw == row_raw,
            _ => false,
        })
    }

    fn ensure_describe(&mut self, key: &NodeKey, flags: &Flags) {
        if self.details.contains_key(key) {
            return;
        }
        let selector = key.selector();
        match query_data("describe", Some(&selector), flags) {
            Ok(data) => {
                let info = DescribeInfo::from_value(&data, &selector);
                self.details.insert(key.clone(), Ok(info));
            }
            Err(error) => {
                let line = render_error("describe", &error);
                self.logs.push(line.clone());
                self.details.insert(key.clone(), Err(line));
            }
        }
    }

    fn set_selection(&mut self, selection: Selection, flags: &Flags) {
        self.selection = selection;
        self.detail_scroll = 0;
        if let Selection::Node(key) = self.selection.clone() {
            self.ensure_describe(&key, flags);
        }
    }

    fn select_row_index(&mut self, rows: &[Row], index: usize, flags: &Flags) {
        let Some(row) = rows.get(index) else {
            return;
        };
        if let Some(selection) = selection_for_row(row) {
            self.set_selection(selection, flags);
        }
    }

    fn move_selection(&mut self, delta: isize, flags: &Flags) {
        let rows = self.flatten_rows();
        let focusable: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.focusable())
            .map(|(index, _)| index)
            .collect();
        if focusable.is_empty() {
            return;
        }
        let current = self.selected_row_index(&rows);
        let position =
            current.and_then(|index| focusable.iter().position(|candidate| *candidate == index));
        let new_position = match (position, delta) {
            (Some(position), delta) => {
                let candidate = position as isize + delta;
                candidate.clamp(0, focusable.len() as isize - 1) as usize
            }
            (None, delta) if delta < 0 => focusable.len() - 1,
            (None, _) => 0,
        };
        let index = focusable[new_position];
        self.select_row_index(&rows, index, flags);
        if index < self.outline_scroll {
            self.outline_scroll = index;
        }
    }

    fn select_first_visible(&mut self, flags: &Flags) {
        let rows = self.flatten_rows();
        let index = rows
            .iter()
            .position(|row| matches!(row, Row::Node(_)))
            .unwrap_or(0);
        self.select_row_index(&rows, index, flags);
        self.outline_scroll = 0;
    }

    fn select_edge(&mut self, last: bool, flags: &Flags) {
        let rows = self.flatten_rows();
        let focusable: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.focusable())
            .map(|(index, _)| index)
            .collect();
        if let Some(index) = if last {
            focusable.last().copied()
        } else {
            focusable.first().copied()
        } {
            self.select_row_index(&rows, index, flags);
        }
    }

    fn page_selection(&mut self, pages: isize, flags: &Flags) {
        let rows = self.flatten_rows();
        let focusable: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.focusable())
            .map(|(index, _)| index)
            .collect();
        if focusable.is_empty() {
            return;
        }
        let current = self
            .selected_row_index(&rows)
            .and_then(|index| focusable.iter().position(|candidate| *candidate == index))
            .unwrap_or(0);
        let target =
            (current as isize + pages * 10).clamp(0, focusable.len() as isize - 1) as usize;
        self.select_row_index(&rows, focusable[target], flags);
    }

    fn detail_lines(&self) -> Vec<String> {
        match &self.selection {
            Selection::Section(_) => vec!["no node selected".to_string()],
            Selection::Node(key) => detail_lines_for_node(key, self.details.get(key), &self.model),
            Selection::Reference { raw, .. } => {
                let resolved = normalize_reference(raw, &self.model.nodes);
                vec![
                    format!("reference: {}", sanitize_or_dash(raw)),
                    format!(
                        "resolved: {}",
                        resolved
                            .map(|key| key.selector())
                            .unwrap_or_else(|| "not a node".to_string())
                    ),
                ]
            }
        }
    }

    fn jump_reference(&mut self, raw: &str, flags: &Flags) {
        match normalize_reference(raw, &self.model.nodes) {
            Some(key) => {
                if !self.filter_query.is_empty() && !self.node_matches_filter(&key) {
                    self.filter_query.clear();
                }
                self.set_section_expanded(key.kind, true);
                self.set_selection(Selection::Node(key), flags);
                let rows = self.flatten_rows();
                if let Some(index) = self.selected_row_index(&rows) {
                    self.outline_scroll = index;
                }
                self.cancel_drag();
            }
            None => {
                self.status = format!(
                    "reference {} is not a workspace node",
                    sanitize_terminal_text(raw)
                );
            }
        }
    }

    fn toggle_expand_selected(&mut self, flags: &Flags) {
        match self.selection.clone() {
            Selection::Section(kind) => {
                let expanded = self.section_expanded(kind);
                self.set_section_expanded(kind, !expanded);
            }
            Selection::Node(key) => {
                if self.has_children(&key) {
                    let expanded = self.node_expanded(&key);
                    self.expanded.insert(key, !expanded);
                    self.cancel_drag();
                }
            }
            Selection::Reference { raw, .. } => {
                self.jump_reference(&raw, flags);
            }
        }
    }

    fn set_selected_expansion(&mut self, expanded: bool) {
        match self.selection.clone() {
            Selection::Section(kind) => self.set_section_expanded(kind, expanded),
            Selection::Node(key) => {
                if self.has_children(&key) {
                    self.expanded.insert(key, expanded);
                    self.cancel_drag();
                } else if expanded {
                    // leaf has no children
                }
            }
            Selection::Reference { .. } => {}
        }
    }

    fn cancel_drag(&mut self) {}

    fn exec_plan_for_selection(&self, mut verb: &'static str) -> Result<ExecPlan, String> {
        match &self.selection {
            Selection::Node(key) => match key.kind {
                NodeKind::Task if verb == "run" => Ok(ExecPlan {
                    verb,
                    selector: key.selector(),
                    node: key.clone(),
                }),
                NodeKind::Task => Err("task supports run only (r)".to_string()),
                NodeKind::Target => {
                    if !matches!(verb, "build" | "test" | "pack" | "run" | "clean") {
                        verb = "run";
                    }
                    Ok(ExecPlan {
                        verb,
                        selector: key.selector(),
                        node: key.clone(),
                    })
                }
            },
            Selection::Reference { .. } => {
                Err("reference row not executable (Enter jumps)".to_string())
            }
            Selection::Section(_) => {
                if verb == "run" {
                    Err("no target or task selected".to_string())
                } else {
                    Err("no target selected".to_string())
                }
            }
        }
    }

    fn start_execution(&mut self, verb: &'static str, flags: &Flags) {
        if self.running.is_some() {
            self.status = "execution already running".to_string();
            return;
        }
        match self.exec_plan_for_selection(verb) {
            Ok(plan) => self.spawn_execution(plan, flags),
            Err(status) => self.status = status,
        }
    }

    fn spawn_execution(&mut self, plan: ExecPlan, flags: &Flags) {
        let ExecPlan {
            verb,
            selector,
            node,
        } = plan;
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
        self.states.insert(node.clone(), NodeState::Running);
        self.status = format!("running {verb} {selector}");
        self.running = Some(RunningJob {
            verb,
            selector,
            node_key: Some(node),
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

    fn apply_refresh(&mut self, list: &Value, graph: Value, flags: &Flags) {
        let (new_model, _) = WorkspaceModel::build(list, Ok(graph));
        let old_states = std::mem::take(&mut self.states);
        self.states = old_states
            .into_iter()
            .filter(|(key, _)| new_model.nodes.contains_key(key))
            .collect();
        self.expanded
            .retain(|key, _| new_model.nodes.contains_key(key));
        self.model = new_model;
        self.details.clear();
        let rows = self.flatten_rows();
        if self.selected_row_index(&rows).is_none() {
            self.select_first_visible(flags);
        } else if let Selection::Node(key) = self.selection.clone() {
            self.ensure_describe(&key, flags);
        }
        self.outline_scroll = self.outline_scroll.min(rows.len().saturating_sub(1));
        self.status = "refreshed".to_string();
    }

    fn refresh_from_queries(
        &mut self,
        list: Result<Value, String>,
        graph: Result<Value, String>,
        flags: &Flags,
    ) {
        if self.running.is_some() {
            self.status = "execution already running".to_string();
            return;
        }
        let list = match list {
            Ok(list) => list,
            Err(error) => {
                self.append_error_line(error);
                return;
            }
        };
        let graph = match graph {
            Ok(graph) => graph,
            Err(error) => {
                self.append_error_line(error);
                return;
            }
        };
        self.apply_refresh(&list, graph, flags);
    }

    fn refresh(&mut self, flags: &Flags) {
        let list = query_data("list", None, flags).map_err(|error| render_error("list", &error));
        let graph = if list.is_ok() {
            query_data("graph", None, flags).map_err(|error| render_error("graph", &error))
        } else {
            Err(String::new())
        };
        self.refresh_from_queries(list, graph, flags);
    }
}

#[derive(Debug, PartialEq, Eq)]
struct ExecPlan {
    verb: &'static str,
    selector: String,
    node: NodeKey,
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

fn outline_lines(app: &App) -> Vec<Line<'static>> {
    let rows = app.flatten_rows();
    let mut lines = Vec::new();
    for row in rows.iter().skip(app.outline_scroll) {
        let text = match row {
            Row::Section {
                kind,
                total,
                visible,
                filtered,
            } => {
                let expanded = app.section_expanded(*kind);
                let glyph = if expanded { "▾" } else { "▸" };
                format!(
                    "{} {}",
                    glyph,
                    section_heading(*kind, *total, *visible, *filtered)
                )
            }
            Row::Node(key) => {
                let expander = if app.has_children(key) {
                    if app.node_expanded(key) {
                        "▾ "
                    } else {
                        "▸ "
                    }
                } else {
                    "  "
                };
                let state = app.states.get(key).copied().unwrap_or(NodeState::Idle);
                format!("{}{}{}", expander, sanitize_or_dash(&key.id), state.label())
            }
            Row::ReferenceGroup { group, .. } => {
                format!("    {}", group.title())
            }
            Row::Reference { raw, .. } => {
                format!("      {}", sanitize_or_dash(raw))
            }
            Row::Inert(text) => format!("    {}", sanitize_or_dash(text)),
        };
        lines.push(Line::from(text));
    }
    lines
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
            app.target_count(),
            app.task_count(),
            app.env_count()
        )),
        Line::from(app.execution_status()),
    ]);
    frame.render_widget(header, header_area);

    let outline_pane = Paragraph::new(outline_lines(app)).block(
        Block::default()
            .borders(Borders::ALL)
            .title(format!("Workspace Outline ({})", app.model.nodes.len())),
    );
    frame.render_widget(outline_pane, body[0]);

    let detail = app
        .detail_lines()
        .into_iter()
        .map(Line::from)
        .collect::<Vec<_>>();
    let details_pane = Paragraph::new(detail)
        .wrap(Wrap { trim: true })
        .block(Block::default().borders(Borders::ALL).title("Details"));
    frame.render_widget(details_pane, body[1]);

    let events_height = body[2].height.saturating_sub(2) as usize;
    let event_lines: Vec<Line> = if app.logs.is_empty() {
        vec![Line::from("no events yet - press ? for keys")]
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

    let footer_base = if app.filter_active {
        format!(
            "filter: {}_ (Enter apply, Esc clear)",
            sanitize_terminal_text(&app.filter_query)
        )
    } else if app.status.is_empty() {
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
    if app.filter_active {
        if ctrl && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C')) {
            if app.running.is_some() {
                app.request_cancel(now_ms, false);
            } else {
                app.filter_query.clear();
                app.filter_active = false;
                app.select_first_visible(flags);
            }
            return KeyOutcome::Continue;
        }
        if ctrl && matches!(key.code, KeyCode::Char('u') | KeyCode::Char('U')) {
            app.filter_query.clear();
            app.select_first_visible(flags);
            return KeyOutcome::Continue;
        }
        match key.code {
            KeyCode::Char(ch) if !ctrl && !ch.is_control() => {
                app.filter_query.push(ch);
                app.select_first_visible(flags);
            }
            KeyCode::Backspace => {
                app.filter_query.pop();
                app.select_first_visible(flags);
            }
            KeyCode::Up => app.move_selection(-1, flags),
            KeyCode::Down => app.move_selection(1, flags),
            KeyCode::Enter => {
                app.filter_active = false;
            }
            KeyCode::Esc => {
                app.filter_query.clear();
                app.filter_active = false;
                app.select_first_visible(flags);
            }
            _ => {}
        }
        return KeyOutcome::Continue;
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
        } else if !app.filter_query.is_empty() {
            app.filter_query.clear();
            app.select_first_visible(flags);
        } else {
            app.status.clear();
        }
        return KeyOutcome::Continue;
    }
    if app.help_open {
        return KeyOutcome::Continue;
    }
    if ctrl && matches!(key.code, KeyCode::Char('r') | KeyCode::Char('R')) {
        app.refresh(flags);
        return KeyOutcome::Continue;
    }
    match key.code {
        KeyCode::F(5) => app.refresh(flags),
        KeyCode::Tab | KeyCode::BackTab => {
            app.focus = match app.focus {
                Focus::Targets => Focus::Logs,
                Focus::Logs => Focus::Targets,
            };
        }
        KeyCode::Up | KeyCode::Char('k') => match app.focus {
            Focus::Targets => app.move_selection(-1, flags),
            Focus::Logs => {
                app.log_scroll = (app.log_scroll + 1).min(app.logs.len());
            }
        },
        KeyCode::Down | KeyCode::Char('j') => match app.focus {
            Focus::Targets => app.move_selection(1, flags),
            Focus::Logs => {
                app.log_scroll = app.log_scroll.saturating_sub(1);
            }
        },
        KeyCode::PageUp => match app.focus {
            Focus::Targets => app.page_selection(-1, flags),
            Focus::Logs => app.log_scroll = (app.log_scroll + 10).min(app.logs.len()),
        },
        KeyCode::PageDown => match app.focus {
            Focus::Targets => app.page_selection(1, flags),
            Focus::Logs => app.log_scroll = app.log_scroll.saturating_sub(10),
        },
        KeyCode::Home => match app.focus {
            Focus::Targets => app.select_edge(false, flags),
            Focus::Logs => app.log_scroll = app.logs.len(),
        },
        KeyCode::End => match app.focus {
            Focus::Targets => app.select_edge(true, flags),
            Focus::Logs => app.log_scroll = 0,
        },
        KeyCode::Enter | KeyCode::Char(' ') => match app.focus {
            Focus::Targets => app.toggle_expand_selected(flags),
            Focus::Logs => {}
        },
        KeyCode::Right => match app.focus {
            Focus::Targets => app.set_selected_expansion(true),
            Focus::Logs => {}
        },
        KeyCode::Left => match app.focus {
            Focus::Targets => app.set_selected_expansion(false),
            Focus::Logs => {}
        },
        KeyCode::Char('/') => {
            app.filter_active = true;
        }
        KeyCode::Char('x') => {
            if app.running.is_some() {
                app.request_cancel(now_ms, false);
            } else {
                app.status = "no running execution".to_string();
            }
        }
        KeyCode::Char('b') => app.start_execution("build", flags),
        KeyCode::Char('t') => app.start_execution("test", flags),
        KeyCode::Char('p') => app.start_execution("pack", flags),
        KeyCode::Char('r') => app.start_execution("run", flags),
        KeyCode::Char('c') => app.start_execution("clean", flags),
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
            app.status = format!("force killing {} {}", job.verb, job.selector);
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
        if let Some(key) = job.node_key.clone() {
            app.states.insert(
                key,
                if code == 0 {
                    NodeState::Ok
                } else {
                    NodeState::Failed
                },
            );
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
    let graph = query_data("graph", None, flags).map_err(|error| render_error("graph", &error));
    let mut app = App::from_queries(flags, &list, graph);
    app.ensure_selected_describe(flags);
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
    use polyorch_core::diag::{Diagnostic, PolyError};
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

    fn list_json(targets: &[&str], tasks: &[&str]) -> Value {
        serde_json::json!({"targets": targets, "tasks": tasks, "envs": ["dev"]})
    }

    fn graph_json(nodes: &[(&str, &str, &[&str])], edges: &[(&str, &str)]) -> Value {
        let nodes: Vec<Value> = nodes
            .iter()
            .map(|(kind, id, needs)| serde_json::json!({"kind": kind, "id": id, "needs": needs}))
            .collect();
        let edges: Vec<Value> = edges
            .iter()
            .map(|(from, to)| serde_json::json!({"from": from, "to": to}))
            .collect();
        serde_json::json!({"nodes": nodes, "edges": edges})
    }

    fn app_for(list: Value, graph: Value) -> App {
        App::from_queries(&Flags::default(), &list, Ok(graph))
    }

    fn sample_graph() -> Value {
        graph_json(
            &[
                ("target", "alpha", &[]),
                ("target", "beta", &["target:alpha"]),
            ],
            &[("target:beta", "target:alpha")],
        )
    }

    fn sample_app() -> App {
        app_for(list_json(&["alpha", "beta"], &[]), sample_graph())
    }

    fn workspace_flags(tag: &str, extra: &str) -> Flags {
        use std::time::{SystemTime, UNIX_EPOCH};
        let dir = std::env::temp_dir().join(format!(
            "polyorch-tui-unit-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["alpha.toml", "beta.toml"] {
            std::fs::write(dir.join(name), "[build]\ncommand = [\"/bin/true\"]\n").unwrap();
        }
        let toml = format!(
            r#"[workspace]
name = "unit"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[targets.alpha]
adapter = "process"
manifest = "alpha.toml"

[targets.beta]
adapter = "process"
manifest = "beta.toml"
{extra}
"#
        );
        let manifest = dir.join("polyorch.toml");
        std::fs::write(&manifest, toml).unwrap();
        Flags {
            manifest: Some(manifest.to_string_lossy().into_owned()),
            ..Flags::default()
        }
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn press(app: &mut App, code: KeyCode) -> KeyOutcome {
        handle_key(app, key(code), &Flags::default(), 0)
    }

    fn press_with(app: &mut App, code: KeyCode, flags: &Flags) -> KeyOutcome {
        handle_key(app, key(code), flags, 0)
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
    fn workspace_snapshot_handles_target_task_same_id() {
        let list = list_json(&["same"], &["same"]);
        let graph = graph_json(
            &[("target", "same", &["task:same"]), ("task", "same", &[])],
            &[("target:same", "task:same")],
        );
        let app = app_for(list, graph);
        let target = NodeKey::new(NodeKind::Target, "same");
        let task = NodeKey::new(NodeKind::Task, "same");
        assert_ne!(target, task);
        assert_eq!(target.selector(), "target:same");
        assert_eq!(task.selector(), "task:same");
        assert!(app.model.nodes.contains_key(&target));
        assert!(app.model.nodes.contains_key(&task));
        assert_eq!(
            normalize_reference("task:same", &app.model.nodes),
            Some(task.clone())
        );
        let deps = app.model.dependents(&task);
        assert_eq!(deps.len(), 1);
        assert_eq!(deps[0].source, target);
        assert_eq!(app.model.needs(&target), &["task:same".to_string()]);
        let rows = app.flatten_rows();
        assert!(rows.iter().any(|row| row == &Row::Node(target.clone())));
        assert!(rows.iter().any(|row| row == &Row::Node(task.clone())));
    }

    #[test]
    fn reference_normalization_handles_verb_artifact_diamond_and_dedupe() {
        let list = list_json(&["a", "b", "c", "d"], &["t"]);
        let graph = graph_json(
            &[
                ("target", "a", &[]),
                ("target", "b", &["target:a"]),
                ("target", "c", &["target:a"]),
                ("target", "d", &["target:a#compile", "target:a#link"]),
                ("task", "t", &["artifact:a/out"]),
            ],
            &[
                ("target:b", "target:a"),
                ("target:c", "target:a"),
                ("target:d", "target:a#compile"),
                ("target:d", "target:a#link"),
                ("task:t", "artifact:a/out"),
                ("task:t", "artifact:missing/out"),
            ],
        );
        let app = app_for(list, graph);
        let a = NodeKey::new(NodeKind::Target, "a");
        let d = NodeKey::new(NodeKind::Target, "d");
        let t = NodeKey::new(NodeKind::Task, "t");
        assert_eq!(
            normalize_reference("target:a#compile", &app.model.nodes),
            Some(a.clone())
        );
        assert_eq!(
            normalize_reference("artifact:a/out", &app.model.nodes),
            Some(a.clone())
        );
        assert_eq!(
            normalize_reference("artifact:missing/out", &app.model.nodes),
            None
        );
        assert_eq!(normalize_reference("target:ghost", &app.model.nodes), None);
        let deps = app.model.dependents(&a);
        let sources: Vec<&NodeKey> = deps.iter().map(|dep| &dep.source).collect();
        assert_eq!(
            sources,
            vec![
                &NodeKey::new(NodeKind::Target, "b"),
                &NodeKey::new(NodeKind::Target, "c"),
                &d,
                &t
            ]
        );
        let d_dep = deps.iter().find(|dep| dep.source == d).unwrap();
        assert_eq!(
            d_dep.raw_refs,
            vec!["target:a#compile".to_string(), "target:a#link".to_string()]
        );
        assert_eq!(d_dep.raw, "target:d");
        assert_eq!(app.model.dependents(&d).len(), 0);
    }

    #[test]
    fn outline_flatten_expand_collapse_section_and_group_rules() {
        let list = list_json(&["a", "b"], &["t"]);
        let graph = graph_json(
            &[
                ("target", "a", &[]),
                ("target", "b", &["target:a"]),
                ("task", "t", &[]),
            ],
            &[("target:b", "target:a")],
        );
        let mut app = app_for(list, graph);
        let a = NodeKey::new(NodeKind::Target, "a");
        let b = NodeKey::new(NodeKind::Target, "b");
        let t = NodeKey::new(NodeKind::Task, "t");
        let rows = app.flatten_rows();
        assert!(matches!(
            rows[0],
            Row::Section {
                kind: NodeKind::Target,
                total: 2,
                visible: 2,
                filtered: false
            }
        ));
        assert!(rows.contains(&Row::Node(a.clone())));
        assert!(rows.contains(&Row::Node(b.clone())));
        assert!(rows.contains(&Row::Node(t.clone())));
        assert!(!rows
            .iter()
            .any(|row| matches!(row, Row::ReferenceGroup { .. })));

        app.expanded.insert(b.clone(), true);
        let rows = app.flatten_rows();
        let node_index = rows
            .iter()
            .position(|row| row == &Row::Node(b.clone()))
            .unwrap();
        assert_eq!(
            rows[node_index + 1],
            Row::ReferenceGroup {
                from: b.clone(),
                group: RefGroup::Needs
            }
        );
        assert_eq!(
            rows[node_index + 2],
            Row::Reference {
                from: b.clone(),
                group: RefGroup::Needs,
                raw: "target:a".into(),
                resolved: Some(a.clone())
            }
        );
        assert!(!rows.iter().any(|row| matches!(
            row,
            Row::ReferenceGroup {
                group: RefGroup::UsedBy,
                ..
            }
        )));

        app.expanded.insert(a.clone(), true);
        let rows = app.flatten_rows();
        let a_index = rows
            .iter()
            .position(|row| row == &Row::Node(a.clone()))
            .unwrap();
        assert_eq!(
            rows[a_index + 1],
            Row::ReferenceGroup {
                from: a.clone(),
                group: RefGroup::UsedBy
            }
        );
        assert_eq!(
            rows[a_index + 2],
            Row::Reference {
                from: a.clone(),
                group: RefGroup::UsedBy,
                raw: "target:b".into(),
                resolved: Some(b.clone())
            }
        );

        app.expanded.insert(t.clone(), true);
        let rows = app.flatten_rows();
        let t_index = rows
            .iter()
            .position(|row| row == &Row::Node(t.clone()))
            .unwrap();
        assert!(!rows
            .iter()
            .skip(t_index + 1)
            .any(|row| matches!(row, Row::ReferenceGroup { from, .. } if from == &t)));

        app.section_expanded_set_for_test(NodeKind::Task, false);
        let rows = app.flatten_rows();
        assert!(!rows.iter().any(|row| row == &Row::Node(t.clone())));
        app.section_expanded_set_for_test(NodeKind::Target, false);
        let rows = app.flatten_rows();
        assert!(rows.iter().all(|row| !matches!(row, Row::Node(_))));
    }

    #[test]
    fn outline_filter_preserves_references_and_counts() {
        let list = list_json(&["a", "b"], &["t"]);
        let graph = graph_json(
            &[
                ("target", "a", &[]),
                ("target", "b", &["target:a"]),
                ("task", "t", &[]),
            ],
            &[("target:b", "target:a")],
        );
        let mut app = app_for(list, graph);
        let b = NodeKey::new(NodeKind::Target, "b");
        app.expanded.insert(b.clone(), true);
        app.filter_query = "b".into();
        let rows = app.flatten_rows();
        assert!(rows.contains(&Row::Section {
            kind: NodeKind::Target,
            total: 2,
            visible: 1,
            filtered: true
        }));
        assert!(rows.contains(&Row::Node(b.clone())));
        assert!(!rows.contains(&Row::Node(NodeKey::new(NodeKind::Target, "a"))));
        assert!(rows.contains(&Row::Reference {
            from: b.clone(),
            group: RefGroup::Needs,
            raw: "target:a".into(),
            resolved: Some(NodeKey::new(NodeKind::Target, "a"))
        }));
        assert!(rows.contains(&Row::Section {
            kind: NodeKind::Task,
            total: 1,
            visible: 0,
            filtered: true
        }));
        assert!(rows.contains(&Row::Inert("no matches".into())));

        app.filter_query = "zzz".into();
        let rows = app.flatten_rows();
        assert!(rows.contains(&Row::Section {
            kind: NodeKind::Target,
            total: 2,
            visible: 0,
            filtered: true
        }));
        assert!(rows.contains(&Row::Section {
            kind: NodeKind::Task,
            total: 1,
            visible: 0,
            filtered: true
        }));
        assert_eq!(
            rows.iter()
                .filter(|row| row == &&Row::Inert("no matches".into()))
                .count(),
            2
        );
    }

    #[test]
    fn filter_matches_only_id_selector_kind_not_adapter() {
        let mut app = app_for(
            list_json(&["alpha"], &["build"]),
            graph_json(&[("target", "alpha", &[]), ("task", "build", &[])], &[]),
        );
        let alpha = NodeKey::new(NodeKind::Target, "alpha");
        app.details.insert(
            alpha.clone(),
            Ok(DescribeInfo {
                selector: "target:alpha".into(),
                kind: "target".into(),
                id: "alpha".into(),
                adapter: Some("quirkcraft".into()),
                needs: Some(Vec::new()),
                platforms: Vec::new(),
                platform_set: None,
            }),
        );
        assert!(app.node_matches_filter(&alpha));
        app.filter_query = "quirkcraft".into();
        assert!(!app.node_matches_filter(&alpha));
        app.filter_query = "alpha".into();
        assert!(app.node_matches_filter(&alpha));
        app.filter_query = "TARGET:ALPHA".into();
        assert!(app.node_matches_filter(&alpha));
        app.filter_query = "target".into();
        assert!(app.node_matches_filter(&alpha));
        app.filter_query = "task".into();
        assert!(!app.node_matches_filter(&alpha));
        let build = NodeKey::new(NodeKind::Task, "build");
        assert!(app.node_matches_filter(&build));
        app.filter_query = "alpha".into();
        assert!(!app.node_matches_filter(&build));
    }

    #[test]
    fn outline_reference_jump_and_inert_ref_status() {
        let flags = workspace_flags("jump", "");
        let app = app_for(list_json(&["alpha", "beta"], &[]), sample_graph());
        let mut app = app;
        app.filter_query = "beta".into();
        app.jump_reference("target:alpha", &flags);
        assert!(app.filter_query.is_empty());
        assert_eq!(
            app.selection,
            Selection::Node(NodeKey::new(NodeKind::Target, "alpha"))
        );
        assert!(matches!(
            app.details.get(&NodeKey::new(NodeKind::Target, "alpha")),
            Some(Ok(_))
        ));
        let before = app.selection.clone();
        app.jump_reference("target:ghost", &flags);
        assert_eq!(app.selection, before);
        assert!(app
            .status
            .contains("reference target:ghost is not a workspace node"));
    }

    #[test]
    fn lazy_describe_cache_and_error_event() {
        let flags = workspace_flags("lazy", "");
        let app = app_for(
            list_json(&["alpha", "ghost"], &[]),
            graph_json(&[("target", "alpha", &[]), ("target", "ghost", &[])], &[]),
        );
        let mut app = app;
        let alpha = NodeKey::new(NodeKind::Target, "alpha");
        let ghost = NodeKey::new(NodeKind::Target, "ghost");
        app.ensure_describe(&alpha, &flags);
        assert!(matches!(app.details.get(&alpha), Some(Ok(_))));
        assert_eq!(app.logs.len(), 0);
        app.ensure_describe(&alpha, &flags);
        assert_eq!(app.logs.len(), 0);
        app.ensure_describe(&ghost, &flags);
        assert!(matches!(app.details.get(&ghost), Some(Err(_))));
        assert_eq!(app.logs.len(), 1);
        assert!(
            app.logs.lines[0].starts_with("error describe:"),
            "{:?}",
            app.logs.lines
        );
        app.ensure_describe(&ghost, &flags);
        assert_eq!(app.logs.len(), 1, "cached error must not retry");
        app.details.clear();
        app.ensure_describe(&ghost, &flags);
        assert_eq!(app.logs.len(), 2, "cleared cache retries");
    }

    #[test]
    fn graph_load_failure_keeps_tui_usable_and_logs_error() {
        let list = list_json(&["alpha"], &["build"]);
        let app = App::from_queries(
            &Flags::default(),
            &list,
            Err("error graph: POLYCH_TEST: bad \x1b[31m".to_string()),
        );
        assert_eq!(app.target_count(), 1);
        assert_eq!(app.task_count(), 1);
        assert_eq!(app.logs.len(), 1);
        assert!(!app.logs.lines[0].contains('\x1b'));
        assert!(app.logs.lines[0].contains("\\x1b[31m"));
        assert!(app.status.contains("error graph:"));
        assert!(app
            .model
            .nodes
            .contains_key(&NodeKey::new(NodeKind::Target, "alpha")));
        assert_eq!(
            app.flatten_rows()
                .iter()
                .filter(|row| matches!(row, Row::Node(_)))
                .count(),
            2
        );
        let backend = ratatui::backend::TestBackend::new(80, 20);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
    }

    #[test]
    fn describe_error_marks_unknown_adapter_and_sanitizes_event() {
        let error = PolyError::validation(Diagnostic::error(
            "POLYCH_TEST_DESCRIBE",
            "bad \x1b[31m adapter",
        ));
        let line = render_error("describe", &error);
        assert!(!line.contains('\x1b'), "{line:?}");
        let key = NodeKey::new(NodeKind::Target, "demo");
        let mut nodes = HashMap::new();
        nodes.insert(
            key.clone(),
            NodeInfo {
                needs_raw: vec!["target:alpha".into()],
            },
        );
        let model = WorkspaceModel {
            target_ids: vec!["demo".into()],
            task_ids: Vec::new(),
            env_count: 0,
            nodes,
            dependents_direct: HashMap::new(),
        };
        let details = detail_lines_for_node(&key, Some(&Err(line)), &model);
        assert!(details.contains(&"selector: target:demo".to_string()));
        assert!(details.contains(&"kind: target".to_string()));
        assert!(details.contains(&"adapter: ?".to_string()));
        assert!(details.contains(&"needs: target:alpha".to_string()));
        assert!(details.contains(&"dependents: -".to_string()));
        assert!(details.contains(&"platforms: -".to_string()));
        assert!(details.contains(&"platformSet: -".to_string()));
    }

    #[test]
    fn detail_lines_render_all_fields_with_dashes_for_absent() {
        let list = list_json(&["demo"], &["secret"]);
        let graph = graph_json(
            &[
                ("target", "demo", &["task:secret", "target:alpha"]),
                ("task", "secret", &[]),
            ],
            &[("task:secret", "target:demo")],
        );
        let app = app_for(list, graph);
        let key = NodeKey::new(NodeKind::Target, "demo");
        let info = DescribeInfo {
            selector: "target:demo".into(),
            kind: "target".into(),
            id: "demo".into(),
            adapter: Some("process".into()),
            needs: Some(vec!["task:secret".into(), "target:alpha".into()]),
            platforms: Vec::new(),
            platform_set: None,
        };
        let lines = detail_lines_for_node(&key, Some(&Ok(info)), &app.model);
        assert_eq!(
            lines,
            vec![
                "selector: target:demo",
                "kind: target",
                "adapter: process",
                "needs: task:secret, target:alpha",
                "dependents: task:secret",
                "platforms: -",
                "platformSet: -"
            ]
        );
        let task_key = NodeKey::new(NodeKind::Task, "secret");
        let task_info = DescribeInfo {
            selector: "task:secret".into(),
            kind: "task".into(),
            id: "secret".into(),
            adapter: None,
            needs: Some(vec!["target:demo".into()]),
            platforms: Vec::new(),
            platform_set: None,
        };
        let task_lines = detail_lines_for_node(&task_key, Some(&Ok(task_info)), &app.model);
        assert_eq!(
            task_lines,
            vec![
                "selector: task:secret",
                "kind: task",
                "adapter: -",
                "needs: target:demo",
                "dependents: -",
                "platforms: -",
                "platformSet: -"
            ]
        );
    }

    #[test]
    fn task_execution_request_and_disabled_target_verbs() {
        let flags = workspace_flags(
            "task-exec",
            r#"
[tasks.demo]
kind = "exec"
command = ["/bin/true"]
outputs = ["out.txt"]
env_binding = "dev"
exec_binding = "host"
"#,
        );
        let app = app_for(
            list_json(&["alpha"], &["demo"]),
            graph_json(&[("target", "alpha", &[]), ("task", "demo", &[])], &[]),
        );
        let mut app = app;
        let task = NodeKey::new(NodeKind::Task, "demo");
        app.set_selection(Selection::Node(task.clone()), &flags);
        for verb in ["build", "test", "pack", "clean"] {
            assert_eq!(
                app.exec_plan_for_selection(verb).unwrap_err(),
                "task supports run only (r)"
            );
        }
        let plan = app.exec_plan_for_selection("run").unwrap();
        assert_eq!(plan.verb, "run");
        assert_eq!(plan.selector, "task:demo");
        assert_eq!(plan.node, task);
        app.start_execution("build", &flags);
        assert!(app.running.is_none());
        assert_eq!(app.status, "task supports run only (r)");
        app.set_selection(Selection::Section(NodeKind::Target), &flags);
        assert_eq!(
            app.exec_plan_for_selection("build").unwrap_err(),
            "no target selected"
        );
        assert_eq!(
            app.exec_plan_for_selection("run").unwrap_err(),
            "no target or task selected"
        );
        app.set_selection(
            Selection::Reference {
                from: NodeKey::new(NodeKind::Target, "alpha"),
                group: RefGroup::Needs,
                raw: "target:demo".into(),
            },
            &flags,
        );
        assert_eq!(
            app.exec_plan_for_selection("build").unwrap_err(),
            "reference row not executable (Enter jumps)"
        );
    }

    #[test]
    fn refresh_preserves_selection_states_logs_filter_expansion() {
        let flags = workspace_flags("refresh-preserve", "");
        let app = app_for(list_json(&["alpha", "beta"], &[]), sample_graph());
        let mut app = app;
        let alpha = NodeKey::new(NodeKind::Target, "alpha");
        let beta = NodeKey::new(NodeKind::Target, "beta");
        app.states.insert(alpha.clone(), NodeState::Ok);
        app.states.insert(beta.clone(), NodeState::Failed);
        app.logs.push("old log".into());
        app.filter_query = "beta".into();
        app.expanded.insert(beta.clone(), true);
        app.set_selection(Selection::Node(beta.clone()), &flags);
        app.status.clear();
        let list = list_json(&["alpha", "beta", "gamma"], &["build"]);
        let graph = graph_json(
            &[
                ("target", "alpha", &[]),
                ("target", "beta", &["target:alpha"]),
                ("target", "gamma", &[]),
                ("task", "build", &[]),
            ],
            &[("target:beta", "target:alpha")],
        );
        app.refresh_from_queries(Ok(list), Ok(graph), &flags);
        assert_eq!(app.selection, Selection::Node(beta.clone()));
        assert_eq!(app.states.get(&alpha), Some(&NodeState::Ok));
        assert_eq!(app.states.get(&beta), Some(&NodeState::Failed));
        assert!(app.logs.lines.contains(&"old log".to_string()));
        assert_eq!(app.filter_query, "beta");
        assert!(app.node_expanded(&beta));
        assert!(app
            .model
            .nodes
            .contains_key(&NodeKey::new(NodeKind::Target, "gamma")));
        assert_eq!(app.status, "refreshed");
    }

    #[test]
    fn refresh_refuses_while_running() {
        let (tx, rx) = mpsc::sync_channel::<UiEvent>(4);
        let _ = tx;
        let mut app = sample_app();
        let beta = NodeKey::new(NodeKind::Target, "beta");
        app.running = Some(RunningJob {
            verb: "build",
            selector: "target:beta".into(),
            node_key: Some(beta),
            rx,
            cancel: CancelState::default(),
            retry_signal: None,
            handle: None,
        });
        app.status.clear();
        let list = list_json(&["gamma"], &[]);
        let graph = graph_json(&[("target", "gamma", &[])], &[]);
        app.refresh_from_queries(Ok(list), Ok(graph), &Flags::default());
        assert_eq!(app.status, "execution already running");
        assert!(app
            .model
            .nodes
            .contains_key(&NodeKey::new(NodeKind::Target, "alpha")));
        assert!(!app
            .model
            .nodes
            .contains_key(&NodeKey::new(NodeKind::Target, "gamma")));
    }

    #[test]
    fn refresh_keeps_old_model_on_graph_error() {
        let mut app = sample_app();
        app.status.clear();
        let list = list_json(&["gamma"], &[]);
        app.refresh_from_queries(
            Ok(list),
            Err("error graph: POLYCH_TEST: boom \x1b[31m".into()),
            &Flags::default(),
        );
        assert!(app
            .model
            .nodes
            .contains_key(&NodeKey::new(NodeKind::Target, "alpha")));
        assert!(!app
            .model
            .nodes
            .contains_key(&NodeKey::new(NodeKind::Target, "gamma")));
        assert!(app.status.contains("error graph:"));
        assert!(!app.status.contains('\x1b'));
        assert_eq!(app.logs.len(), 1);
        assert!(app.logs.lines[0].contains("error graph:"));
    }

    #[test]
    fn node_state_updates_by_key_when_filtered() {
        let (tx, rx) = mpsc::sync_channel::<UiEvent>(8);
        let mut app = sample_app();
        let beta = NodeKey::new(NodeKind::Target, "beta");
        app.filter_query = "alpha".into();
        app.states.insert(beta.clone(), NodeState::Running);
        app.running = Some(RunningJob {
            verb: "build",
            selector: "target:beta".into(),
            node_key: Some(beta.clone()),
            rx,
            cancel: CancelState::default(),
            retry_signal: None,
            handle: None,
        });
        tx.send(UiEvent::Done {
            verb: "build",
            selector: "target:beta".into(),
            code: 0,
        })
        .unwrap();
        assert_eq!(service_running(&mut app, 0), None);
        assert_eq!(app.states.get(&beta), Some(&NodeState::Ok));
        assert_eq!(app.status, "build target:beta exited 0");
        let rows = app.flatten_rows();
        assert!(!rows.contains(&Row::Node(beta)));
    }

    #[test]
    fn task_run_uses_external_engine_cancel_reap() {
        let flags = workspace_flags(
            "task-run",
            r#"
[tasks.demo]
kind = "exec"
command = ["/bin/true"]
outputs = ["out.txt"]
env_binding = "dev"
exec_binding = "host"
"#,
        );
        let app = app_for(
            list_json(&["alpha"], &["demo"]),
            graph_json(&[("target", "alpha", &[]), ("task", "demo", &[])], &[]),
        );
        let mut app = app;
        let task = NodeKey::new(NodeKind::Task, "demo");
        app.set_selection(Selection::Node(task.clone()), &flags);
        let mut exec_flags = flags.clone();
        exec_flags.dry_run = true;
        app.start_execution("run", &exec_flags);
        let job = app.running.as_ref().expect("task run job");
        assert_eq!(job.verb, "run");
        assert_eq!(job.selector, "task:demo");
        assert_eq!(job.node_key, Some(task.clone()));
        assert_eq!(app.states.get(&task), Some(&NodeState::Running));
        let started = std::time::Instant::now();
        while app.running.is_some() && started.elapsed() < std::time::Duration::from_secs(5) {
            let now = started.elapsed().as_millis() as u64;
            service_running(&mut app, now);
            if app.running.is_some() {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        assert!(app.running.is_none(), "worker did not finish");
        assert_eq!(app.states.get(&task), Some(&NodeState::Failed));
        assert!(
            app.status.contains("run task:demo exited"),
            "{}",
            app.status
        );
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
        let flags = workspace_flags("nav", "");
        let mut app = app_for(list_json(&["alpha", "beta"], &[]), sample_graph());
        assert_eq!(
            app.selection,
            Selection::Node(NodeKey::new(NodeKind::Target, "alpha"))
        );
        press_with(&mut app, KeyCode::Char('j'), &flags);
        assert_eq!(
            app.selection,
            Selection::Node(NodeKey::new(NodeKind::Target, "beta"))
        );
        press_with(&mut app, KeyCode::Down, &flags);
        assert_eq!(app.selection, Selection::Section(NodeKind::Task));
        press_with(&mut app, KeyCode::Char('k'), &flags);
        assert_eq!(
            app.selection,
            Selection::Node(NodeKey::new(NodeKind::Target, "beta"))
        );
        press_with(&mut app, KeyCode::Up, &flags);
        assert_eq!(
            app.selection,
            Selection::Node(NodeKey::new(NodeKind::Target, "alpha"))
        );
        assert_eq!(app.focus, Focus::Targets);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, Focus::Logs);
        press(&mut app, KeyCode::BackTab);
        assert_eq!(app.focus, Focus::Targets);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, Focus::Logs);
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
        let mut app = app_for(list_json(&[], &[]), graph_json(&[], &[]));
        assert_eq!(app.selection, Selection::Section(NodeKind::Target));
        press(&mut app, KeyCode::Char('j'));
        press(&mut app, KeyCode::Char('k'));
        press(&mut app, KeyCode::Char('b'));
        assert_eq!(app.status, "no target selected");
        press(&mut app, KeyCode::Char('r'));
        assert_eq!(app.status, "no target or task selected");
    }

    #[test]
    fn draw_renders_shell_and_help_without_panicking_at_small_sizes() {
        for (width, height) in [(40, 10), (1, 1)] {
            let app = sample_app();
            let backend = ratatui::backend::TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &app)).unwrap();
            if width >= 40 {
                let text = buffer_text(&terminal);
                assert!(text.contains("PolyOrch TUI"), "{text}");
                assert!(text.contains("targets: 2"), "{text}");
            }
        }
        let mut app = sample_app();
        app.help_open = true;
        let backend = ratatui::backend::TestBackend::new(40, 10);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let text = buffer_text(&terminal);
        assert!(text.contains("Keybindings"), "{text}");
    }

    #[test]
    fn draw_renders_empty_targets_and_events_state() {
        let app = app_for(list_json(&[], &[]), graph_json(&[], &[]));
        let backend = ratatui::backend::TestBackend::new(80, 20);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let text = buffer_text(&terminal);
        assert!(text.contains("Targets (0)"), "{text}");
        assert!(text.contains("Tasks (0)"), "{text}");
        assert!(text.contains("no targets"), "{text}");
        assert!(text.contains("no events yet"), "{text}");
        assert!(text.contains("no node selected"), "{text}");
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
        let mut app = sample_app();
        let alpha = NodeKey::new(NodeKind::Target, "alpha");
        app.states.insert(alpha.clone(), NodeState::Running);
        app.running = Some(RunningJob {
            verb: "build",
            selector: "target:alpha".into(),
            node_key: Some(alpha.clone()),
            rx,
            cancel: CancelState::default(),
            retry_signal: None,
            handle: None,
        });
        assert_eq!(service_running(&mut app, 0), None);
        assert_eq!(app.logs.len(), MAX_DRAIN_PER_TICK);
        assert!(app.running.is_some());
        assert_eq!(app.states.get(&alpha), Some(&NodeState::Running));
        assert_eq!(service_running(&mut app, 0), None);
        assert!(app.running.is_none());
        assert_eq!(app.logs.len(), 301);
        assert_eq!(app.states.get(&alpha), Some(&NodeState::Ok));
        assert_eq!(app.status, "build target:alpha exited 0");
        assert_eq!(app.logs.lines.back().unwrap(), &app.status);
    }

    #[test]
    fn service_running_exits_on_pending_quit_after_done() {
        let (tx, rx) = mpsc::sync_channel::<UiEvent>(8);
        let mut app = sample_app();
        let alpha = NodeKey::new(NodeKind::Target, "alpha");
        app.running = Some(RunningJob {
            verb: "build",
            selector: "target:alpha".into(),
            node_key: Some(alpha.clone()),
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
        assert_eq!(app.states.get(&alpha), Some(&NodeState::Failed));
    }
}
