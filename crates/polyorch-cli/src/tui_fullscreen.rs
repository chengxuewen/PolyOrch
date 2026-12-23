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
use ratatui::crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};
use ratatui::crossterm::terminal::{disable_raw_mode, enable_raw_mode};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::{Frame, Terminal};
use serde_json::Value;
use unicode_width::UnicodeWidthChar;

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
    Env,
    Deps,
    Exec,
}

impl NodeKind {
    fn prefix(self) -> &'static str {
        match self {
            NodeKind::Target => "target",
            NodeKind::Task => "task",
            NodeKind::Env => "env",
            NodeKind::Deps => "deps",
            NodeKind::Exec => "exec",
        }
    }

    fn title(self) -> &'static str {
        match self {
            NodeKind::Target => "Targets",
            NodeKind::Task => "Tasks",
            NodeKind::Env => "Environments",
            NodeKind::Deps => "Dependencies",
            NodeKind::Exec => "Execution",
        }
    }

    fn is_config(self) -> bool {
        matches!(self, NodeKind::Env | NodeKind::Deps | NodeKind::Exec)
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
struct TargetMeta {
    status: Option<String>,
    hint: Option<String>,
    tool: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct WorkspaceModel {
    target_ids: Vec<String>,
    task_ids: Vec<String>,
    env_ids: Vec<String>,
    deps_ids: Vec<String>,
    exec_ids: Vec<String>,
    env_count: usize,
    nodes: HashMap<NodeKey, NodeInfo>,
    dependents_direct: HashMap<NodeKey, Vec<DependentRef>>,
    config_meta: HashMap<NodeKey, Value>,
    target_meta: HashMap<String, TargetMeta>,
    active_env_ids: Vec<String>,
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
    fn build_with_doctor(
        list: &Value,
        graph: Result<Value, String>,
        doctor: Result<Value, String>,
    ) -> (Self, Option<String>) {
        let target_ids = value_ids(list.get("targets"));
        let task_ids = value_ids(list.get("tasks"));
        let env_ids = value_ids(list.get("envs"));
        let deps_ids = value_ids(list.get("deps"));
        let exec_ids = value_ids(list.get("exec"));
        let env_count = env_ids.len();
        let mut model = Self {
            target_ids: target_ids.clone(),
            task_ids: task_ids.clone(),
            env_ids: env_ids.clone(),
            deps_ids: deps_ids.clone(),
            exec_ids: exec_ids.clone(),
            env_count,
            nodes: HashMap::new(),
            dependents_direct: HashMap::new(),
            config_meta: HashMap::new(),
            target_meta: HashMap::new(),
            active_env_ids: Vec::new(),
        };
        for id in target_ids {
            let key = NodeKey::new(NodeKind::Target, id);
            model.nodes.insert(
                key,
                NodeInfo {
                    needs_raw: Vec::new(),
                },
            );
        }
        for id in task_ids {
            let key = NodeKey::new(NodeKind::Task, id);
            model.nodes.insert(
                key,
                NodeInfo {
                    needs_raw: Vec::new(),
                },
            );
        }
        for (kind, ids) in [
            (NodeKind::Env, env_ids),
            (NodeKind::Deps, deps_ids),
            (NodeKind::Exec, exec_ids),
        ] {
            for id in ids {
                model.nodes.insert(
                    NodeKey::new(kind, id),
                    NodeInfo {
                        needs_raw: Vec::new(),
                    },
                );
            }
        }
        let mut error = None;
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
            }
            Err(graph_error) => error = Some(graph_error),
        }
        match doctor {
            Ok(data) => {
                if let Some(checks) = data.get("checks").and_then(Value::as_array) {
                    for check in checks {
                        let Some(name) = check.get("name").and_then(Value::as_str) else {
                            continue;
                        };
                        if let Some(id) = name.strip_prefix("env:") {
                            let key = NodeKey::new(NodeKind::Env, id);
                            if check.get("active").and_then(Value::as_bool) == Some(true) {
                                model.active_env_ids.push(id.to_string());
                            }
                            model.config_meta.insert(key, check.clone());
                        } else if let Some(id) = name.strip_prefix("deps:") {
                            model
                                .config_meta
                                .insert(NodeKey::new(NodeKind::Deps, id), check.clone());
                        } else if let Some(id) = name.strip_prefix("exec:") {
                            model
                                .config_meta
                                .insert(NodeKey::new(NodeKind::Exec, id), check.clone());
                        } else if let Some(id) = name.strip_prefix("target:") {
                            let field = |key: &str| {
                                check.get(key).and_then(Value::as_str).map(str::to_string)
                            };
                            model.target_meta.insert(
                                id.to_string(),
                                TargetMeta {
                                    status: field("status"),
                                    hint: field("hint"),
                                    tool: field("tool"),
                                },
                            );
                        }
                    }
                }
                model.active_env_ids.sort();
                model.active_env_ids.dedup();
            }
            Err(doctor_error) => {
                if error.is_none() {
                    error = Some(doctor_error);
                }
            }
        }
        (model, error)
    }

    fn ids(&self, kind: NodeKind) -> &[String] {
        match kind {
            NodeKind::Target => &self.target_ids,
            NodeKind::Task => &self.task_ids,
            NodeKind::Env => &self.env_ids,
            NodeKind::Deps => &self.deps_ids,
            NodeKind::Exec => &self.exec_ids,
        }
    }

    fn binding_provider(&self, kind: NodeKind, id: &str) -> String {
        self.config_meta
            .get(&NodeKey::new(kind, id))
            .and_then(|meta| meta.get("provider"))
            .and_then(Value::as_str)
            .map(sanitize_or_dash)
            .unwrap_or_else(|| "-".to_string())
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
    defaulted: HashSet<String>,
    env: Option<String>,
    exec: Option<String>,
    deps: Option<String>,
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
            defaulted: data
                .get("defaulted")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
            env: data.get("env").and_then(Value::as_str).map(str::to_string),
            exec: data.get("exec").and_then(Value::as_str).map(str::to_string),
            deps: data.get("deps").and_then(Value::as_str).map(str::to_string),
        }
    }

    fn is_default(&self, field: &str) -> bool {
        self.defaulted.contains(field)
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

fn config_detail_lines(key: &NodeKey, model: &WorkspaceModel) -> Vec<String> {
    let check = model.config_meta.get(key);
    let field = |name: &str| -> String {
        check
            .and_then(|value| value.get(name))
            .and_then(Value::as_str)
            .map(sanitize_or_dash)
            .unwrap_or_else(|| "-".to_string())
    };
    let active = check
        .and_then(|value| value.get("active"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let active_text = if active {
        "true [active]".to_string()
    } else {
        "false".to_string()
    };
    match key.kind {
        NodeKind::Env => vec![
            format!("selector: {}", sanitize_or_dash(&key.selector())),
            "kind: env".to_string(),
            format!("status: {}", field("status")),
            format!("provider: {}", field("provider")),
            format!("manifest: {}", field("manifest")),
            format!("lockfile: {}", field("lockfile")),
            format!("environment: {}", field("environment")),
            format!("prefix: {}", field("prefix")),
            format!("active: {active_text}"),
            format!("hint: {}", field("hint")),
        ],
        NodeKind::Deps => vec![
            format!("selector: {}", sanitize_or_dash(&key.selector())),
            "kind: deps".to_string(),
            format!("status: {}", field("status")),
            format!("provider: {}", field("provider")),
            format!("manifest: {}", field("manifest")),
            format!("lockfile: {}", field("lockfile")),
            format!("profile: {}", field("profile")),
            format!("triplet: {}", field("triplet")),
            format!("active: {active_text}"),
            format!("hint: {}", field("hint")),
        ],
        NodeKind::Exec => vec![
            format!("selector: {}", sanitize_or_dash(&key.selector())),
            "kind: exec".to_string(),
            format!("status: {}", field("status")),
            format!("provider: {}", field("provider")),
            format!("active: {active_text}"),
            format!("hint: {}", field("hint")),
        ],
        _ => Vec::new(),
    }
}

fn binding_line(
    model: &WorkspaceModel,
    kind: NodeKind,
    id: Option<&str>,
    label: &str,
    defaulted: bool,
) -> String {
    let Some(id) = id else {
        return format!("{label}: -");
    };
    let provider = model.binding_provider(kind, id);
    if defaulted {
        format!("{label}: {id} ({provider}) (default)")
    } else {
        format!("{label}: {id} ({provider})")
    }
}

fn tool_detail_lines(key: &NodeKey, model: &WorkspaceModel) -> Vec<String> {
    if key.kind != NodeKind::Target {
        return vec!["tool: -".to_string(), "tool hint: -".to_string()];
    }
    let Some(meta) = model.target_meta.get(&key.id) else {
        return vec!["tool: -".to_string(), "tool hint: -".to_string()];
    };
    let tool = meta
        .tool
        .as_deref()
        .map(sanitize_or_dash)
        .unwrap_or_else(|| "-".to_string());
    let status = meta
        .status
        .as_deref()
        .map(sanitize_or_dash)
        .unwrap_or_else(|| "-".to_string());
    let hint = meta
        .hint
        .as_deref()
        .map(sanitize_or_dash)
        .unwrap_or_else(|| "-".to_string());
    vec![
        if tool == "-" {
            "tool: -".to_string()
        } else {
            format!("tool: {tool} {status}")
        },
        format!("tool hint: {hint}"),
    ]
}

fn detail_lines_for_node(
    key: &NodeKey,
    described: Option<&Result<DescribeInfo, String>>,
    model: &WorkspaceModel,
) -> Vec<String> {
    if key.kind.is_config() {
        return config_detail_lines(key, model);
    }
    match described {
        Some(Ok(info)) => {
            let needs = info
                .needs
                .as_deref()
                .filter(|items| !items.is_empty())
                .unwrap_or_else(|| model.needs(key));
            let mut lines = vec![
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
                    } else if info.is_default("platforms") {
                        format!("{} (default)", join_ids(&info.platforms))
                    } else {
                        join_ids(&info.platforms)
                    }
                ),
                format!("platformSet: {}", {
                    let value = info
                        .platform_set
                        .as_deref()
                        .map(sanitize_or_dash)
                        .unwrap_or_else(|| "-".to_string());
                    if info.is_default("platformSet") && value != "-" {
                        format!("{value} (default)")
                    } else {
                        value
                    }
                }),
                binding_line(
                    model,
                    NodeKind::Env,
                    info.env.as_deref(),
                    "env",
                    info.is_default("env"),
                ),
                binding_line(
                    model,
                    NodeKind::Exec,
                    info.exec.as_deref(),
                    "exec",
                    info.is_default("exec"),
                ),
                binding_line(
                    model,
                    NodeKind::Deps,
                    info.deps.as_deref(),
                    "deps",
                    info.is_default("deps"),
                ),
            ];
            lines.extend(tool_detail_lines(key, model));
            lines
        }
        Some(Err(_)) => {
            let mut lines = vec![
                format!("selector: {}", sanitize_or_dash(&key.selector())),
                format!("kind: {}", key.kind.prefix()),
                "adapter: ?".to_string(),
                format!("needs: {}", join_ids(model.needs(key))),
                format!("dependents: {}", dependents_text(model, key)),
                "platforms: -".to_string(),
                "platformSet: -".to_string(),
                "env: -".to_string(),
                "exec: -".to_string(),
                "deps: -".to_string(),
            ];
            lines.extend(tool_detail_lines(key, model));
            lines
        }
        None => {
            let mut lines = vec![
                format!("selector: {}", sanitize_or_dash(&key.selector())),
                format!("kind: {}", key.kind.prefix()),
                "adapter: -".to_string(),
                format!("needs: {}", join_ids(model.needs(key))),
                format!("dependents: {}", dependents_text(model, key)),
                "platforms: -".to_string(),
                "platformSet: -".to_string(),
                "env: -".to_string(),
                "exec: -".to_string(),
                "deps: -".to_string(),
            ];
            lines.extend(tool_detail_lines(key, model));
            lines
        }
    }
}

const MAX_LOG_LINES: usize = 5000;
const MAX_LOG_BYTES: usize = 8 * 1024 * 1024;

fn render_wrapped_row(slice: &str) -> String {
    slice
        .chars()
        .map(|ch| if ch == '\t' { ' ' } else { ch })
        .collect()
}

fn for_each_wrapped_row(
    text: &str,
    width: usize,
    wrap: bool,
    mut emit: impl FnMut(usize, usize, usize) -> bool,
) -> usize {
    if !wrap || text.is_empty() {
        emit(0, 0, text.len());
        return 1;
    }
    let width = width.max(1);
    let mut row_index = 0usize;
    let mut started = false;
    let mut chunk_start = 0usize;
    let mut chunk_width = 0usize;
    let mut iter = text.char_indices().peekable();
    while let Some((idx, ch)) = iter.next() {
        let next_idx = iter.peek().map(|(offset, _)| *offset).unwrap_or(text.len());
        let glyph_width = char_display_width(ch);
        if glyph_width == 0 {
            if !started {
                started = true;
                chunk_start = idx;
                chunk_width = 0;
            }
            continue;
        }
        if glyph_width > width {
            if started {
                if !emit(row_index, chunk_start, idx) {
                    return row_index + 1;
                }
                row_index += 1;
                started = false;
                chunk_width = 0;
            }
            if !emit(row_index, idx, next_idx) {
                return row_index + 1;
            }
            row_index += 1;
            continue;
        }
        if started && chunk_width > 0 && chunk_width + glyph_width > width {
            if !emit(row_index, chunk_start, idx) {
                return row_index + 1;
            }
            row_index += 1;
            started = false;
            chunk_width = 0;
        }
        if !started {
            started = true;
            chunk_start = idx;
            chunk_width = 0;
        }
        chunk_width += glyph_width;
    }
    if started {
        if !emit(row_index, chunk_start, text.len()) {
            return row_index + 1;
        }
        row_index += 1;
    }
    row_index.max(1)
}

fn wrap_line_display(text: &str, width: usize, wrap: bool) -> Vec<String> {
    if !wrap {
        return vec![render_wrapped_row(text)];
    }
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut rows = Vec::new();
    for_each_wrapped_row(text, width, true, |_, start, end| {
        rows.push(render_wrapped_row(&text[start..end]));
        true
    });
    rows
}

fn wrap_line_row_count(text: &str, width: usize, wrap: bool) -> usize {
    if !wrap {
        return 1;
    }
    if text.is_empty() {
        return 1;
    }
    for_each_wrapped_row(text, width, true, |_, _, _| true)
}

fn render_wrapped_slice(
    text: &str,
    width: usize,
    wrap: bool,
    start_row: usize,
    limit: usize,
) -> Vec<String> {
    if limit == 0 {
        return Vec::new();
    }
    if !wrap {
        return if start_row == 0 {
            vec![render_wrapped_row(text)]
        } else {
            Vec::new()
        };
    }
    if text.is_empty() {
        return if start_row == 0 {
            vec![String::new()]
        } else {
            Vec::new()
        };
    }
    let end_row = start_row.saturating_add(limit);
    let mut rows = Vec::new();
    for_each_wrapped_row(text, width, true, |row_index, start, end| {
        if row_index >= start_row && row_index < end_row {
            rows.push(render_wrapped_row(&text[start..end]));
        }
        row_index + 1 < end_row
    });
    rows
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LogAnchor {
    line_id: u64,
    row_in_line: usize,
}

#[derive(Clone, Debug)]
struct LogEntry {
    id: u64,
    text: String,
    kind: LogKind,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
struct LogRow {
    line_id: u64,
    row_in_line: usize,
    text: String,
    kind: LogKind,
}

#[derive(Clone, Debug, Default)]
struct LogLayout {
    generation: u64,
    width: usize,
    wrap: bool,
    line_rows: VecDeque<usize>,
    total_rows: usize,
}

#[derive(Debug, Default)]
struct LogBuffer {
    entries: VecDeque<LogEntry>,
    bytes: usize,
    next_id: u64,
    layout: LogLayout,
    wrap_counter: usize,
}

impl LogBuffer {
    fn push(&mut self, line: String) {
        self.next_id += 1;
        let id = self.next_id;
        let kind = classify_log_kind(&line);
        self.bytes = self.bytes.saturating_add(line.len());
        if self.layout.width > 0 {
            let count = wrap_line_row_count(&line, self.layout.width, self.layout.wrap);
            self.layout.line_rows.push_back(count);
            self.layout.total_rows += count;
        }
        self.entries.push_back(LogEntry {
            id,
            text: line,
            kind,
        });
        while self.entries.len() > MAX_LOG_LINES || self.bytes > MAX_LOG_BYTES {
            let Some(removed) = self.entries.pop_front() else {
                break;
            };
            self.bytes = self.bytes.saturating_sub(removed.text.len());
            if self.layout.width > 0 {
                if let Some(count) = self.layout.line_rows.pop_front() {
                    self.layout.total_rows = self.layout.total_rows.saturating_sub(count);
                }
            }
        }
    }

    fn len(&self) -> usize {
        self.entries.len()
    }

    fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn ensure_layout(&mut self, width: usize, wrap: bool) {
        let width = width.max(1);
        if self.layout.width == width
            && self.layout.wrap == wrap
            && self.layout.line_rows.len() == self.entries.len()
        {
            return;
        }
        self.layout.width = width;
        self.layout.wrap = wrap;
        self.layout.line_rows.clear();
        self.layout.total_rows = 0;
        for entry in &self.entries {
            let count = wrap_line_row_count(&entry.text, width, wrap);
            self.layout.line_rows.push_back(count);
            self.layout.total_rows += count;
        }
        self.layout.generation = self.layout.generation.saturating_add(1);
        self.wrap_counter += 1;
    }

    fn total_rows(&self) -> usize {
        self.layout.total_rows
    }

    fn anchor_at_row(&self, row_index: usize) -> Option<LogAnchor> {
        if self.entries.is_empty() || self.layout.width == 0 {
            return None;
        }
        let mut remaining = row_index.min(self.layout.total_rows.saturating_sub(1));
        for (entry, count) in self.entries.iter().zip(self.layout.line_rows.iter()) {
            if remaining < *count {
                return Some(LogAnchor {
                    line_id: entry.id,
                    row_in_line: remaining,
                });
            }
            remaining -= *count;
        }
        None
    }

    fn row_index_for_anchor(&self, anchor: LogAnchor) -> usize {
        if self.entries.is_empty() || self.layout.width == 0 {
            return 0;
        }
        let mut offset = 0usize;
        for (entry, count) in self.entries.iter().zip(self.layout.line_rows.iter()) {
            if entry.id == anchor.line_id {
                return offset + anchor.row_in_line.min(count.saturating_sub(1));
            }
            if entry.id > anchor.line_id {
                return 0;
            }
            offset += *count;
        }
        0
    }

    fn visible_rows(&self, start_row: usize, height: usize) -> Vec<LogRow> {
        if height == 0 || self.entries.is_empty() || self.layout.width == 0 {
            return Vec::new();
        }
        let total = self.layout.total_rows;
        if total == 0 {
            return Vec::new();
        }
        let mut skip = start_row.min(total.saturating_sub(1));
        let mut rows = Vec::new();
        for (entry, count) in self.entries.iter().zip(self.layout.line_rows.iter()) {
            if skip >= *count {
                skip -= *count;
                continue;
            }
            let local_start = skip;
            skip = 0;
            let take = height.saturating_sub(rows.len()).min(count - local_start);
            let texts = render_wrapped_slice(
                &entry.text,
                self.layout.width,
                self.layout.wrap,
                local_start,
                take,
            );
            for (offset, text) in texts.into_iter().enumerate() {
                rows.push(LogRow {
                    line_id: entry.id,
                    row_in_line: local_start + offset,
                    text,
                    kind: entry.kind,
                });
                if rows.len() >= height {
                    return rows;
                }
            }
        }
        rows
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LayoutMode {
    Wide,
    Compact,
    Stacked,
    Single,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LayoutAreas {
    header: Rect,
    body: Rect,
    footer_status: Option<Rect>,
    footer_hints: Option<Rect>,
    panes: [Rect; 3],
    inner: [Rect; 3],
    mode: LayoutMode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PopupGeom {
    outer: Rect,
    inner: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StatusKind {
    Info,
    Success,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LogKind {
    Error,
    Stderr,
    Success,
    Log,
    Default,
}

fn classify_log_kind(text: &str) -> LogKind {
    if text.starts_with("error ")
        || text.starts_with("diagnostic ")
        || text.contains(" failed ")
        || text.contains("failed exit=")
    {
        LogKind::Error
    } else if text.starts_with("stderr:") {
        LogKind::Stderr
    } else if text.contains("run success")
        || text.contains(" success ")
        || text.contains(" exited 0")
    {
        LogKind::Success
    } else if text.starts_with("log ") {
        LogKind::Log
    } else {
        LogKind::Default
    }
}

fn char_display_width(ch: char) -> usize {
    if ch == '\t' {
        1
    } else {
        UnicodeWidthChar::width(ch).unwrap_or(0)
    }
}

fn display_width(text: &str) -> usize {
    text.chars().map(char_display_width).sum()
}

fn pane_inner(outer: Rect) -> Rect {
    if outer.width < 2 || outer.height < 2 {
        Rect::ZERO
    } else {
        Rect::new(outer.x + 1, outer.y + 1, outer.width - 2, outer.height - 2)
    }
}

fn layout_areas(area: Rect, focus: Focus) -> Option<LayoutAreas> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let header_rows = if area.height >= 12 {
        3
    } else if area.height >= 8 {
        2
    } else {
        1
    }
    .min(area.height);
    let remaining = area.height - header_rows;
    let footer_rows = if remaining >= 4 {
        2
    } else if remaining >= 1 {
        1
    } else {
        0
    };
    let body_h = remaining - footer_rows;
    let header = Rect::new(area.x, area.y, area.width, header_rows);
    let body = Rect::new(area.x, area.y + header_rows, area.width, body_h);
    let footer_y = area.y + header_rows + body_h;
    let (footer_status, footer_hints) = match footer_rows {
        2 => (
            Some(Rect::new(area.x, footer_y, area.width, 1)),
            Some(Rect::new(area.x, footer_y + 1, area.width, 1)),
        ),
        1 => (None, Some(Rect::new(area.x, footer_y, area.width, 1))),
        _ => (None, None),
    };
    let mut panes = [Rect::ZERO; 3];
    let mode = if area.width >= 96 && body_h >= 6 {
        let chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(24),
                Constraint::Percentage(33),
                Constraint::Percentage(43),
            ])
            .split(body);
        if chunks.len() == 3 {
            panes = [chunks[0], chunks[1], chunks[2]];
        }
        LayoutMode::Wide
    } else if area.width >= 64 && body_h >= 5 {
        let chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(28),
                Constraint::Percentage(30),
                Constraint::Percentage(42),
            ])
            .split(body);
        if chunks.len() == 3 {
            panes = [chunks[0], chunks[1], chunks[2]];
        }
        LayoutMode::Compact
    } else if area.width < 64 && body_h >= 9 {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Percentage(30),
                Constraint::Percentage(30),
                Constraint::Percentage(40),
            ])
            .split(body);
        if chunks.len() == 3 {
            panes = [chunks[0], chunks[1], chunks[2]];
        }
        LayoutMode::Stacked
    } else {
        let index = focus_index(focus);
        panes[index] = body;
        LayoutMode::Single
    };
    let inner = panes.map(pane_inner);
    Some(LayoutAreas {
        header,
        body,
        footer_status,
        footer_hints,
        panes,
        inner,
        mode,
    })
}

fn focus_index(focus: Focus) -> usize {
    match focus {
        Focus::Targets => 0,
        Focus::Details => 1,
        Focus::Logs => 2,
    }
}

fn focus_from_index(index: usize) -> Focus {
    match index % 3 {
        0 => Focus::Targets,
        1 => Focus::Details,
        _ => Focus::Logs,
    }
}

fn focus_name(focus: Focus) -> &'static str {
    match focus {
        Focus::Targets => "Targets",
        Focus::Details => "Details",
        Focus::Logs => "Logs",
    }
}

fn popup_geometry(area: Rect) -> Option<PopupGeom> {
    let outer_w = area.width.saturating_sub(4).clamp(1, 78).min(area.width);
    let outer_h = area.height.saturating_sub(2).clamp(1, 20).min(area.height);
    if outer_w < 3 || outer_h < 3 {
        return None;
    }
    let x = area.x + (area.width - outer_w) / 2;
    let y = area.y + (area.height - outer_h) / 2;
    let outer = Rect::new(x, y, outer_w, outer_h);
    let inner = Rect::new(
        outer.x + 1,
        outer.y + 1,
        outer_w.saturating_sub(2),
        outer_h.saturating_sub(2),
    );
    Some(PopupGeom { outer, inner })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ScrollbarGeom {
    track: Rect,
    thumb: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ScrollDrag {
    pane: usize,
    grab_offset: usize,
}

fn round_half_up(num: u128, den: u128) -> u128 {
    num.saturating_add(den / 2).checked_div(den).unwrap_or(0)
}

fn scrollbar_geom(
    inner: Rect,
    total_rows: usize,
    viewport_rows: usize,
    offset: usize,
) -> Option<ScrollbarGeom> {
    if viewport_rows == 0 || inner.width < 2 || inner.height == 0 || total_rows <= viewport_rows {
        return None;
    }
    let track_h = viewport_rows.min(inner.height as usize);
    let thumb_h = (track_h.saturating_mul(viewport_rows) / total_rows).clamp(1, track_h);
    let max_offset = total_rows.saturating_sub(viewport_rows);
    let denom = track_h.saturating_sub(thumb_h);
    let thumb_top = if max_offset == 0 || denom == 0 {
        0
    } else {
        round_half_up(
            (offset.min(max_offset) as u128).saturating_mul(denom as u128),
            max_offset as u128,
        ) as usize
    };
    let track = Rect::new(inner.x + inner.width - 1, inner.y, 1, track_h as u16);
    let thumb = Rect::new(track.x, track.y + thumb_top as u16, 1, thumb_h as u16);
    Some(ScrollbarGeom { track, thumb })
}

fn scrollbar_offset_from_top(
    thumb_top: usize,
    track_h: usize,
    thumb_h: usize,
    max_offset: usize,
) -> usize {
    let denom = track_h.saturating_sub(thumb_h);
    if denom == 0 || max_offset == 0 {
        0
    } else {
        round_half_up(
            (thumb_top.min(denom) as u128).saturating_mul(max_offset as u128),
            denom as u128,
        )
        .min(max_offset as u128) as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FooterAction {
    Palette,
    Action(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FooterHint {
    text: String,
    action: Option<FooterAction>,
}

impl FooterHint {
    fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            action: None,
        }
    }
}

fn footer_action_hint(id: &'static str) -> FooterHint {
    let action = ACTIONS
        .iter()
        .find(|action| action.id == id)
        .expect("footer action must exist in ACTIONS");
    let shortcut = action.shortcut.unwrap_or("");
    FooterHint {
        text: if shortcut.is_empty() {
            action.footer_label.to_string()
        } else {
            format!("{} {}", action.footer_label, shortcut)
        },
        action: Some(FooterAction::Action(id)),
    }
}

fn footer_palette_hint(compact: bool) -> FooterHint {
    FooterHint {
        text: if compact {
            "Actions ^P".to_string()
        } else {
            "Actions Ctrl-P".to_string()
        },
        action: Some(FooterAction::Palette),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FooterHit {
    rect: Rect,
    action: FooterAction,
}

#[derive(Debug, PartialEq, Eq)]
struct FooterRender {
    text: String,
    spans: Vec<(String, Option<FooterAction>)>,
    hits: Vec<FooterHit>,
}

fn footer_mouse_label(width: u16, requested: bool, failed: bool) -> Option<&'static str> {
    if width < 16 {
        return None;
    }
    let compact = width < 64;
    if !requested {
        Some(if compact {
            "m:off"
        } else {
            "mouse:off (--no-mouse)"
        })
    } else if failed {
        Some(if compact {
            "m:unavail"
        } else {
            "mouse:unavailable (keys)"
        })
    } else {
        Some(if compact { "m:on" } else { "mouse:on" })
    }
}

fn footer_render(
    area: Rect,
    required: &[FooterHint],
    optional: &[FooterHint],
    leading: Option<&str>,
    mouse_label: Option<&str>,
) -> FooterRender {
    let width = area.width as usize;
    let mut render = FooterRender {
        text: String::new(),
        spans: Vec::new(),
        hits: Vec::new(),
    };
    if width == 0 {
        return render;
    }
    let label = mouse_label.filter(|label| label.len() <= width);
    let label_width = label.map(str::len).unwrap_or(0);
    let gap = if label.is_some() { 2 } else { 0 };
    let content_width = width.saturating_sub(label_width + gap);
    let mut append_span = |text: &str, action: Option<FooterAction>| {
        if text.is_empty() {
            return;
        }
        if let Some(last) = render.spans.last_mut() {
            if last.1 == action {
                last.0.push_str(text);
                return;
            }
        }
        render.spans.push((text.to_string(), action));
    };
    let mut left = String::new();
    if let Some(text) = leading {
        let clipped: String = text.chars().take(content_width).collect();
        let safe = text_strip_control(&clipped);
        left.push_str(&safe);
        append_span(&safe, None);
    }
    let mut tokens_seen = 0usize;
    let mut used = display_width(&left);
    for token in required.iter().chain(optional.iter()) {
        let token_width = display_width(&token.text);
        let separator = if tokens_seen == 0 && left.is_empty() {
            0
        } else {
            2
        };
        if used + separator + token_width <= content_width {
            if separator > 0 {
                left.push_str("  ");
                append_span("  ", None);
                used += separator;
            }
            let start_col = used;
            left.push_str(&token.text);
            append_span(&token.text, token.action);
            used += token_width;
            tokens_seen += 1;
            if let Some(action) = token.action {
                render.hits.push(FooterHit {
                    rect: Rect::new(area.x + start_col as u16, area.y, token_width as u16, 1),
                    action,
                });
            }
        }
    }
    if let Some(label) = label {
        let left_width = display_width(&left);
        let spaces = width.saturating_sub(left_width + label_width).max(2);
        let tail = format!("{}{label}", " ".repeat(spaces));
        left.push_str(&tail);
        append_span(&tail, None);
    }
    render.text = left;
    render
}

#[cfg(test)]
fn footer_hints(
    width: u16,
    required: &[String],
    optional: &[String],
    leading: Option<&str>,
    mouse_label: Option<&str>,
) -> String {
    let required: Vec<FooterHint> = required.iter().cloned().map(FooterHint::plain).collect();
    let optional: Vec<FooterHint> = optional.iter().cloned().map(FooterHint::plain).collect();
    footer_render(
        Rect::new(0, 0, width, 1),
        &required,
        &optional,
        leading,
        mouse_label,
    )
    .text
}

fn text_strip_control(text: &str) -> String {
    sanitize_terminal_text(text)
}

fn set_fg(style: Style, color: bool, value: Color) -> Style {
    if color {
        style.fg(value)
    } else {
        style
    }
}

fn status_style(kind: StatusKind, color: bool) -> Style {
    match kind {
        StatusKind::Success => {
            let style = set_fg(Style::default(), color, Color::Green);
            if color {
                style
            } else {
                style.add_modifier(Modifier::BOLD)
            }
        }
        StatusKind::Error => {
            let style = set_fg(Style::default(), color, Color::Red);
            if color {
                style
            } else {
                style.add_modifier(Modifier::BOLD)
            }
        }
        StatusKind::Info => Style::default(),
    }
}

fn log_style(kind: LogKind, color: bool) -> Style {
    match kind {
        LogKind::Error => set_fg(Style::default(), color, Color::Red),
        LogKind::Stderr => set_fg(Style::default(), color, Color::Yellow),
        LogKind::Success => {
            let style = set_fg(Style::default(), color, Color::Green);
            if color {
                style
            } else {
                style.add_modifier(Modifier::BOLD)
            }
        }
        LogKind::Log | LogKind::Default => Style::default(),
    }
}

fn state_style(state: NodeState, color: bool) -> Style {
    match state {
        NodeState::Running => set_fg(Style::default(), color, Color::Yellow),
        NodeState::Ok => set_fg(Style::default(), color, Color::Green),
        NodeState::Failed => set_fg(Style::default(), color, Color::Red),
        NodeState::Idle => Style::default(),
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
    Details,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InputMode {
    Normal,
    Filter,
    Help,
    Palette,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PaletteConfirm {
    action_id: &'static str,
    node: NodeKey,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ActionDef {
    id: &'static str,
    title: &'static str,
    shortcut: Option<&'static str>,
    footer_label: &'static str,
}

static ACTIONS: &[ActionDef] = &[
    ActionDef {
        id: "target.build",
        title: "Build target",
        footer_label: "Build",
        shortcut: Some("b"),
    },
    ActionDef {
        id: "target.test",
        title: "Test target",
        footer_label: "Test",
        shortcut: Some("t"),
    },
    ActionDef {
        id: "target.pack",
        title: "Pack target",
        footer_label: "Pack",
        shortcut: Some("p"),
    },
    ActionDef {
        id: "target.run",
        title: "Run target",
        footer_label: "Run",
        shortcut: Some("r"),
    },
    ActionDef {
        id: "target.clean",
        title: "Clean target",
        footer_label: "Clean",
        shortcut: Some("c"),
    },
    ActionDef {
        id: "task.run",
        title: "Run task",
        footer_label: "Run",
        shortcut: Some("r"),
    },
    ActionDef {
        id: "execution.cancel",
        title: "Cancel execution",
        footer_label: "Cancel",
        shortcut: Some("x"),
    },
    ActionDef {
        id: "view.refresh",
        title: "Refresh workspace",
        footer_label: "Refresh",
        shortcut: Some("F5"),
    },
    ActionDef {
        id: "view.filter",
        title: "Filter workspace outline",
        footer_label: "Filter",
        shortcut: Some("/"),
    },
    ActionDef {
        id: "logs.toggle_follow",
        title: "Toggle log follow",
        footer_label: "Follow",
        shortcut: Some("f"),
    },
    ActionDef {
        id: "logs.toggle_wrap",
        title: "Toggle log wrap",
        footer_label: "Wrap",
        shortcut: Some("w"),
    },
    ActionDef {
        id: "outline.expand_selected",
        title: "Expand selected",
        footer_label: "Expand",
        shortcut: Some("Right"),
    },
    ActionDef {
        id: "outline.collapse_selected",
        title: "Collapse selected",
        footer_label: "Collapse",
        shortcut: Some("Left"),
    },
    ActionDef {
        id: "outline.expand_all",
        title: "Expand all outline",
        footer_label: "Expand all",
        shortcut: None,
    },
    ActionDef {
        id: "outline.collapse_all",
        title: "Collapse all outline",
        footer_label: "Collapse all",
        shortcut: None,
    },
    ActionDef {
        id: "help.show",
        title: "Show help",
        footer_label: "Help",
        shortcut: Some("?"),
    },
];

fn palette_filtered_indices(query: &str) -> Vec<usize> {
    let query = query.to_lowercase();
    ACTIONS
        .iter()
        .enumerate()
        .filter(|(_, action)| {
            if query.is_empty() {
                return true;
            }
            action.title.to_lowercase().contains(&query)
                || action.id.to_lowercase().contains(&query)
                || action
                    .shortcut
                    .map(|shortcut| shortcut.to_lowercase().contains(&query))
                    .unwrap_or(false)
        })
        .map(|(index, _)| index)
        .collect()
}

fn palette_context_priority(app: &App, action_id: &str) -> u8 {
    if app.running.is_some() {
        return if action_id == "execution.cancel" {
            0
        } else {
            1
        };
    }
    match &app.selection {
        Selection::Node(key) if key.kind == NodeKind::Task => {
            if action_id == "task.run" {
                0
            } else if action_id.starts_with("target.") {
                2
            } else {
                1
            }
        }
        Selection::Node(key) if key.kind == NodeKind::Target => 0,
        _ => {
            if matches!(action_id, "view.refresh" | "view.filter" | "help.show") {
                0
            } else if action_id.starts_with("target.") || action_id == "task.run" {
                2
            } else {
                1
            }
        }
    }
}

fn palette_visible_indices(app: &App, query: &str) -> Vec<usize> {
    let mut indices = palette_filtered_indices(query);
    indices.sort_by_key(|index| (palette_context_priority(app, ACTIONS[*index].id), *index));
    indices
}

fn palette_prompt(app: &App) -> String {
    if let Some(confirm) = &app.palette_confirm {
        format!(
            "Clean {}? Enter again to confirm, Esc cancel",
            sanitize_terminal_text(&confirm.node.selector())
        )
    } else {
        format!("> {}_", sanitize_terminal_text(&app.palette_query))
    }
}

fn palette_row_index(geom: &PopupGeom, scroll: usize, column: u16, row: u16) -> Option<usize> {
    if !point_in(geom.inner, column, row) || row == geom.inner.y {
        return None;
    }
    let viewport = (geom.inner.height as usize).saturating_sub(1);
    if viewport == 0 {
        return None;
    }
    let line_index = (row - geom.inner.y - 1) as usize;
    line_index.checked_add(scroll)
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
    env_section_expanded: bool,
    deps_section_expanded: bool,
    exec_section_expanded: bool,
    filter_query: String,
    filter_active: bool,
    outline_scroll: usize,
    detail_scroll: usize,
    logs: LogBuffer,
    log_follow: bool,
    log_wrap: bool,
    log_anchor: Option<LogAnchor>,
    log_layout_width: usize,
    log_layout_inner_width: u16,
    log_scrollbar_visible: bool,
    scroll_drag: Option<ScrollDrag>,
    help_open: bool,
    help_scroll: usize,
    help_popup: Option<PopupGeom>,
    palette_open: bool,
    palette_query: String,
    palette_selected: usize,
    palette_scroll: usize,
    palette_confirm: Option<PaletteConfirm>,
    palette_popup: Option<PopupGeom>,
    footer_hits: Vec<FooterHit>,
    last_layout: Option<LayoutAreas>,
    last_area: Rect,
    status: String,
    status_kind: StatusKind,
    running: Option<RunningJob>,
    external_exit: bool,
    mouse_requested: bool,
    mouse_failed: bool,
    color: bool,
}

impl App {
    #[cfg(test)]
    fn from_queries(flags: &Flags, list: &Value, graph: Result<Value, String>) -> Self {
        Self::from_queries_with_doctor(flags, list, graph, Ok(serde_json::json!({"checks": []})))
    }

    fn from_queries_with_doctor(
        flags: &Flags,
        list: &Value,
        graph: Result<Value, String>,
        doctor: Result<Value, String>,
    ) -> Self {
        let (model, graph_error) = WorkspaceModel::build_with_doctor(list, graph, doctor);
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
            env_section_expanded: true,
            deps_section_expanded: true,
            exec_section_expanded: true,
            filter_query: String::new(),
            filter_active: false,
            outline_scroll: 0,
            detail_scroll: 0,
            logs: LogBuffer::default(),
            log_follow: true,
            log_wrap: true,
            log_anchor: None,
            log_layout_width: 40,
            log_layout_inner_width: 0,
            log_scrollbar_visible: false,
            scroll_drag: None,
            help_open: false,
            help_scroll: 0,
            help_popup: None,
            palette_open: false,
            palette_query: String::new(),
            palette_selected: 0,
            palette_scroll: 0,
            palette_confirm: None,
            palette_popup: None,
            footer_hits: Vec::new(),
            last_layout: None,
            last_area: Rect::ZERO,
            status: String::new(),
            status_kind: StatusKind::Info,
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

    fn clamp_help_scroll(&mut self) {
        let Some(geom) = popup_geometry(self.last_area).or(self.help_popup) else {
            return;
        };
        let rows = help_wrapped_rows(geom.inner.width);
        let max_top = rows.len().saturating_sub(geom.inner.height as usize);
        self.help_scroll = self.help_scroll.min(max_top);
    }

    fn set_status(&mut self, text: impl Into<String>, kind: StatusKind) {
        self.status = text.into();
        self.status_kind = kind;
    }

    fn set_status_info(&mut self, text: impl Into<String>) {
        self.set_status(text, StatusKind::Info);
    }

    fn set_status_error(&mut self, text: impl Into<String>) {
        self.set_status(text, StatusKind::Error);
    }

    fn set_status_success(&mut self, text: impl Into<String>) {
        self.set_status(text, StatusKind::Success);
    }

    fn append_error_line(&mut self, line: String) {
        let line = sanitize_terminal_text(&line);
        self.logs.push(line.clone());
        self.set_status_error(line);
    }

    fn input_mode(&self) -> InputMode {
        if self.palette_open {
            InputMode::Palette
        } else if self.help_open {
            InputMode::Help
        } else if self.filter_active {
            InputMode::Filter
        } else {
            InputMode::Normal
        }
    }

    fn open_help(&mut self) {
        self.palette_open = false;
        self.filter_active = false;
        self.help_open = true;
        self.help_scroll = 0;
        self.palette_confirm = None;
        self.cancel_drag();
    }

    fn close_help(&mut self) {
        self.help_open = false;
        self.help_scroll = 0;
        self.cancel_drag();
    }

    fn open_filter(&mut self) {
        self.palette_open = false;
        self.help_open = false;
        self.filter_active = true;
        self.palette_confirm = None;
        self.cancel_drag();
    }

    fn open_palette(&mut self) {
        self.help_open = false;
        self.filter_active = false;
        self.palette_open = true;
        self.palette_query.clear();
        self.palette_selected = 0;
        self.palette_scroll = 0;
        self.palette_confirm = None;
        self.cancel_drag();
    }

    fn close_palette(&mut self) {
        self.palette_open = false;
        self.palette_confirm = None;
        self.cancel_drag();
    }

    fn activate_footer_action(&mut self, action: FooterAction, flags: &Flags, now_ms: u64) {
        match action {
            FooterAction::Palette => self.open_palette(),
            FooterAction::Action(action_id) => match self.palette_action_enabled(action_id) {
                Err(reason) => self.set_status_error(format!("action disabled: {reason}")),
                Ok(()) => {
                    if action_id == "target.clean" {
                        self.open_palette();
                        self.palette_query_changed("clean".to_string());
                        self.palette_activate(flags, now_ms);
                    } else {
                        self.dispatch_palette_action(action_id, flags, now_ms);
                    }
                }
            },
        }
    }

    fn palette_viewport_rows(&self) -> usize {
        self.palette_popup
            .map(|geom| (geom.inner.height as usize).saturating_sub(1))
            .unwrap_or(0)
    }

    fn ensure_palette_selected_visible(&mut self) {
        let filtered = palette_visible_indices(self, &self.palette_query);
        if filtered.is_empty() {
            self.palette_selected = 0;
            self.palette_scroll = 0;
            return;
        }
        self.palette_selected = self.palette_selected.min(filtered.len() - 1);
        let viewport = self.palette_viewport_rows();
        if viewport == 0 {
            self.palette_scroll = 0;
            return;
        }
        if self.palette_selected < self.palette_scroll {
            self.palette_scroll = self.palette_selected;
        } else if self.palette_selected >= self.palette_scroll + viewport {
            self.palette_scroll = self.palette_selected + 1 - viewport;
        }
    }

    fn palette_action_enabled(&self, action_id: &str) -> Result<(), &'static str> {
        let running = self.running.is_some();
        match action_id {
            "target.build" | "target.test" | "target.pack" | "target.run" | "target.clean" => {
                if running {
                    Err("execution already running")
                } else {
                    match &self.selection {
                        Selection::Node(key) => match key.kind {
                            NodeKind::Target => Ok(()),
                            NodeKind::Task => Err("task selected (use task.run)"),
                            NodeKind::Env | NodeKind::Deps | NodeKind::Exec => {
                                Err("read-only config node selected")
                            }
                        },
                        Selection::Section(_) => Err("no target selected"),
                        Selection::Reference { .. } => Err("reference/section row selected"),
                    }
                }
            }
            "task.run" => {
                if running {
                    Err("execution already running")
                } else {
                    match &self.selection {
                        Selection::Node(key) if key.kind == NodeKind::Task => Ok(()),
                        Selection::Node(key) if key.kind.is_config() => {
                            Err("read-only config node selected")
                        }
                        _ => Err("select a task"),
                    }
                }
            }
            "execution.cancel" => {
                if running {
                    Ok(())
                } else {
                    Err("no running execution")
                }
            }
            "view.refresh" => {
                if running {
                    Err("execution already running")
                } else {
                    Ok(())
                }
            }
            "view.filter" | "logs.toggle_follow" | "logs.toggle_wrap" | "help.show" => Ok(()),
            "outline.expand_selected" | "outline.collapse_selected" => match &self.selection {
                Selection::Section(_) => Ok(()),
                Selection::Node(key) if self.has_children(key) => Ok(()),
                _ => Err("selection has no expandable children"),
            },
            "outline.expand_all" | "outline.collapse_all" => {
                if self.model.nodes.is_empty() {
                    Err("no targets or tasks")
                } else {
                    Ok(())
                }
            }
            _ => Err("unknown action"),
        }
    }

    fn palette_move(&mut self, delta: isize) {
        if self.palette_confirm.is_some() {
            self.palette_confirm = None;
        }
        let filtered = palette_visible_indices(self, &self.palette_query);
        if filtered.is_empty() {
            return;
        }
        let current = self.palette_selected.min(filtered.len() - 1);
        let next = (current as isize + delta).clamp(0, filtered.len() as isize - 1) as usize;
        self.palette_selected = next;
        self.ensure_palette_selected_visible();
    }

    fn palette_query_changed(&mut self, query: String) {
        self.palette_query = query;
        self.palette_selected = 0;
        self.palette_scroll = 0;
        self.palette_confirm = None;
    }

    fn dispatch_palette_action(&mut self, action_id: &'static str, flags: &Flags, now_ms: u64) {
        self.close_palette();
        match action_id {
            "target.build" => self.start_execution("build", flags),
            "target.test" => self.start_execution("test", flags),
            "target.pack" => self.start_execution("pack", flags),
            "target.run" | "task.run" => self.start_execution("run", flags),
            "target.clean" => self.start_execution("clean", flags),
            "execution.cancel" => {
                if self.running.is_some() {
                    self.request_cancel(now_ms, false);
                }
            }
            "view.refresh" => self.refresh(flags),
            "view.filter" => self.open_filter(),
            "logs.toggle_follow" => self.toggle_log_follow(),
            "logs.toggle_wrap" => self.toggle_log_wrap(),
            "outline.expand_selected" => self.set_selected_expansion(true),
            "outline.collapse_selected" => self.set_selected_expansion(false),
            "outline.expand_all" => {
                self.cancel_drag();
                self.targets_section_expanded = true;
                self.tasks_section_expanded = true;
                let keys: Vec<NodeKey> = self
                    .model
                    .nodes
                    .keys()
                    .filter(|key| self.has_children(key))
                    .cloned()
                    .collect();
                for key in keys {
                    self.expanded.insert(key, true);
                }
                self.ensure_selection_visible_layout();
            }
            "outline.collapse_all" => {
                self.cancel_drag();
                self.targets_section_expanded = false;
                self.tasks_section_expanded = false;
                for expanded in self.expanded.values_mut() {
                    *expanded = false;
                }
                self.ensure_selection_visible_layout();
            }
            "help.show" => self.open_help(),
            _ => {}
        }
    }

    fn palette_activate(&mut self, flags: &Flags, now_ms: u64) {
        let geom = if self.last_area.width == 0 || self.last_area.height == 0 {
            Some(PopupGeom {
                outer: Rect::new(0, 0, 80, 20),
                inner: Rect::new(1, 1, 78, 18),
            })
        } else {
            self.palette_popup
                .or_else(|| popup_geometry(self.last_area))
        };
        let Some(geom) = geom else {
            self.set_status_error("terminal too small for action palette");
            return;
        };
        if geom.inner.height <= 1 {
            self.set_status_error("terminal too small for action palette");
            return;
        }
        let filtered = palette_visible_indices(self, &self.palette_query);
        if filtered.is_empty() {
            return;
        }
        let selected = self.palette_selected.min(filtered.len() - 1);
        let action = ACTIONS[filtered[selected]];
        if let Some(confirm) = self.palette_confirm.clone() {
            let current_target = match &self.selection {
                Selection::Node(key) if key.kind == NodeKind::Target => Some(key.clone()),
                _ => None,
            };
            if confirm.action_id == action.id
                && current_target.as_ref() == Some(&confirm.node)
                && self.palette_action_enabled(action.id).is_ok()
            {
                self.close_palette();
                self.start_execution("clean", flags);
            } else {
                self.palette_confirm = None;
                match self.palette_action_enabled(action.id) {
                    Err(reason) => {
                        self.set_status_error(format!("action disabled: {reason}"));
                    }
                    Ok(()) => self.set_status_error("clean confirmation invalidated"),
                }
            }
            return;
        }
        match self.palette_action_enabled(action.id) {
            Err(reason) => {
                self.set_status_error(format!("action disabled: {reason}"));
            }
            Ok(()) => {
                if action.id == "target.clean" {
                    if let Selection::Node(key) = &self.selection {
                        if key.kind == NodeKind::Target {
                            self.palette_confirm = Some(PaletteConfirm {
                                action_id: "target.clean",
                                node: key.clone(),
                            });
                        }
                    }
                } else {
                    self.dispatch_palette_action(action.id, flags, now_ms);
                }
            }
        }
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

    fn execution_status(&self) -> String {
        match self.disabled {
            Some(reason) => format!("execution: disabled ({})", sanitize_terminal_text(reason)),
            None => "execution: enabled".to_string(),
        }
    }

    #[cfg(test)]
    fn section_expanded_set_for_test(&mut self, kind: NodeKind, expanded: bool) {
        self.set_section_expanded(kind, expanded);
    }

    fn section_expanded(&self, kind: NodeKind) -> bool {
        match kind {
            NodeKind::Target => self.targets_section_expanded,
            NodeKind::Task => self.tasks_section_expanded,
            NodeKind::Env => self.env_section_expanded,
            NodeKind::Deps => self.deps_section_expanded,
            NodeKind::Exec => self.exec_section_expanded,
        }
    }

    fn set_section_expanded(&mut self, kind: NodeKind, expanded: bool) {
        match kind {
            NodeKind::Target => self.targets_section_expanded = expanded,
            NodeKind::Task => self.tasks_section_expanded = expanded,
            NodeKind::Env => self.env_section_expanded = expanded,
            NodeKind::Deps => self.deps_section_expanded = expanded,
            NodeKind::Exec => self.exec_section_expanded = expanded,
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
            || key.kind.title().to_lowercase().contains(&query)
            || self
                .model
                .config_meta
                .get(key)
                .and_then(|meta| meta.get("provider"))
                .and_then(Value::as_str)
                .map(|provider| provider.to_lowercase().contains(&query))
                .unwrap_or(false)
    }

    fn flatten_rows(&self) -> Vec<Row> {
        let filtered = !self.filter_query.is_empty();
        let mut rows = Vec::new();
        for kind in [
            NodeKind::Target,
            NodeKind::Task,
            NodeKind::Env,
            NodeKind::Deps,
            NodeKind::Exec,
        ] {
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
                rows.push(Row::Inert("-".to_string()));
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
        if key.kind.is_config() || self.details.contains_key(key) {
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
        self.palette_confirm = None;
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
        self.ensure_selection_visible_layout();
    }

    fn select_first_visible(&mut self, flags: &Flags) {
        let rows = self.flatten_rows();
        let index = rows
            .iter()
            .position(|row| matches!(row, Row::Node(_)))
            .unwrap_or(0);
        self.select_row_index(&rows, index, flags);
        self.outline_scroll = 0;
        self.ensure_selection_visible_layout();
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
            self.ensure_selection_visible_layout();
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
        self.ensure_selection_visible_layout();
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
        self.jump_reference_impl(raw, flags, true);
    }

    fn jump_reference_impl(&mut self, raw: &str, flags: &Flags, clear_if_hidden: bool) {
        match normalize_reference(raw, &self.model.nodes) {
            Some(key) => {
                if clear_if_hidden
                    && !self.filter_query.is_empty()
                    && !self.node_matches_filter(&key)
                {
                    self.filter_query.clear();
                }
                self.set_section_expanded(key.kind, true);
                self.set_selection(Selection::Node(key), flags);
                self.ensure_selection_visible_layout();
                self.cancel_drag();
            }
            None => {
                self.set_status_error(format!(
                    "reference {} is not a workspace node",
                    sanitize_terminal_text(raw)
                ));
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

    fn cancel_drag(&mut self) {
        self.scroll_drag = None;
    }

    fn on_resize(&mut self) {
        self.cancel_drag();
        self.palette_confirm = None;
    }

    fn outline_viewport_h(&self) -> usize {
        self.last_layout
            .as_ref()
            .map(|layout| layout.inner[0].height as usize)
            .unwrap_or(10)
            .max(1)
    }

    fn ensure_selection_visible_layout(&mut self) {
        let rows = self.flatten_rows();
        let viewport = self.outline_viewport_h();
        let max_scroll = rows.len().saturating_sub(viewport);
        self.outline_scroll = self.outline_scroll.min(max_scroll);
        if let Some(index) = self.selected_row_index(&rows) {
            if index < self.outline_scroll {
                self.outline_scroll = index;
            } else if index >= self.outline_scroll + viewport {
                self.outline_scroll = index + 1 - viewport;
            }
        }
        self.outline_scroll = self.outline_scroll.min(max_scroll);
    }

    fn apply_filter_query(&mut self, query: String) {
        self.filter_query = query;
        self.cancel_drag();
    }

    fn log_viewport_h(&self) -> usize {
        self.last_layout
            .as_ref()
            .map(|layout| layout.inner[2].height as usize)
            .unwrap_or(10)
            .max(1)
    }

    fn log_max_top(&self, viewport: usize) -> usize {
        self.logs.total_rows().saturating_sub(viewport)
    }

    fn log_top_offset(&self, viewport: usize) -> usize {
        let max_top = self.log_max_top(viewport);
        if self.log_follow {
            max_top
        } else if let Some(anchor) = self.log_anchor {
            self.logs.row_index_for_anchor(anchor).min(max_top)
        } else {
            max_top
        }
    }

    fn scroll_logs_by(&mut self, delta: isize, viewport: usize) {
        self.logs
            .ensure_layout(self.log_layout_width, self.log_wrap);
        let max_top = self.log_max_top(viewport);
        let current = self.log_top_offset(viewport);
        let next = if delta < 0 {
            current.saturating_sub(delta.unsigned_abs())
        } else {
            (current + delta as usize).min(max_top)
        };
        if next >= max_top {
            self.log_follow = true;
            self.log_anchor = None;
        } else {
            self.log_follow = false;
            self.log_anchor = self.logs.anchor_at_row(next);
        }
    }

    fn log_home(&mut self) {
        self.logs
            .ensure_layout(self.log_layout_width, self.log_wrap);
        let max_top = self.log_max_top(self.log_viewport_h());
        if max_top == 0 {
            self.log_follow = true;
            self.log_anchor = None;
        } else {
            self.log_follow = false;
            self.log_anchor = self.logs.anchor_at_row(0);
        }
    }

    fn log_end(&mut self) {
        self.log_follow = true;
        self.log_anchor = None;
    }

    fn toggle_log_follow(&mut self) {
        self.cancel_drag();
        if self.log_follow {
            self.logs
                .ensure_layout(self.log_layout_width, self.log_wrap);
            let viewport = self.log_viewport_h();
            let max_top = self.log_max_top(viewport);
            self.log_anchor = if self.logs.is_empty() {
                None
            } else {
                self.logs.anchor_at_row(max_top)
            };
            self.log_follow = false;
        } else {
            self.log_follow = true;
            self.log_anchor = None;
        }
    }

    fn toggle_log_wrap(&mut self) {
        self.cancel_drag();
        self.log_wrap = !self.log_wrap;
        self.log_layout_inner_width = 0;
        self.logs
            .ensure_layout(self.log_layout_width, self.log_wrap);
        self.set_status_info(format!(
            "log wrap {}",
            if self.log_wrap { "on" } else { "off" }
        ));
        self.clamp_log_anchor_after_layout();
    }

    fn clamp_log_anchor_after_layout(&mut self) {
        if self.log_follow || self.log_anchor.is_none() {
            return;
        }
        let viewport = self.log_viewport_h();
        let max_top = self.log_max_top(viewport);
        if let Some(anchor) = self.log_anchor {
            let row = self.logs.row_index_for_anchor(anchor).min(max_top);
            self.log_anchor = self.logs.anchor_at_row(row);
        }
    }

    fn scroll_details_by(&mut self, delta: isize, viewport_width: u16, viewport_height: u16) {
        let inner = Rect::new(0, 0, viewport_width.max(1), viewport_height.max(1));
        let (total, viewport) = details_geometry(self, inner);
        let max_top = total.saturating_sub(viewport);
        let next = if delta < 0 {
            self.detail_scroll.saturating_sub(delta.unsigned_abs())
        } else {
            self.detail_scroll.saturating_add(delta as usize)
        }
        .min(max_top);
        self.detail_scroll = next;
    }

    fn exec_plan_for_selection(&self, mut verb: &'static str) -> Result<ExecPlan, String> {
        match &self.selection {
            Selection::Node(key) => match key.kind {
                NodeKind::Task if verb == "run" => Ok(ExecPlan {
                    verb,
                    selector: key.selector(),
                    node: key.clone(),
                }),
                NodeKind::Task => Err("task supports run only (r)".to_string()),
                NodeKind::Env | NodeKind::Deps | NodeKind::Exec => {
                    Err("read-only config node selected".to_string())
                }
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
            self.set_status_error("execution already running");
            return;
        }
        match self.exec_plan_for_selection(verb) {
            Ok(plan) => self.spawn_execution(plan, flags),
            Err(status) => self.set_status_error(status),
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
        self.set_status_info(format!("running {verb} {selector}"));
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
        let message = if let Some(job) = self.running.as_mut() {
            job.cancel.request(now_ms, quit_after_done);
            if quit_after_done {
                format!(
                    "cancelling {} {} (will quit after cleanup)",
                    job.verb, job.selector
                )
            } else {
                format!("cancelling {} {}", job.verb, job.selector)
            }
        } else {
            return;
        };
        self.set_status_info(message);
    }

    fn apply_refresh(&mut self, list: &Value, graph: Value, doctor: Value, flags: &Flags) {
        self.cancel_drag();
        self.palette_confirm = None;
        let (new_model, _) = WorkspaceModel::build_with_doctor(list, Ok(graph), Ok(doctor));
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
        self.set_status_success("refreshed");
    }

    #[cfg(test)]
    fn refresh_from_queries(
        &mut self,
        list: Result<Value, String>,
        graph: Result<Value, String>,
        flags: &Flags,
    ) {
        self.refresh_from_queries_with_doctor(
            list,
            graph,
            Ok(serde_json::json!({"checks": []})),
            flags,
        );
    }

    fn refresh_from_queries_with_doctor(
        &mut self,
        list: Result<Value, String>,
        graph: Result<Value, String>,
        doctor: Result<Value, String>,
        flags: &Flags,
    ) {
        if self.running.is_some() {
            self.set_status_error("execution already running");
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
        let doctor = match doctor {
            Ok(doctor) => doctor,
            Err(error) => {
                self.append_error_line(error);
                return;
            }
        };
        self.apply_refresh(&list, graph, doctor, flags);
    }

    fn refresh(&mut self, flags: &Flags) {
        let list = query_data("list", None, flags).map_err(|error| render_error("list", &error));
        let graph = if list.is_ok() {
            query_data("graph", None, flags).map_err(|error| render_error("graph", &error))
        } else {
            Err(String::new())
        };
        let doctor = if list.is_ok() && graph.is_ok() {
            query_data("doctor", None, flags).map_err(|error| render_error("doctor", &error))
        } else {
            Err(String::new())
        };
        self.refresh_from_queries_with_doctor(list, graph, doctor, flags);
    }
}

#[derive(Debug, PartialEq, Eq)]
struct ExecPlan {
    verb: &'static str,
    selector: String,
    node: NodeKey,
}

fn help_content() -> Vec<&'static str> {
    vec![
        "Keybindings",
        "Tab/BackTab cycle Targets/Details/Logs focus; Tab switches pane in Single mode",
        "Outline: j/k/Up/Down select; PgUp/PgDn/Home/End; Enter/Space expand or jump; Left/Right collapse/expand",
        "Workspace Outline: Targets (N) / Tasks (M) / Environments (N) / Dependencies (N) / Execution (N); expanded nodes show Needs and Used by direct references",
        "Target actions: Build b, Test t, Pack p, Run r, Clean c; task row Run r; config nodes are read-only; reference Enter jumps",
        "Footer: 3-5 contextual action hints per focus; underlined action hints are clickable; Actions Ctrl-P opens Action Palette",
        "Environment/deps/exec details show provider, manifest, lockfile, prefix, active marker and tool hints (read-only queries)",
        "Mouse: click rows/panes, click expander glyph, wheel hovered pane, scrollbar thumb drag/track click, clickable footer action/Actions hints",
        "--no-mouse: keyboard-only fallback with no capture; labels mouse:on, mouse:off (--no-mouse), mouse:unavailable (keys)",
        "Copy/paste: mouse capture intercepts terminal selection; use --no-mouse or terminal bypass modifier such as Shift/Option for copy-paste/clipboard",
        "Filter: / type to filter id/selector/kind; Enter apply; Esc clear; Up/Down select",
        "Action Palette: Ctrl-P or : opens; current-selection actions first; type to filter; Up/Down select; Enter run; Esc close; clean requires confirmation",
        "Refresh: F5 or Ctrl-R read-only query preserves selection/expansion/filter/logs",
        "Logs: j/k/PgUp/PgDn/Home/End scroll; f follow; w wrap; x cancel",
        "Execution: b/t/p/r/c; x/Ctrl-C cancel; q quits (reaps child); Ctrl-Z controlled suspend",
        "--no-color / NO_COLOR disable colors; success/error tokens stay bold",
        "Full-screen interactive mode; line mode: --plain or non-TTY/CI/TERM unavailable/dumb/dry-run",
        "Thin frontend: existing query/NDJSON engine; child redaction and cleanup",
    ]
}

fn help_wrapped_rows(width: u16) -> Vec<String> {
    let width = width.max(1) as usize;
    let mut rows = Vec::new();
    for line in help_content() {
        rows.extend(wrap_line_display(line, width, true));
    }
    rows
}

fn modal_prompt(app: &App) -> Option<String> {
    if app.palette_open {
        Some(palette_prompt(app))
    } else if app.help_open {
        Some("help: j/k scroll  ?/Esc close".to_string())
    } else if app.filter_active {
        Some(format!(
            "filter: {}_ (Enter apply, Esc clear)",
            sanitize_terminal_text(&app.filter_query)
        ))
    } else {
        None
    }
}

fn footer_token_plan(
    app: &App,
    layout: &LayoutAreas,
) -> (Vec<FooterHint>, Vec<FooterHint>, Option<String>) {
    let width = layout.footer_hints.map(|area| area.width).unwrap_or(0);
    let compact = width < 48;
    if app.palette_open {
        let leading = if layout.footer_status.is_none() {
            Some(palette_prompt(app))
        } else {
            None
        };
        return (
            vec![
                FooterHint::plain("type filter"),
                FooterHint::plain("Up/Down select"),
                FooterHint::plain("Enter run"),
                FooterHint::plain("Esc close"),
            ],
            Vec::new(),
            leading,
        );
    }
    if app.help_open {
        return (
            vec![
                FooterHint::plain("j/k scroll help"),
                FooterHint::plain("?/Esc close"),
            ],
            Vec::new(),
            None,
        );
    }
    if app.filter_active {
        let leading = if layout.footer_status.is_none() {
            Some(format!(
                "filter: {}_",
                sanitize_terminal_text(&app.filter_query)
            ))
        } else {
            None
        };
        return (
            vec![
                FooterHint::plain("Enter apply"),
                FooterHint::plain("Esc clear"),
                FooterHint::plain("Tab ignored"),
            ],
            Vec::new(),
            leading,
        );
    }
    if layout.mode == LayoutMode::Single {
        let required = if compact {
            vec![
                FooterHint::plain("Tab"),
                footer_palette_hint(true),
                FooterHint::plain("? help"),
                FooterHint::plain("q quit"),
            ]
        } else {
            vec![
                FooterHint::plain(format!(
                    "{} [{}/3]",
                    focus_name(app.focus),
                    focus_index(app.focus) + 1
                )),
                FooterHint::plain("Tab next pane"),
                footer_palette_hint(false),
                FooterHint::plain("? help"),
                FooterHint::plain("q quit"),
            ]
        };
        return (required, Vec::new(), None);
    }
    let tab_token = if compact { "Tab" } else { "Tab focus" };
    let required = vec![
        FooterHint::plain(tab_token),
        footer_palette_hint(compact),
        FooterHint::plain("? help"),
        FooterHint::plain("q quit"),
    ];
    let run_action = match &app.selection {
        Selection::Node(key) if key.kind == NodeKind::Task => "task.run",
        _ => "target.run",
    };
    let optional: Vec<FooterHint> = match app.focus {
        Focus::Targets => vec![
            footer_action_hint("target.build"),
            footer_action_hint("target.test"),
            footer_action_hint(run_action),
            footer_action_hint("view.filter"),
        ],
        Focus::Details => vec![
            FooterHint::plain("Scroll j/k"),
            footer_action_hint("view.filter"),
            footer_action_hint("view.refresh"),
        ],
        Focus::Logs => vec![
            FooterHint::plain("Scroll j/k"),
            footer_action_hint("logs.toggle_follow"),
            footer_action_hint("logs.toggle_wrap"),
            footer_action_hint("execution.cancel"),
        ],
    };
    (required, optional, None)
}

fn outline_lines(app: &App) -> Vec<Line<'static>> {
    let rows = app.flatten_rows();
    let selected_style = Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD);
    let mut lines = Vec::new();
    for row in rows.iter().skip(app.outline_scroll) {
        let selected = selection_for_row(row)
            .map(|selection| selection == app.selection)
            .unwrap_or(false);
        let base = if selected {
            selected_style
        } else {
            Style::default()
        };
        match row {
            Row::Section {
                kind,
                total,
                visible,
                filtered,
            } => {
                let expanded = app.section_expanded(*kind);
                let glyph = if expanded { "▾" } else { "▸" };
                let text = format!(
                    "{} {}",
                    glyph,
                    section_heading(*kind, *total, *visible, *filtered)
                );
                lines.push(Line::styled(text, base));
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
                let style = state_style(state, app.color).patch(base);
                let active_marker = if key.kind == NodeKind::Env
                    && app.model.active_env_ids.iter().any(|id| id == &key.id)
                {
                    " [active]"
                } else {
                    ""
                };
                lines.push(Line::from(vec![
                    Span::styled(
                        format!("{}{}{}", expander, sanitize_or_dash(&key.id), active_marker),
                        base,
                    ),
                    Span::styled(state.label(), style),
                ]));
            }
            Row::ReferenceGroup { group, .. } => {
                lines.push(Line::styled(format!("    {}", group.title()), base));
            }
            Row::Reference { raw, .. } => {
                lines.push(Line::styled(
                    format!("      {}", sanitize_or_dash(raw)),
                    base,
                ));
            }
            Row::Inert(text) => {
                lines.push(Line::styled(
                    format!("    {}", sanitize_or_dash(text)),
                    base,
                ));
            }
        }
    }
    lines
}

fn details_wrapped_lines(app: &App, width: u16) -> Vec<String> {
    let width = width.max(1) as usize;
    let mut rows = Vec::new();
    for line in app.detail_lines() {
        rows.extend(wrap_line_display(&line, width, true));
    }
    rows
}

fn details_rows_for_inner(app: &App, inner: Rect) -> (Vec<String>, u16) {
    if inner.width == 0 || inner.height == 0 {
        return (Vec::new(), inner.width);
    }
    let mut rows = details_wrapped_lines(app, inner.width);
    if inner.width >= 2 && rows.len() > inner.height as usize {
        rows = details_wrapped_lines(app, inner.width - 1);
        (rows, inner.width - 1)
    } else {
        (rows, inner.width)
    }
}

fn details_geometry(app: &App, inner: Rect) -> (usize, usize) {
    let (rows, _) = details_rows_for_inner(app, inner);
    (rows.len(), inner.height as usize)
}

fn prepare_log_view(app: &mut App, inner: Rect) -> (usize, usize, usize, Option<ScrollbarGeom>) {
    let viewport = inner.height as usize;
    if viewport == 0 || inner.width == 0 {
        return (0, viewport, 0, None);
    }
    let inner_w = inner.width;
    let recompute = app.log_layout_inner_width != inner_w
        || app.logs.layout.width == 0
        || app.logs.layout.wrap != app.log_wrap;
    if recompute {
        app.logs.ensure_layout(inner_w as usize, app.log_wrap);
        if inner_w >= 2 && app.logs.total_rows() > viewport {
            app.logs.ensure_layout((inner_w - 1) as usize, app.log_wrap);
            app.log_scrollbar_visible = true;
        } else {
            app.log_scrollbar_visible = false;
        }
        app.log_layout_inner_width = inner_w;
    } else if !app.log_scrollbar_visible {
        app.logs.ensure_layout(inner_w as usize, app.log_wrap);
        if inner_w >= 2 && app.logs.total_rows() > viewport {
            app.logs.ensure_layout((inner_w - 1) as usize, app.log_wrap);
            app.log_scrollbar_visible = true;
        }
    } else if inner_w >= 2 && app.logs.total_rows() <= viewport {
        app.logs.ensure_layout(inner_w as usize, app.log_wrap);
        if app.logs.total_rows() <= viewport {
            app.log_scrollbar_visible = false;
        } else {
            app.logs.ensure_layout((inner_w - 1) as usize, app.log_wrap);
        }
    }
    app.log_layout_width = app.logs.layout.width;
    let top = app.log_top_offset(viewport);
    let geom = scrollbar_geom(inner, app.logs.total_rows(), viewport, top);
    (app.log_layout_width, viewport, top, geom)
}

fn event_lines(app: &App, rows: Vec<LogRow>, inner_h: usize) -> Vec<Line<'static>> {
    if app.logs.is_empty() {
        if inner_h == 0 {
            return Vec::new();
        }
        let mut lines = vec![Line::from("no events yet - press ? for keys")];
        if inner_h > 1 {
            lines.push(Line::from("b builds target; r runs selected target/task"));
        }
        return lines;
    }
    rows.into_iter()
        .map(|row| Line::styled(row.text, log_style(row.kind, app.color)))
        .collect()
}

fn clamp_outline_scroll(app: &mut App, rows: &[Row], inner_h: usize) {
    if inner_h == 0 {
        app.outline_scroll = 0;
        return;
    }
    let max_scroll = rows.len().saturating_sub(inner_h);
    app.outline_scroll = app.outline_scroll.min(max_scroll);
}

fn pane_title(app: &App, layout: &LayoutAreas, index: usize) -> (String, Style) {
    let focus = focus_from_index(index) == app.focus;
    let prefix = if focus { "▸ " } else { "" };
    let single = if layout.mode == LayoutMode::Single {
        format!(" [{}/3]", index + 1)
    } else {
        String::new()
    };
    let title = match index {
        0 => format!("{prefix}Workspace Outline{single}"),
        1 => format!("{prefix}Details{single}"),
        _ => format!(
            "{prefix}Events ({} lines) [{}] [{}]{single}",
            app.logs.len(),
            if app.log_follow { "follow" } else { "paused" },
            if app.log_wrap { "wrap" } else { "nowrap" }
        ),
    };
    let style = if focus {
        if app.color {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().add_modifier(Modifier::BOLD)
        }
    } else {
        Style::default()
    };
    (title, style)
}

fn frame_pane(
    frame: &mut Frame,
    app: &App,
    layout: &LayoutAreas,
    index: usize,
    lines: Vec<Line<'static>>,
) {
    let rect = layout.panes[index];
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    let (title, border_style) = pane_title(app, layout, index);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(border_style)
        .title(Line::styled(title, border_style));
    let paragraph = Paragraph::new(lines).block(block);
    frame.render_widget(paragraph, rect);
}

fn render_scrollbar(frame: &mut Frame, geom: &ScrollbarGeom, color: bool) {
    let thumb_style = set_fg(Style::default(), color, Color::Cyan);
    for row in 0..geom.track.height {
        let y = geom.track.y + row;
        let in_thumb = y >= geom.thumb.y && y < geom.thumb.y + geom.thumb.height;
        let symbol = if in_thumb { "█" } else { "│" };
        let style = if in_thumb {
            thumb_style
        } else {
            Style::default()
        };
        frame.render_widget(
            Paragraph::new(Line::styled(symbol.to_string(), style)),
            Rect::new(geom.track.x, y, 1, 1),
        );
    }
}

#[allow(dead_code)]
fn prepare_details_for_mouse(app: &mut App, inner: Rect) -> Option<(usize, usize, ScrollbarGeom)> {
    if inner.width == 0 || inner.height == 0 {
        return None;
    }
    let (rows, _) = details_rows_for_inner(app, inner);
    let total = rows.len();
    let viewport = inner.height as usize;
    let max_top = total.saturating_sub(viewport);
    app.detail_scroll = app.detail_scroll.min(max_top);
    let geom = scrollbar_geom(inner, total, viewport, app.detail_scroll)?;
    Some((total, viewport, geom))
}

fn pane_scrollbar_geom(app: &mut App, layout: &LayoutAreas, pane: usize) -> Option<ScrollbarGeom> {
    let inner = layout.inner[pane];
    if inner.width == 0 || inner.height == 0 {
        return None;
    }
    match pane {
        0 => {
            let total = app.flatten_rows().len();
            let viewport = inner.height as usize;
            scrollbar_geom(inner, total, viewport, app.outline_scroll)
        }
        1 => {
            let (rows, _) = details_rows_for_inner(app, inner);
            let total = rows.len();
            let viewport = inner.height as usize;
            let offset = app.detail_scroll.min(total.saturating_sub(viewport));
            scrollbar_geom(inner, total, viewport, offset)
        }
        2 => {
            let (_width, viewport, top, _) = prepare_log_view(app, inner);
            scrollbar_geom(inner, app.logs.total_rows(), viewport, top)
        }
        _ => None,
    }
}

fn apply_scrollbar_top(app: &mut App, layout: &LayoutAreas, pane: usize, desired_top: usize) {
    let inner = layout.inner[pane];
    let viewport = inner.height as usize;
    if viewport == 0 || inner.width < 2 {
        return;
    }
    match pane {
        0 => {
            let total = app.flatten_rows().len();
            let Some(base) = scrollbar_geom(inner, total, viewport, 0) else {
                return;
            };
            let max_offset = total.saturating_sub(viewport);
            let offset = scrollbar_offset_from_top(
                desired_top,
                viewport,
                base.thumb.height as usize,
                max_offset,
            );
            app.outline_scroll = offset.min(max_offset);
        }
        1 => {
            let (rows, _) = details_rows_for_inner(app, inner);
            let total = rows.len();
            let Some(base) = scrollbar_geom(inner, total, viewport, 0) else {
                return;
            };
            let max_offset = total.saturating_sub(viewport);
            let offset = scrollbar_offset_from_top(
                desired_top,
                viewport,
                base.thumb.height as usize,
                max_offset,
            );
            app.detail_scroll = offset.min(max_offset);
        }
        2 => {
            let (_width, _viewport, _top, _) = prepare_log_view(app, inner);
            let total = app.logs.total_rows();
            let Some(base) = scrollbar_geom(inner, total, viewport, 0) else {
                return;
            };
            let max_offset = total.saturating_sub(viewport);
            let offset = scrollbar_offset_from_top(
                desired_top,
                viewport,
                base.thumb.height as usize,
                max_offset,
            );
            if offset >= max_offset {
                app.log_follow = true;
                app.log_anchor = None;
            } else {
                app.log_follow = false;
                app.log_anchor = app.logs.anchor_at_row(offset);
            }
        }
        _ => {}
    }
}

fn point_in(rect: Rect, x: u16, y: u16) -> bool {
    rect.width > 0
        && rect.height > 0
        && x >= rect.x
        && x < rect.x.saturating_add(rect.width)
        && y >= rect.y
        && y < rect.y.saturating_add(rect.height)
}

fn outline_click(
    app: &mut App,
    layout: &LayoutAreas,
    column: u16,
    row: u16,
    flags: &Flags,
    keep_filter: bool,
) {
    let inner = layout.inner[0];
    if !point_in(inner, column, row) {
        app.focus = Focus::Targets;
        return;
    }
    let rows = app.flatten_rows();
    let row_index = app.outline_scroll + (row - inner.y) as usize;
    let Some(row_data) = rows.get(row_index).cloned() else {
        return;
    };
    let col_in = column - inner.x;
    let expander_hit = col_in < 2;
    let expandable = match &row_data {
        Row::Section { .. } => true,
        Row::Node(key) => app.has_children(key),
        _ => false,
    };
    if expander_hit && expandable {
        app.focus = Focus::Targets;
        match row_data {
            Row::Section { kind, .. } => {
                app.set_selection(Selection::Section(kind), flags);
                let expanded = app.section_expanded(kind);
                app.set_section_expanded(kind, !expanded);
                app.ensure_selection_visible_layout();
            }
            Row::Node(key) => {
                app.set_selection(Selection::Node(key.clone()), flags);
                let expanded = app.node_expanded(&key);
                app.expanded.insert(key, !expanded);
                app.cancel_drag();
                app.ensure_selection_visible_layout();
            }
            _ => {}
        }
        return;
    }
    match row_data {
        Row::Section { kind, .. } => {
            app.focus = Focus::Targets;
            app.set_selection(Selection::Section(kind), flags);
            app.ensure_selection_visible_layout();
        }
        Row::Node(key) => {
            app.focus = Focus::Targets;
            app.set_selection(Selection::Node(key), flags);
            app.ensure_selection_visible_layout();
        }
        Row::Reference { raw, .. } => {
            app.focus = Focus::Targets;
            app.jump_reference_impl(&raw, flags, !keep_filter);
        }
        Row::ReferenceGroup { .. } | Row::Inert(_) => {}
    }
}

#[cfg(test)]
fn handle_mouse(app: &mut App, mouse: MouseEvent, flags: &Flags) {
    handle_mouse_at(app, mouse, flags, 0);
}

fn handle_palette_mouse(app: &mut App, mouse: &MouseEvent, flags: &Flags, now_ms: u64) {
    let Some(geom) = app.palette_popup.or_else(|| popup_geometry(app.last_area)) else {
        return;
    };
    let column = mouse.column;
    let row = mouse.row;
    match mouse.kind {
        MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
            if point_in(geom.outer, column, row) {
                if mouse.kind == MouseEventKind::ScrollUp {
                    app.palette_move(-1);
                } else {
                    app.palette_move(1);
                }
            }
        }
        MouseEventKind::Down(MouseButton::Left) => {
            if !point_in(geom.outer, column, row) {
                app.close_palette();
                return;
            }
            if !point_in(geom.inner, column, row) || row == geom.inner.y {
                return;
            }
            let viewport = (geom.inner.height as usize).saturating_sub(1);
            if viewport == 0 {
                app.set_status_error("terminal too small for action palette");
                return;
            }
            let Some(action_index) = palette_row_index(&geom, app.palette_scroll, column, row)
            else {
                return;
            };
            let filtered = palette_visible_indices(app, &app.palette_query);
            let Some(registry_index) = filtered.get(action_index).copied() else {
                return;
            };
            let action = ACTIONS[registry_index];
            if let Some(confirm) = app.palette_confirm.clone() {
                let same_clean = confirm.action_id == action.id
                    && action.id == "target.clean"
                    && matches!(&app.selection, Selection::Node(key) if key.kind == NodeKind::Target && key == &confirm.node);
                app.palette_selected = action_index.min(filtered.len() - 1);
                app.ensure_palette_selected_visible();
                if same_clean {
                    app.palette_activate(flags, now_ms);
                } else {
                    app.palette_confirm = None;
                }
                return;
            }
            app.palette_selected = action_index.min(filtered.len() - 1);
            app.ensure_palette_selected_visible();
            match app.palette_action_enabled(action.id) {
                Err(reason) => {
                    app.set_status_error(format!("action disabled: {reason}"));
                }
                Ok(()) => {
                    if action.id == "target.clean" {
                        if let Selection::Node(key) = &app.selection {
                            if key.kind == NodeKind::Target {
                                app.palette_confirm = Some(PaletteConfirm {
                                    action_id: "target.clean",
                                    node: key.clone(),
                                });
                            }
                        }
                    } else {
                        app.dispatch_palette_action(action.id, flags, now_ms);
                    }
                }
            }
        }
        _ => {}
    }
}

fn handle_mouse_at(app: &mut App, mouse: MouseEvent, flags: &Flags, now_ms: u64) {
    let column = mouse.column;
    let row = mouse.row;
    if !app.mouse_requested || app.mouse_failed {
        return;
    }
    if app.palette_open {
        handle_palette_mouse(app, &mouse, flags, now_ms);
        return;
    }
    if app.help_open {
        if let Some(geom) = app.help_popup {
            match mouse.kind {
                MouseEventKind::ScrollUp if point_in(geom.outer, column, row) => {
                    app.help_scroll = app.help_scroll.saturating_sub(1);
                }
                MouseEventKind::ScrollDown if point_in(geom.outer, column, row) => {
                    app.help_scroll = app.help_scroll.saturating_add(1);
                    app.clamp_help_scroll();
                }
                MouseEventKind::Down(MouseButton::Left) if !point_in(geom.outer, column, row) => {
                    app.help_open = false;
                    app.help_scroll = 0;
                    app.cancel_drag();
                }
                _ => {}
            }
        }
        return;
    }
    if app.filter_active {
        let Some(layout) = app.last_layout.clone() else {
            return;
        };
        match mouse.kind {
            MouseEventKind::ScrollUp if point_in(layout.panes[0], column, row) => {
                app.move_selection(-1, flags);
            }
            MouseEventKind::ScrollDown if point_in(layout.panes[0], column, row) => {
                app.move_selection(1, flags);
            }
            MouseEventKind::Down(MouseButton::Left) if point_in(layout.panes[0], column, row) => {
                outline_click(app, &layout, column, row, flags, true);
                app.focus = Focus::Targets;
                app.filter_active = false;
                app.cancel_drag();
            }
            _ => {}
        }
        return;
    }
    if !app.mouse_requested || app.mouse_failed {
        return;
    }
    if let Some(drag) = app.scroll_drag {
        match mouse.kind {
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(layout) = app.last_layout.clone() {
                    if point_in(layout.body, column, row) {
                        let inner = layout.inner[drag.pane];
                        if inner.height > 0 && inner.width > 0 {
                            let thumb_h = pane_scrollbar_geom(app, &layout, drag.pane)
                                .map(|geom| geom.thumb.height as usize)
                                .unwrap_or(1);
                            let track_h = inner.height as usize;
                            let max_top = track_h.saturating_sub(thumb_h);
                            let mouse_top = (row.saturating_sub(inner.y) as usize)
                                .saturating_sub(drag.grab_offset)
                                .min(max_top);
                            apply_scrollbar_top(app, &layout, drag.pane, mouse_top);
                        }
                    } else {
                        app.scroll_drag = None;
                    }
                }
            }
            MouseEventKind::Up(_) => {
                app.scroll_drag = None;
            }
            _ => {}
        }
        return;
    }
    if matches!(mouse.kind, MouseEventKind::Up(_)) {
        return;
    }
    if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
        if let Some(hit) = app
            .footer_hits
            .iter()
            .find(|hit| point_in(hit.rect, column, row))
            .copied()
        {
            app.cancel_drag();
            app.activate_footer_action(hit.action, flags, now_ms);
            return;
        }
    }
    let Some(layout) = app.last_layout.clone() else {
        return;
    };
    if !point_in(layout.body, column, row) {
        return;
    }
    let Some(pane) = layout
        .panes
        .iter()
        .position(|rect| point_in(*rect, column, row))
    else {
        return;
    };
    match mouse.kind {
        MouseEventKind::ScrollUp => {
            match pane {
                0 => app.move_selection(-1, flags),
                1 => {
                    let inner = layout.inner[1];
                    app.scroll_details_by(-3, inner.width, inner.height);
                }
                _ => app.scroll_logs_by(-3, layout.inner[2].height as usize),
            }
            return;
        }
        MouseEventKind::ScrollDown => {
            match pane {
                0 => app.move_selection(1, flags),
                1 => {
                    let inner = layout.inner[1];
                    app.scroll_details_by(3, inner.width, inner.height);
                }
                _ => app.scroll_logs_by(3, layout.inner[2].height as usize),
            }
            return;
        }
        MouseEventKind::Down(MouseButton::Left) => {}
        _ => return,
    }
    let inner = layout.inner[pane];
    if inner.width > 0
        && inner.height > 0
        && column == inner.x + inner.width - 1
        && row >= inner.y
        && row < inner.y + inner.height
    {
        if let Some(geom) = pane_scrollbar_geom(app, &layout, pane) {
            let track_row = (row - geom.track.y) as usize;
            let thumb_top = (geom.thumb.y - geom.track.y) as usize;
            let thumb_h = geom.thumb.height as usize;
            if track_row >= thumb_top && track_row < thumb_top + thumb_h {
                app.scroll_drag = Some(ScrollDrag {
                    pane,
                    grab_offset: track_row - thumb_top,
                });
            } else {
                let max_top = geom.track.height as usize - thumb_h;
                let desired_top = (track_row as isize - (thumb_h as isize) / 2)
                    .clamp(0, max_top as isize) as usize;
                apply_scrollbar_top(app, &layout, pane, desired_top);
            }
            return;
        }
    }
    match pane {
        0 => outline_click(app, &layout, column, row, flags, false),
        1 => {
            app.focus = Focus::Details;
            app.cancel_drag();
        }
        _ => {
            app.focus = Focus::Logs;
            app.cancel_drag();
        }
    }
}

fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    app.last_area = area;
    let Some(layout) = layout_areas(area, app.focus) else {
        return;
    };
    app.last_layout = Some(layout.clone());

    let header_lines: Vec<Line> = match layout.header.height {
        0 => Vec::new(),
        1 => vec![Line::from("PolyOrch TUI")],
        2 => vec![
            Line::from("PolyOrch TUI"),
            Line::from(format!(
                "targets: {}  tasks: {}  envs: {}",
                app.target_count(),
                app.task_count(),
                app.env_count()
            )),
        ],
        _ => vec![
            Line::from("PolyOrch TUI"),
            Line::from(format!(
                "targets: {}  tasks: {}  envs: {}",
                app.target_count(),
                app.task_count(),
                app.env_count()
            )),
            Line::from(app.execution_status()),
        ],
    };
    frame.render_widget(Paragraph::new(header_lines), layout.header);

    if layout.panes[0].width > 0 && layout.panes[0].height > 0 {
        let rows = app.flatten_rows();
        let inner = layout.inner[0];
        let inner_h = inner.height as usize;
        clamp_outline_scroll(app, &rows, inner_h);
        let geom = scrollbar_geom(inner, rows.len(), inner_h, app.outline_scroll);
        let lines = outline_lines(app);
        frame_pane(frame, app, &layout, 0, lines);
        if let Some(geom) = geom {
            render_scrollbar(frame, &geom, app.color);
        }
    }
    if layout.panes[1].width > 0 && layout.panes[1].height > 0 {
        let inner = layout.inner[1];
        let (rows, _content_width) = details_rows_for_inner(app, inner);
        let viewport = inner.height as usize;
        let max_top = rows.len().saturating_sub(viewport);
        app.detail_scroll = app.detail_scroll.min(max_top);
        let geom = scrollbar_geom(inner, rows.len(), viewport, app.detail_scroll);
        let lines: Vec<Line> = rows
            .into_iter()
            .skip(app.detail_scroll)
            .take(viewport)
            .map(Line::from)
            .collect();
        frame_pane(frame, app, &layout, 1, lines);
        if let Some(geom) = geom {
            render_scrollbar(frame, &geom, app.color);
        }
    }
    if layout.panes[2].width > 0 && layout.panes[2].height > 0 {
        let inner = layout.inner[2];
        let (_width, viewport, top, geom) = prepare_log_view(app, inner);
        let rows = app.logs.visible_rows(top, viewport);
        let lines = event_lines(app, rows, viewport);
        frame_pane(frame, app, &layout, 2, lines);
        if let Some(geom) = geom {
            render_scrollbar(frame, &geom, app.color);
        }
    }

    if let Some(status_area) = layout.footer_status {
        let prompt = modal_prompt(app);
        let (text, kind) = if let Some(prompt) = prompt {
            (prompt, StatusKind::Info)
        } else if !app.status.is_empty() {
            (sanitize_terminal_text(&app.status), app.status_kind)
        } else {
            (
                format!("ready focus: {}", focus_name(app.focus)),
                StatusKind::Info,
            )
        };
        let style = status_style(kind, app.color);
        let paragraph = Paragraph::new(Line::styled(text, style));
        frame.render_widget(paragraph, status_area);
    }
    app.footer_hits.clear();
    if let Some(hints_area) = layout.footer_hints {
        let (required, optional, leading) = footer_token_plan(app, &layout);
        let label = footer_mouse_label(hints_area.width, app.mouse_requested, app.mouse_failed);
        let render = footer_render(hints_area, &required, &optional, leading.as_deref(), label);
        app.footer_hits = render.hits;
        let clickable = app.mouse_requested && !app.mouse_failed;
        let spans: Vec<Span<'static>> = render
            .spans
            .into_iter()
            .map(|(text, action)| {
                let style = if clickable && action.is_some() {
                    Style::default().add_modifier(Modifier::UNDERLINED)
                } else {
                    Style::default()
                };
                Span::styled(text, style)
            })
            .collect();
        frame.render_widget(Paragraph::new(Line::from(spans)), hints_area);
    }

    app.help_popup = None;
    if app.help_open && !app.palette_open {
        if let Some(geom) = popup_geometry(area) {
            app.help_popup = Some(geom);
            let rows = help_wrapped_rows(geom.inner.width);
            let inner_h = geom.inner.height as usize;
            let max_top = rows.len().saturating_sub(inner_h);
            app.help_scroll = app.help_scroll.min(max_top);
            let title = if rows.len() > inner_h {
                format!("Help  {}/{}", app.help_scroll + 1, rows.len())
            } else {
                "Help".to_string()
            };
            let border_style = if app.color {
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().add_modifier(Modifier::BOLD)
            };
            let visible: Vec<Line> = rows
                .into_iter()
                .skip(app.help_scroll)
                .take(inner_h)
                .map(Line::from)
                .collect();
            let paragraph = Paragraph::new(visible).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(border_style)
                    .title(Line::styled(title, border_style)),
            );
            frame.render_widget(ratatui::widgets::Clear, geom.outer);
            frame.render_widget(paragraph, geom.outer);
        }
    }
    app.palette_popup = None;
    if app.palette_open {
        if let Some(geom) = popup_geometry(area) {
            app.palette_popup = Some(geom);
            let filtered = palette_visible_indices(app, &app.palette_query);
            if filtered.is_empty() {
                app.palette_selected = 0;
                app.palette_scroll = 0;
            }
            app.ensure_palette_selected_visible();
            let viewport = (geom.inner.height as usize).saturating_sub(1);
            let title = if app.palette_confirm.is_some() {
                "Actions (confirm)".to_string()
            } else {
                format!("Actions ({}/{})", filtered.len(), ACTIONS.len())
            };
            let prompt = sanitize_terminal_text(&palette_prompt(app));
            let mut lines: Vec<Line> = vec![Line::from(prompt)];
            if viewport > 0 {
                if filtered.is_empty() {
                    lines.push(Line::from("No matching actions"));
                } else {
                    for slot in 0..viewport {
                        let index = app.palette_scroll + slot;
                        let Some(registry_index) = filtered.get(index).copied() else {
                            break;
                        };
                        let action = ACTIONS[registry_index];
                        let marker = if index == app.palette_selected {
                            "▸ "
                        } else {
                            "  "
                        };
                        let mut text = format!("{marker}{}", action.title);
                        if let Some(shortcut) = action.shortcut {
                            text.push_str(&format!("  [{shortcut}]"));
                        }
                        if let Err(reason) = app.palette_action_enabled(action.id) {
                            text.push_str(&format!(" (disabled: {reason})"));
                        }
                        let style = if index == app.palette_selected {
                            Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD)
                        } else {
                            Style::default()
                        };
                        lines.push(Line::styled(text, style));
                    }
                }
            }
            let border_style = if app.color {
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().add_modifier(Modifier::BOLD)
            };
            let paragraph = Paragraph::new(lines).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(border_style)
                    .title(Line::styled(title, border_style)),
            );
            frame.render_widget(ratatui::widgets::Clear, geom.outer);
            frame.render_widget(paragraph, geom.outer);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyOutcome {
    Continue,
    Quit,
    Suspend,
}

fn handle_help_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Char('?') | KeyCode::Esc => app.close_help(),
        KeyCode::Down | KeyCode::Char('j') => {
            app.help_scroll = app.help_scroll.saturating_add(1);
            app.clamp_help_scroll();
        }
        KeyCode::Up | KeyCode::Char('k') => {
            app.help_scroll = app.help_scroll.saturating_sub(1);
        }
        KeyCode::PageDown => {
            app.help_scroll = app.help_scroll.saturating_add(10);
            app.clamp_help_scroll();
        }
        KeyCode::PageUp => {
            app.help_scroll = app.help_scroll.saturating_sub(10);
        }
        KeyCode::Home => app.help_scroll = 0,
        KeyCode::End => {
            app.help_scroll = usize::MAX;
            app.clamp_help_scroll();
        }
        _ => {}
    }
}

fn handle_filter_key(app: &mut App, key: KeyEvent, flags: &Flags) {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    if ctrl && matches!(key.code, KeyCode::Char('u') | KeyCode::Char('U')) {
        app.apply_filter_query(String::new());
        app.select_first_visible(flags);
        return;
    }
    match key.code {
        KeyCode::Char(ch) if !ctrl && !ch.is_control() => {
            let mut query = app.filter_query.clone();
            query.push(ch);
            app.apply_filter_query(query);
            app.select_first_visible(flags);
        }
        KeyCode::Backspace => {
            let mut query = app.filter_query.clone();
            query.pop();
            app.apply_filter_query(query);
            app.select_first_visible(flags);
        }
        KeyCode::Up => app.move_selection(-1, flags),
        KeyCode::Down => app.move_selection(1, flags),
        KeyCode::Enter => {
            app.filter_active = false;
        }
        KeyCode::Esc => {
            app.apply_filter_query(String::new());
            app.filter_active = false;
            app.select_first_visible(flags);
        }
        _ => {}
    }
}

fn handle_palette_key(app: &mut App, key: KeyEvent, flags: &Flags, now_ms: u64) {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    if ctrl && matches!(key.code, KeyCode::Char('p') | KeyCode::Char('P')) {
        app.close_palette();
        return;
    }
    if ctrl && matches!(key.code, KeyCode::Char('u') | KeyCode::Char('U')) {
        app.palette_query_changed(String::new());
        return;
    }
    match key.code {
        KeyCode::Char(ch) if !ctrl && !ch.is_control() => {
            let mut query = app.palette_query.clone();
            query.push(ch);
            app.palette_query_changed(query);
        }
        KeyCode::Backspace => {
            let mut query = app.palette_query.clone();
            query.pop();
            app.palette_query_changed(query);
        }
        KeyCode::Up => app.palette_move(-1),
        KeyCode::Down => app.palette_move(1),
        KeyCode::Enter => app.palette_activate(flags, now_ms),
        KeyCode::Esc => app.close_palette(),
        _ => {}
    }
}

fn handle_key(app: &mut App, key: KeyEvent, flags: &Flags, now_ms: u64) -> KeyOutcome {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    if ctrl && matches!(key.code, KeyCode::Char('z') | KeyCode::Char('Z')) {
        return KeyOutcome::Suspend;
    }
    let mode = app.input_mode();
    if ctrl && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C')) {
        if app.running.is_some() {
            app.request_cancel(now_ms, false);
            return KeyOutcome::Continue;
        }
        match mode {
            InputMode::Normal => return KeyOutcome::Quit,
            InputMode::Filter => {
                app.filter_active = false;
                app.apply_filter_query(String::new());
                app.select_first_visible(flags);
                return KeyOutcome::Continue;
            }
            InputMode::Help => {
                app.close_help();
                return KeyOutcome::Continue;
            }
            InputMode::Palette => {
                app.close_palette();
                return KeyOutcome::Continue;
            }
        }
    }
    match mode {
        InputMode::Help => {
            handle_help_key(app, key);
            return KeyOutcome::Continue;
        }
        InputMode::Palette => {
            handle_palette_key(app, key, flags, now_ms);
            return KeyOutcome::Continue;
        }
        InputMode::Filter => {
            handle_filter_key(app, key, flags);
            return KeyOutcome::Continue;
        }
        InputMode::Normal => {}
    }
    if key.code == KeyCode::Char('q') {
        if app.running.is_some() {
            app.request_cancel(now_ms, true);
            return KeyOutcome::Continue;
        }
        return KeyOutcome::Quit;
    }
    if key.code == KeyCode::Char('?') {
        app.open_help();
        return KeyOutcome::Continue;
    }
    if ctrl && matches!(key.code, KeyCode::Char('p') | KeyCode::Char('P')) {
        app.open_palette();
        return KeyOutcome::Continue;
    }
    if key.code == KeyCode::Char(':') {
        app.open_palette();
        return KeyOutcome::Continue;
    }
    if key.code == KeyCode::Esc {
        if !app.filter_query.is_empty() {
            app.apply_filter_query(String::new());
            app.select_first_visible(flags);
        } else {
            app.status.clear();
            app.status_kind = StatusKind::Info;
        }
        return KeyOutcome::Continue;
    }
    if ctrl && matches!(key.code, KeyCode::Char('r') | KeyCode::Char('R')) {
        app.refresh(flags);
        return KeyOutcome::Continue;
    }
    match key.code {
        KeyCode::F(5) => app.refresh(flags),
        KeyCode::Tab => {
            app.focus = focus_from_index(focus_index(app.focus) + 1);
        }
        KeyCode::BackTab => {
            app.focus = focus_from_index(focus_index(app.focus) + 2);
        }
        KeyCode::Up | KeyCode::Char('k') => match app.focus {
            Focus::Targets => app.move_selection(-1, flags),
            Focus::Details => {
                let inner = app
                    .last_layout
                    .as_ref()
                    .map(|layout| layout.inner[1])
                    .unwrap_or(Rect::new(0, 0, 30, 10));
                app.scroll_details_by(-1, inner.width, inner.height);
            }
            Focus::Logs => {
                let viewport = app.log_viewport_h();
                app.scroll_logs_by(-1, viewport);
            }
        },
        KeyCode::Down | KeyCode::Char('j') => match app.focus {
            Focus::Targets => app.move_selection(1, flags),
            Focus::Details => {
                let inner = app
                    .last_layout
                    .as_ref()
                    .map(|layout| layout.inner[1])
                    .unwrap_or(Rect::new(0, 0, 30, 10));
                app.scroll_details_by(1, inner.width, inner.height);
            }
            Focus::Logs => {
                let viewport = app.log_viewport_h();
                app.scroll_logs_by(1, viewport);
            }
        },
        KeyCode::PageUp => match app.focus {
            Focus::Targets => app.page_selection(-1, flags),
            Focus::Details => {
                let inner = app
                    .last_layout
                    .as_ref()
                    .map(|layout| layout.inner[1])
                    .unwrap_or(Rect::new(0, 0, 30, 10));
                app.scroll_details_by(-(inner.height.max(1) as isize), inner.width, inner.height);
            }
            Focus::Logs => {
                let viewport = app.log_viewport_h();
                app.scroll_logs_by(-(viewport as isize), viewport);
            }
        },
        KeyCode::PageDown => match app.focus {
            Focus::Targets => app.page_selection(1, flags),
            Focus::Details => {
                let inner = app
                    .last_layout
                    .as_ref()
                    .map(|layout| layout.inner[1])
                    .unwrap_or(Rect::new(0, 0, 30, 10));
                app.scroll_details_by(inner.height.max(1) as isize, inner.width, inner.height);
            }
            Focus::Logs => {
                let viewport = app.log_viewport_h();
                app.scroll_logs_by(viewport as isize, viewport);
            }
        },
        KeyCode::Home => match app.focus {
            Focus::Targets => app.select_edge(false, flags),
            Focus::Details => app.detail_scroll = 0,
            Focus::Logs => app.log_home(),
        },
        KeyCode::End => match app.focus {
            Focus::Targets => app.select_edge(true, flags),
            Focus::Details => {
                let inner = app
                    .last_layout
                    .as_ref()
                    .map(|layout| layout.inner[1])
                    .unwrap_or(Rect::new(0, 0, 30, 10));
                let (total, viewport) = details_geometry(app, inner);
                app.detail_scroll = total.saturating_sub(viewport);
            }
            Focus::Logs => app.log_end(),
        },
        KeyCode::Char('f') if app.focus == Focus::Logs => {
            app.toggle_log_follow();
        }
        KeyCode::Char('w') if app.focus == Focus::Logs => {
            app.toggle_log_wrap();
        }
        KeyCode::Enter | KeyCode::Char(' ') => match app.focus {
            Focus::Targets => app.toggle_expand_selected(flags),
            Focus::Details | Focus::Logs => {}
        },
        KeyCode::Right => match app.focus {
            Focus::Targets => app.set_selected_expansion(true),
            Focus::Details | Focus::Logs => {}
        },
        KeyCode::Left => match app.focus {
            Focus::Targets => app.set_selected_expansion(false),
            Focus::Details | Focus::Logs => {}
        },
        KeyCode::Char('/') => app.open_filter(),
        KeyCode::Char('x') => {
            if app.running.is_some() {
                app.request_cancel(now_ms, false);
            } else {
                app.set_status_info("no running execution");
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
            app.set_status_error(format!("force killing {} {}", job.verb, job.selector));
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
        app.set_status(
            status,
            if code == 0 {
                StatusKind::Success
            } else {
                StatusKind::Error
            },
        );
        if job.cancel.pending() && job.cancel.wants_quit() {
            return Some(if app.external_exit { 1 } else { 0 });
        }
        if job.cancel.pending() {
            app.set_status_error(format!("{verb} {selector} cancelled"));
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

fn should_redraw(
    first_draw: bool,
    event_seen: bool,
    service_changed: bool,
    timer_due: bool,
) -> bool {
    first_draw || event_seen || service_changed || timer_due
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
    let mut dirty = true;
    let mut run_started_ms: Option<u64> = None;
    let mut last_running_tick = 0u64;
    loop {
        let now_ms = clock_start.elapsed().as_millis() as u64;
        let mut event_seen = false;
        let external = TERMINATE_REQUESTED.swap(0, Ordering::SeqCst);
        if external != 0 {
            app.cancel_drag();
            if app.running.is_some() {
                app.external_exit = true;
                app.request_cancel(now_ms, true);
                event_seen = true;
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
            event_seen = true;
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
                Event::Resize(_, _) => {
                    app.on_resize();
                }
                Event::Mouse(mouse) => {
                    handle_mouse_at(app, mouse, flags, now_ms);
                }
                _ => {}
            }
        }
        if app.running.is_some() && run_started_ms.is_none() {
            run_started_ms = Some(now_ms);
            last_running_tick = now_ms;
        } else if app.running.is_none() {
            run_started_ms = None;
        }
        if suspend {
            app.cancel_drag();
            if app.running.is_some() {
                app.set_status_error("cannot suspend while execution is running; cancel first");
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
                            app.set_status_error("mouse unavailable; keyboard only");
                        }
                        let _ = terminal.clear();
                    }
                    Err(error) => return Ok(report_suspend_error(&error)),
                }
            }
            dirty = true;
        }
        let before_logs = app.logs.len();
        let before_status = app.status.clone();
        let before_running = app.running.is_some();
        if let Some(code) = service_running(app, now_ms) {
            if app.status.starts_with("force killing") {
                terminal.draw(|frame| draw(frame, app))?;
            }
            return Ok(code);
        }
        let service_changed = before_logs != app.logs.len()
            || before_status != app.status
            || before_running != app.running.is_some();
        let mut timer_due = false;
        if let Some(job) = app.running.as_ref() {
            if !job.cancel.pending() && now_ms.saturating_sub(last_running_tick) >= 250 {
                last_running_tick = now_ms;
                let elapsed_s = run_started_ms
                    .map(|started| now_ms.saturating_sub(started) / 1000)
                    .unwrap_or(0);
                let verb = job.verb;
                let selector = job.selector.clone();
                app.set_status_info(format!("running {verb} {selector} ({elapsed_s}s)"));
                timer_due = true;
            }
        }
        dirty = dirty || should_redraw(first_draw, event_seen, service_changed, timer_due);
        if first_draw || dirty {
            terminal.draw(|frame| draw(frame, app))?;
            dirty = false;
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
}

pub(crate) fn run(flags: &Flags) -> i32 {
    let mut safe_flags = flags.clone();
    safe_flags.no_subprocess_probes = true;
    let flags = &safe_flags;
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
    let doctor = query_data("doctor", None, flags).map_err(|error| render_error("doctor", &error));
    let mut app = App::from_queries_with_doctor(flags, &list, graph, doctor);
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
        app.set_status_error("mouse unavailable; keyboard only");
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
        assert!(rows
            .iter()
            .all(|row| !matches!(row, Row::Node(key) if !key.kind.is_config())));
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
            5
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
                defaulted: HashSet::new(),
                env: None,
                exec: None,
                deps: None,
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
            app.logs.entries[0].text.starts_with("error describe:"),
            "{:?}",
            app.logs
                .entries
                .iter()
                .map(|entry| entry.text.as_str())
                .collect::<Vec<_>>()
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
        let mut app = App::from_queries(
            &Flags::default(),
            &list,
            Err("error graph: POLYCH_TEST: bad \x1b[31m".to_string()),
        );
        assert_eq!(app.target_count(), 1);
        assert_eq!(app.task_count(), 1);
        assert_eq!(app.logs.len(), 1);
        assert!(!app.logs.entries[0].text.contains('\x1b'));
        assert!(app.logs.entries[0].text.contains("\\x1b[31m"));
        assert!(app.status.contains("error graph:"));
        assert!(app
            .model
            .nodes
            .contains_key(&NodeKey::new(NodeKind::Target, "alpha")));
        assert_eq!(
            app.flatten_rows()
                .iter()
                .filter(|row| matches!(row, Row::Node(key) if !key.kind.is_config()))
                .count(),
            2
        );
        let backend = ratatui::backend::TestBackend::new(80, 20);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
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
            env_ids: Vec::new(),
            deps_ids: Vec::new(),
            exec_ids: Vec::new(),
            env_count: 0,
            nodes,
            dependents_direct: HashMap::new(),
            config_meta: HashMap::new(),
            target_meta: HashMap::new(),
            active_env_ids: Vec::new(),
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
            defaulted: HashSet::new(),
            env: None,
            exec: None,
            deps: None,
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
                "platformSet: -",
                "env: -",
                "exec: -",
                "deps: -",
                "tool: -",
                "tool hint: -"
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
            defaulted: HashSet::new(),
            env: None,
            exec: None,
            deps: None,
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
                "platformSet: -",
                "env: -",
                "exec: -",
                "deps: -",
                "tool: -",
                "tool hint: -"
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
        assert!(app.logs.entries.iter().any(|entry| entry.text == "old log"));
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
        assert!(app.logs.entries[0].text.contains("error graph:"));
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
    fn log_layout_cache_incremental_append_evict_and_zero_rewrap_per_draw() {
        let mut buffer = LogBuffer::default();
        buffer.ensure_layout(10, true);
        assert_eq!(buffer.wrap_counter, 1);
        buffer.push("0123456789abc".into());
        assert_eq!(buffer.layout.line_rows.back(), Some(&2));
        assert_eq!(buffer.total_rows(), 2);
        let rewraps = buffer.wrap_counter;
        buffer.ensure_layout(10, true);
        buffer.ensure_layout(10, true);
        assert_eq!(
            buffer.wrap_counter, rewraps,
            "same geometry must not rewrap"
        );
        buffer.push("short".into());
        assert_eq!(buffer.layout.line_rows.len(), 2);
        assert_eq!(buffer.total_rows(), 3);
        assert_eq!(buffer.wrap_counter, rewraps);
        buffer.ensure_layout(5, true);
        assert_eq!(buffer.wrap_counter, rewraps + 1);
        buffer.ensure_layout(5, false);
        assert_eq!(buffer.wrap_counter, rewraps + 2);
        assert_eq!(buffer.layout.total_rows, buffer.entries.len());
        for i in 0..(MAX_LOG_LINES + 10) {
            buffer.push(format!("line-{i}"));
        }
        assert_eq!(buffer.len(), MAX_LOG_LINES);
        assert_eq!(buffer.layout.line_rows.len(), buffer.len());
        assert!(buffer
            .entries
            .iter()
            .next()
            .unwrap()
            .text
            .starts_with("line-10"));
    }

    #[test]
    fn log_buffer_retains_bounded_lines_and_bytes() {
        let mut buffer = LogBuffer::default();
        buffer.ensure_layout(40, true);
        for i in 0..(MAX_LOG_LINES + 10) {
            buffer.push(format!("line-{i}"));
        }
        assert_eq!(buffer.len(), MAX_LOG_LINES);
        assert!(buffer
            .entries
            .iter()
            .next()
            .unwrap()
            .text
            .starts_with("line-10"));
        assert_eq!(buffer.layout.line_rows.len(), MAX_LOG_LINES);
        buffer.ensure_layout(40, true);

        let mut bytes = LogBuffer::default();
        bytes.ensure_layout(40, true);
        let big = "x".repeat(1024 * 1024);
        for _ in 0..10 {
            bytes.push(big.clone());
        }
        assert!(bytes.len() <= MAX_LOG_BYTES / big.len());
        assert_eq!(bytes.len(), 8);
        assert_eq!(bytes.layout.line_rows.len(), 8);
    }

    #[test]
    fn layout_helpers_are_safe_for_tiny_and_zero_areas() {
        assert!(layout_areas(Rect::new(0, 0, 0, 0), Focus::Targets).is_none());
        assert!(layout_areas(Rect::new(0, 0, 1, 1), Focus::Targets).is_some());
        let layout = layout_areas(Rect::new(0, 0, 40, 10), Focus::Targets).unwrap();
        assert_eq!(layout.header.height, 2);
        assert_eq!(layout.body.height, 6);
        assert_eq!(layout.footer_status.unwrap().height, 1);
        assert_eq!(layout.footer_hints.unwrap().height, 1);
        assert_eq!(layout.mode, LayoutMode::Single);
        assert_eq!(layout.panes[0], Rect::new(0, 2, 40, 6));
        assert_eq!(layout.panes[1], Rect::ZERO);
        assert_eq!(layout.panes[2], Rect::ZERO);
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
        assert_eq!(app.focus, Focus::Details);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, Focus::Logs);
        press(&mut app, KeyCode::BackTab);
        assert_eq!(app.focus, Focus::Details);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, Focus::Logs);
        for i in 0..30 {
            app.logs.push(format!("line-{i}"));
        }
        app.logs.ensure_layout(40, true);
        press(&mut app, KeyCode::End);
        assert!(app.log_follow);
        press(&mut app, KeyCode::Char('k'));
        assert!(!app.log_follow);
        press(&mut app, KeyCode::Home);
        assert!(!app.log_follow);
        assert_eq!(app.log_anchor, app.logs.anchor_at_row(0));
        press(&mut app, KeyCode::End);
        assert!(app.log_follow);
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
            let mut app = sample_app();
            let backend = ratatui::backend::TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &mut app)).unwrap();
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
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let text = buffer_text(&terminal);
        assert!(text.contains("Keybindings"), "{text}");
    }

    #[test]
    fn draw_renders_empty_targets_and_events_state() {
        let mut app = app_for(list_json(&[], &[]), graph_json(&[], &[]));
        let backend = ratatui::backend::TestBackend::new(80, 20);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let text = buffer_text(&terminal);
        assert!(text.contains("Targets (0)"), "{text}");
        assert!(text.contains("Tasks (0)"), "{text}");
        assert!(text.contains("Environments (1)"), "{text}");
        assert!(text.contains("Dependencies (0)"), "{text}");
        assert!(text.contains("Execution (0)"), "{text}");
        assert!(text.contains("no events yet"), "{text}");
        assert!(text.contains("no node selected"), "{text}");
    }

    fn row_text(terminal: &Terminal<ratatui::backend::TestBackend>, row: u16) -> String {
        let buffer = terminal.backend().buffer();
        let y = row;
        let mut out = String::new();
        for x in 0..buffer.area.width {
            if let Some(cell) = buffer.cell((x, y)) {
                out.push_str(cell.symbol());
            }
        }
        out
    }

    fn row_styles(
        terminal: &Terminal<ratatui::backend::TestBackend>,
        needle: &str,
    ) -> Vec<(Color, Modifier)> {
        let buffer = terminal.backend().buffer();
        for y in 0..buffer.area.height {
            let mut text = String::new();
            let mut styles = Vec::new();
            for x in 0..buffer.area.width {
                if let Some(cell) = buffer.cell((x, y)) {
                    text.push_str(cell.symbol());
                    styles.push((cell.fg, cell.modifier));
                }
            }
            if text.contains(needle) {
                return styles;
            }
        }
        panic!("no row contains {needle:?}");
    }

    fn all_cells_no_fg(terminal: &Terminal<ratatui::backend::TestBackend>) -> bool {
        let buffer = terminal.backend().buffer();
        for y in 0..buffer.area.height {
            for x in 0..buffer.area.width {
                if let Some(cell) = buffer.cell((x, y)) {
                    if cell.fg != Color::Reset {
                        return false;
                    }
                }
            }
        }
        true
    }

    fn draw_at(app: &mut App, width: u16, height: u16) -> Terminal<ratatui::backend::TestBackend> {
        let backend = ratatui::backend::TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, app)).unwrap();
        terminal
    }

    #[test]
    fn layout_responsive_boundaries() {
        assert!(layout_areas(Rect::new(0, 0, 0, 0), Focus::Targets).is_none());
        let one = layout_areas(Rect::new(0, 0, 1, 1), Focus::Targets).unwrap();
        assert_eq!(one.header, Rect::new(0, 0, 1, 1));
        assert_eq!(one.body.height, 0);
        assert!(one.footer_status.is_none());
        assert!(one.footer_hints.is_none());

        let wide = layout_areas(Rect::new(0, 0, 96, 10), Focus::Targets).unwrap();
        assert_eq!(wide.mode, LayoutMode::Wide);
        assert_eq!(wide.header.height, 2);
        assert_eq!(wide.body.height, 6);
        assert_eq!(wide.footer_status.unwrap().height, 1);
        assert_eq!(wide.footer_hints.unwrap().height, 1);

        let compact = layout_areas(Rect::new(0, 0, 95, 10), Focus::Targets).unwrap();
        assert_eq!(compact.mode, LayoutMode::Compact);
        assert_eq!(compact.body.height, 6);

        let compact64 = layout_areas(Rect::new(0, 0, 64, 12), Focus::Targets).unwrap();
        assert_eq!(compact64.mode, LayoutMode::Compact);
        assert_eq!(compact64.header.height, 3);
        assert_eq!(compact64.body.height, 7);

        let stacked = layout_areas(Rect::new(0, 0, 63, 18), Focus::Targets).unwrap();
        assert_eq!(stacked.mode, LayoutMode::Stacked);
        assert_eq!(stacked.header.height, 3);
        assert_eq!(stacked.body.height, 13);
        assert_eq!(
            stacked.panes[0].height + stacked.panes[1].height + stacked.panes[2].height,
            stacked.body.height
        );

        let single = layout_areas(Rect::new(0, 0, 63, 12), Focus::Details).unwrap();
        assert_eq!(single.mode, LayoutMode::Single);
        assert_eq!(single.panes[1], single.body);
        assert_eq!(single.panes[0], Rect::ZERO);
        assert_eq!(single.panes[2], Rect::ZERO);

        let small = layout_areas(Rect::new(0, 0, 40, 10), Focus::Targets).unwrap();
        assert_eq!(small.mode, LayoutMode::Single);
        assert_eq!(small.header.height, 2);
        assert_eq!(small.body.height, 6);

        let two = layout_areas(Rect::new(0, 0, 40, 2), Focus::Targets).unwrap();
        assert_eq!(two.header.height, 1);
        assert_eq!(two.body.height, 0);
        assert!(two.footer_status.is_none());
        assert_eq!(two.footer_hints.unwrap().height, 1);
    }

    #[test]
    fn focus_order_and_visible_fallback_all_modes() {
        let mut app = sample_app();
        assert_eq!(app.focus, Focus::Targets);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, Focus::Details);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, Focus::Logs);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, Focus::Targets);
        press(&mut app, KeyCode::BackTab);
        assert_eq!(app.focus, Focus::Logs);
        for (width, height, mode) in [
            (100, 30, LayoutMode::Wide),
            (70, 20, LayoutMode::Compact),
            (50, 20, LayoutMode::Stacked),
            (40, 10, LayoutMode::Single),
        ] {
            for focus in [Focus::Targets, Focus::Details, Focus::Logs] {
                let layout = layout_areas(Rect::new(0, 0, width, height), focus).unwrap();
                assert_eq!(layout.mode, mode);
                let index = focus_index(focus);
                assert!(layout.panes[index].width > 0 && layout.panes[index].height > 0);
                if mode == LayoutMode::Single {
                    for (other, pane) in layout.panes.iter().enumerate() {
                        if other != index {
                            assert_eq!(*pane, Rect::ZERO);
                        }
                    }
                }
            }
        }
        app.focus = Focus::Details;
        let terminal = draw_at(&mut app, 40, 10);
        let text = buffer_text(&terminal);
        assert!(text.contains("Details"), "{text}");
        assert!(text.contains("selector: target:alpha"), "{text}");
        assert!(!text.contains("Workspace Outline"), "{text}");
    }

    #[test]
    fn focus_title_prefix_and_style_cells() {
        let mut app = sample_app();
        app.color = true;
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(text.contains("▸ Workspace Outline"), "{text}");
        let buffer = terminal.backend().buffer();
        let corner = buffer.cell((0, 3)).unwrap();
        assert_eq!(corner.fg, Color::Cyan);
        assert!(corner.modifier.contains(Modifier::BOLD));
        let details_title = row_text(&terminal, 3);
        assert!(details_title.contains("Details"), "{details_title}");
        assert!(!details_title.contains("▸ Details"), "{details_title}");
    }

    #[test]
    fn draw_color_and_no_color_cells_and_tokens() {
        let mut app = sample_app();
        app.color = true;
        app.logs.push("error e: boom".into());
        app.logs.push("stderr: warn".into());
        app.logs.push("run success: yes".into());
        app.states
            .insert(NodeKey::new(NodeKind::Target, "beta"), NodeState::Ok);
        app.set_status_success("done ok");
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        for token in [
            "error e: boom",
            "stderr: warn",
            "run success: yes",
            "beta [ok]",
            "done ok",
        ] {
            assert!(text.contains(token), "missing {token:?} in:\n{text}");
        }
        let buffer = terminal.backend().buffer();
        let mut saw_red = false;
        let mut saw_yellow = false;
        let mut saw_green = false;
        for y in 0..buffer.area.height {
            for x in 0..buffer.area.width {
                if let Some(cell) = buffer.cell((x, y)) {
                    saw_red |= cell.fg == Color::Red;
                    saw_yellow |= cell.fg == Color::Yellow;
                    saw_green |= cell.fg == Color::Green;
                }
            }
        }
        assert!(
            saw_red && saw_yellow && saw_green,
            "missing semantic colors"
        );
        let has_selected = (0..30).any(|y| {
            (0..100).any(|x| {
                terminal
                    .backend()
                    .buffer()
                    .cell((x, y))
                    .map(|cell| {
                        cell.modifier.contains(Modifier::REVERSED)
                            && cell.modifier.contains(Modifier::BOLD)
                    })
                    .unwrap_or(false)
            })
        });
        assert!(has_selected, "selected row not reversed+bold");

        app.color = false;
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        for token in [
            "error e: boom",
            "stderr: warn",
            "run success: yes",
            "beta [ok]",
            "▸ Workspace Outline",
        ] {
            assert!(text.contains(token), "missing {token:?} in:\n{text}");
        }
        assert!(
            all_cells_no_fg(&terminal),
            "no-color still emitted fg colors"
        );
        let error_styles = row_styles(&terminal, "error e: boom");
        assert!(
            error_styles
                .iter()
                .any(|(_, modifier)| modifier.contains(Modifier::BOLD)),
            "error event not bold in no-color"
        );
        let status_styles = row_styles(&terminal, "done ok");
        assert!(
            status_styles
                .iter()
                .any(|(_, modifier)| modifier.contains(Modifier::BOLD)),
            "success status not bold in no-color"
        );
        let has_selected = (0..30).any(|y| {
            (0..100).any(|x| {
                terminal
                    .backend()
                    .buffer()
                    .cell((x, y))
                    .map(|cell| {
                        cell.modifier.contains(Modifier::REVERSED)
                            && cell.modifier.contains(Modifier::BOLD)
                    })
                    .unwrap_or(false)
            })
        });
        assert!(has_selected, "no-color selected row not reversed+bold");
    }

    #[test]
    fn footer_status_and_hints_persist_together() {
        let mut app = sample_app();
        app.set_status_error("boom");
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(text.contains("boom"), "{text}");
        assert!(text.contains("Tab focus"), "{text}");
        assert!(text.contains("? help"), "{text}");
        assert!(text.contains("q quit"), "{text}");
        let hints = row_text(&terminal, 29);
        assert!(hints.trim_end().ends_with("mouse:on"), "{hints:?}");
    }

    #[test]
    fn status_lifetime_and_modal_prompt_priority() {
        let flags = workspace_flags("status-life", "");
        let mut app = sample_app();
        app.set_status_error("boom");
        draw_at(&mut app, 100, 30);
        press_with(&mut app, KeyCode::Char('j'), &flags);
        assert_eq!(app.status, "boom", "selection cleared status");
        app.help_open = true;
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(text.contains("help: j/k scroll"), "{text}");
        assert!(
            !text.contains("boom"),
            "stored status not overlaid:\n{text}"
        );
        app.help_open = false;
        let terminal = draw_at(&mut app, 100, 30);
        assert!(buffer_text(&terminal).contains("boom"));
        app.filter_active = true;
        app.filter_query = "abc".into();
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(text.contains("filter: abc_"), "{text}");
        assert!(text.contains("Enter apply"), "{text}");
        press_with(&mut app, KeyCode::Esc, &flags);
        assert!(!app.filter_active);
        assert_eq!(app.status, "boom", "filter Esc cleared stored status");
        let terminal = draw_at(&mut app, 100, 30);
        assert!(buffer_text(&terminal).contains("boom"));
        press_with(&mut app, KeyCode::Esc, &flags);
        assert!(app.status.is_empty());
    }

    #[test]
    fn footer_mouse_label_pinned_and_hints_tokens_fit() {
        assert_eq!(footer_mouse_label(100, true, false), Some("mouse:on"));
        assert_eq!(
            footer_mouse_label(100, false, false),
            Some("mouse:off (--no-mouse)")
        );
        assert_eq!(
            footer_mouse_label(100, true, true),
            Some("mouse:unavailable (keys)")
        );
        assert_eq!(footer_mouse_label(60, true, false), Some("m:on"));
        assert_eq!(footer_mouse_label(40, false, false), Some("m:off"));
        assert_eq!(footer_mouse_label(40, true, true), Some("m:unavail"));
        assert_eq!(footer_mouse_label(15, true, false), None);

        let required = vec![
            "Tab focus".to_string(),
            "? help".to_string(),
            "q quit".to_string(),
        ];
        let optional = vec![
            "j/k select".to_string(),
            "b/t/p/r/c run".to_string(),
            "/ filter".to_string(),
            "F5 refresh".to_string(),
        ];
        let line = footer_hints(100, &required, &optional, None, Some("mouse:on"));
        assert!(line.ends_with("mouse:on"), "{line}");
        assert_eq!(line.len(), 100, "{line:?}");
        for token in ["Tab focus", "? help", "q quit"] {
            assert!(line.contains(token), "{line:?}");
        }
        let compact = footer_hints(60, &required, &optional, None, Some("m:on"));
        assert!(compact.ends_with("m:on"), "{compact}");
        assert_eq!(compact.len(), 60, "{compact:?}");
        assert!(compact.contains("Tab focus"));
        let small_req = vec![
            "Tab".to_string(),
            "? help".to_string(),
            "q quit".to_string(),
        ];
        let small = footer_hints(40, &small_req, &[], None, Some("m:on"));
        assert!(small.ends_with("m:on"), "{small}");
        assert_eq!(small.len(), 40, "{small:?}");
        for token in ["Tab", "? help", "q quit"] {
            assert!(small.contains(token), "{small:?}");
        }
        let narrow = footer_hints(12, &small_req, &[], None, None);
        assert!(narrow.len() <= 12, "{narrow:?}");
        assert_eq!(footer_hints(0, &small_req, &[], None, Some("m:on")), "");
    }

    #[test]
    fn footer_shows_action_names_and_clickable_hits() {
        let mut app = sample_app();
        app.color = false;
        let terminal = draw_at(&mut app, 100, 30);
        let hints = row_text(&terminal, 29);
        for token in [
            "Tab focus",
            "Actions Ctrl-P",
            "? help",
            "q quit",
            "Build b",
            "Test t",
            "Run r",
            "Filter /",
            "mouse:on",
        ] {
            assert!(hints.contains(token), "missing {token:?} in {hints:?}");
        }
        assert!(!hints.contains("b/t/p/r/c"), "{hints:?}");
        let actions: Vec<FooterAction> = app.footer_hits.iter().map(|hit| hit.action).collect();
        assert!(actions.contains(&FooterAction::Palette));
        assert!(actions.contains(&FooterAction::Action("target.build")));
        assert!(actions.contains(&FooterAction::Action("view.filter")));
        let styles = row_styles(&terminal, "Build b");
        let start = hints.find("Build b").unwrap();
        assert!(
            styles[start..start + "Build b".len()]
                .iter()
                .any(|(_, modifier)| modifier.contains(Modifier::UNDERLINED)),
            "clickable footer action not underlined"
        );
        let mut compact = sample_app();
        let terminal = draw_at(&mut compact, 40, 12);
        let compact_hints = row_text(&terminal, 11);
        assert!(
            compact_hints.contains("Actions ^P"),
            "compact footer missing Actions: {compact_hints:?}"
        );
        assert!(compact
            .footer_hits
            .iter()
            .any(|hit| hit.action == FooterAction::Palette));
    }

    #[test]
    fn footer_click_dispatches_actions_and_opens_palette() {
        let mut flags = workspace_flags("footer-click", "");
        flags.dry_run = true;
        let mut app = sample_app();
        let _ = draw_at(&mut app, 100, 30);
        let palette_hit = app
            .footer_hits
            .iter()
            .find(|hit| hit.action == FooterAction::Palette)
            .copied()
            .expect("palette hit");
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                palette_hit.rect.x,
                palette_hit.rect.y,
            ),
            &flags,
            0,
        );
        assert!(app.palette_open);

        app.close_palette();
        let _ = draw_at(&mut app, 100, 30);
        let build_hit = app
            .footer_hits
            .iter()
            .find(|hit| hit.action == FooterAction::Action("target.build"))
            .copied()
            .expect("build hit");
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                build_hit.rect.x + 1,
                build_hit.rect.y,
            ),
            &flags,
            0,
        );
        let job = app.running.as_ref().expect("build dispatched");
        assert_eq!(job.verb, "build");
        assert_eq!(job.selector, "target:alpha");
        drain_running(&mut app);

        let _ = draw_at(&mut app, 100, 30);
        let filter_hit = app
            .footer_hits
            .iter()
            .find(|hit| hit.action == FooterAction::Action("view.filter"))
            .copied()
            .expect("filter hit");
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                filter_hit.rect.x,
                filter_hit.rect.y,
            ),
            &flags,
            0,
        );
        assert!(app.filter_active);

        let mut config = config_app();
        config.set_selection(
            Selection::Node(NodeKey::new(NodeKind::Env, "dev")),
            &Flags::default(),
        );
        let _ = draw_at(&mut config, 100, 30);
        let build_hit = config
            .footer_hits
            .iter()
            .find(|hit| hit.action == FooterAction::Action("target.build"))
            .copied()
            .expect("config build hit");
        handle_mouse_at(
            &mut config,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                build_hit.rect.x,
                build_hit.rect.y,
            ),
            &flags,
            0,
        );
        assert!(
            config.status.contains("read-only config node selected"),
            "{}",
            config.status
        );
        assert!(config.running.is_none());

        let mut no_mouse = sample_app();
        no_mouse.mouse_requested = false;
        let _ = draw_at(&mut no_mouse, 100, 30);
        let build_hit = no_mouse
            .footer_hits
            .iter()
            .find(|hit| hit.action == FooterAction::Action("target.build"))
            .copied()
            .expect("no-mouse build hit");
        handle_mouse_at(
            &mut no_mouse,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                build_hit.rect.x,
                build_hit.rect.y,
            ),
            &flags,
            0,
        );
        assert!(no_mouse.running.is_none());
        assert!(!no_mouse.palette_open);
    }

    #[test]
    fn palette_orders_context_actions_first() {
        let mut app = app_for(
            list_json(&["alpha"], &["build"]),
            graph_json(&[("target", "alpha", &[]), ("task", "build", &[])], &[]),
        );
        app.set_selection(
            Selection::Node(NodeKey::new(NodeKind::Task, "build")),
            &Flags::default(),
        );
        app.open_palette();
        let ids: Vec<&str> = palette_visible_indices(&app, "")
            .into_iter()
            .map(|index| ACTIONS[index].id)
            .collect();
        assert_eq!(ids.first(), Some(&"task.run"));
        assert!(
            ids.iter().position(|id| *id == "target.build").unwrap()
                > ids.iter().position(|id| *id == "view.filter").unwrap()
        );

        let mut config = config_app();
        config.set_selection(
            Selection::Node(NodeKey::new(NodeKind::Env, "dev")),
            &Flags::default(),
        );
        config.open_palette();
        let ids: Vec<&str> = palette_visible_indices(&config, "")
            .into_iter()
            .map(|index| ACTIONS[index].id)
            .collect();
        assert_eq!(ids.first(), Some(&"view.refresh"));
        assert!(
            ids.iter().position(|id| *id == "target.build").unwrap()
                > ids.iter().position(|id| *id == "help.show").unwrap()
        );

        let target_app = sample_app();
        assert_eq!(
            palette_visible_indices(&target_app, ""),
            palette_filtered_indices("")
        );
    }

    #[test]
    fn help_scrolls_resets_clamps_on_resize() {
        let mut app = sample_app();
        press(&mut app, KeyCode::Char('?'));
        assert!(app.help_open);
        let _ = draw_at(&mut app, 40, 10);
        press(&mut app, KeyCode::End);
        let small_max = app.help_scroll;
        assert!(small_max > 0);
        let _ = draw_at(&mut app, 100, 30);
        assert!(app.help_scroll <= small_max);
        let large_max = app.help_scroll;
        let _ = draw_at(&mut app, 40, 10);
        press(&mut app, KeyCode::End);
        assert!(app.help_scroll > large_max);
        let _ = draw_at(&mut app, 100, 30);
        assert_eq!(app.help_scroll, large_max);
        press(&mut app, KeyCode::Char('?'));
        assert!(!app.help_open);
        assert_eq!(app.help_scroll, 0);
        press(&mut app, KeyCode::Char('?'));
        assert_eq!(app.help_scroll, 0);
    }

    #[test]
    fn empty_state_hints_for_targets_tasks_filter_and_events() {
        let mut app = app_for(list_json(&[], &[]), graph_json(&[], &[]));
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        for token in [
            "Targets (0)",
            "Tasks (0)",
            "Environments (1)",
            "Dependencies (0)",
            "Execution (0)",
            "no events yet - press ? for keys",
            "no node selected",
        ] {
            assert!(text.contains(token), "missing {token:?} in:\n{text}");
        }
        let terminal = draw_at(&mut app, 220, 30);
        assert!(buffer_text(&terminal).contains("b builds target; r runs selected target/task"));
        app.filter_query = "zzz".into();
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(text.contains("Targets (0/0)"), "{text}");
        assert!(text.contains("Tasks (0/0)"), "{text}");
        assert!(text.contains("no matches"), "{text}");
    }

    #[test]
    fn dirty_draw_not_enabled_by_idle_poll() {
        assert!(!should_redraw(false, false, false, false));
        assert!(should_redraw(true, false, false, false));
        assert!(should_redraw(false, true, false, false));
        assert!(should_redraw(false, false, true, false));
        assert!(should_redraw(false, false, false, true));
    }

    #[test]
    fn force_deadline_renders_notice_before_exit() {
        let _serial = crate::tui_exec::test_serial_lock();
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
        app.request_cancel(0, false);
        assert_eq!(service_running(&mut app, 6000), Some(1));
        assert!(app.status.starts_with("force killing build target:beta"));
        let terminal = draw_at(&mut app, 100, 30);
        assert!(buffer_text(&terminal).contains("force killing build target:beta"));
    }

    fn mouse_event(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    fn many_targets_app(count: usize) -> App {
        let ids: Vec<String> = (0..count).map(|i| format!("t{i:02}")).collect();
        let list = serde_json::json!({"targets": ids, "tasks": [], "envs": ["dev"]});
        let nodes: Vec<Value> = ids
            .iter()
            .map(|id| serde_json::json!({"kind": "target", "id": id, "needs": []}))
            .collect();
        let graph = serde_json::json!({"nodes": nodes, "edges": []});
        app_for(list, graph)
    }

    fn outline_expand_app(count: usize) -> App {
        let ids: Vec<String> = (0..count).map(|i| format!("t{i:02}")).collect();
        let list = serde_json::json!({"targets": ids, "tasks": [], "envs": ["dev"]});
        let mut nodes = Vec::new();
        let mut edges = Vec::new();
        for (index, id) in ids.iter().enumerate() {
            let needs: Vec<&str> = if index == 0 {
                Vec::new()
            } else {
                vec!["target:t00"]
            };
            nodes.push(serde_json::json!({"kind": "target", "id": id, "needs": needs}));
            if index > 0 {
                edges.push(serde_json::json!({"from": format!("target:{id}"), "to": "target:t00"}));
            }
        }
        app_for(list, serde_json::json!({"nodes": nodes, "edges": edges}))
    }

    fn many_needs_app() -> App {
        let mut ids = vec!["aaa".to_string()];
        for i in 0..80 {
            ids.push(format!("t{i:03}"));
        }
        let list = serde_json::json!({"targets": ids, "tasks": [], "envs": ["dev"]});
        let needs: Vec<String> = ids[1..].iter().map(|id| format!("target:{id}")).collect();
        let mut nodes = Vec::new();
        let mut edges = Vec::new();
        nodes.push(serde_json::json!({"kind": "target", "id": "aaa", "needs": needs}));
        for id in &ids[1..] {
            nodes.push(serde_json::json!({"kind": "target", "id": id, "needs": []}));
            edges.push(serde_json::json!({"from": "target:aaa", "to": format!("target:{id}")}));
        }
        app_for(list, serde_json::json!({"nodes": nodes, "edges": edges}))
    }

    #[test]
    fn wrap_line_display_width_cjk_emoji_combining_and_edge_cases() {
        assert_eq!(wrap_line_display("", 4, true), vec![""]);
        assert_eq!(wrap_line_display("abcdef", 4, true), vec!["abcd", "ef"]);
        assert_eq!(wrap_line_display("abcdef", 4, false), vec!["abcdef"]);
        let cjk = wrap_line_display("\u{4f60}\u{597d}\u{4e16}\u{754c}", 4, true);
        assert_eq!(cjk, vec!["\u{4f60}\u{597d}", "\u{4e16}\u{754c}"]);
        assert!(cjk.iter().all(|row| display_width(row) <= 4));
        let emoji = wrap_line_display("a😀b", 3, true);
        assert_eq!(emoji, vec!["a😀", "b"]);
        assert!(emoji.iter().all(|row| display_width(row) <= 3));
        assert_eq!(wrap_line_display("e\u{0301}x", 2, true), vec!["e\u{0301}x"]);
        let leading = wrap_line_display("\u{200b}ab", 1, true);
        assert_eq!(leading, vec!["\u{200b}a", "b"]);
        assert_eq!(
            wrap_line_display("a\u{4f60}", 2, true),
            vec!["a", "\u{4f60}"]
        );
        assert_eq!(wrap_line_display("\u{4f60}", 1, true), vec!["\u{4f60}"]);
        assert_eq!(wrap_line_display("a\tb", 2, true), vec!["a ", "b"]);
        assert_eq!(wrap_line_display("a\tb", 4, false), vec!["a b"]);
        for row in wrap_line_display("a\u{4f60}b😀c", 2, true) {
            assert!(
                display_width(&row) <= 2 || row.chars().count() == 1,
                "{row:?}"
            );
        }
        let backend = ratatui::backend::TestBackend::new(4, 1);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                frame.render_widget(Paragraph::new("\u{4f60}\u{597d}"), Rect::new(0, 0, 4, 1))
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer.cell((0, 0)).unwrap().symbol(), "\u{4f60}");
        assert_eq!(buffer.cell((2, 0)).unwrap().symbol(), "\u{597d}");
    }

    #[test]
    fn log_follow_paused_anchor_survives_append_eviction_and_resize() {
        let mut app = sample_app();
        for i in 0..50 {
            app.logs.push(format!("line-{i}"));
        }
        app.logs.ensure_layout(20, true);
        let anchor = app.logs.anchor_at_row(21).unwrap();
        assert_eq!(anchor.line_id, app.logs.entries[21].id);
        assert_eq!(anchor.row_in_line, 0);
        app.log_follow = false;
        app.log_anchor = Some(anchor);
        assert_eq!(app.log_top_offset(24), 21);
        for i in 0..5 {
            app.logs.push(format!("new-{i}"));
        }
        assert_eq!(app.log_top_offset(24), 21);
        let rows = app.logs.visible_rows(21, 3);
        assert_eq!(rows[0].text, "line-21");
        for i in 0..MAX_LOG_LINES {
            app.logs.push(format!("evict-{i}"));
        }
        assert!(app
            .logs
            .entries
            .iter()
            .all(|entry| entry.id != anchor.line_id));
        assert_eq!(app.logs.row_index_for_anchor(anchor), 0);
        assert_eq!(app.log_top_offset(24), 0);
        let rows = app.logs.visible_rows(0, 1);
        assert!(rows[0].text.starts_with("evict-"));

        let mut buffer = LogBuffer::default();
        buffer.ensure_layout(10, true);
        buffer.push("0123456789ABCDEF".into());
        let anchor = buffer.anchor_at_row(1).unwrap();
        assert_eq!(anchor.row_in_line, 1);
        assert_eq!(buffer.row_index_for_anchor(anchor), 1);
        buffer.ensure_layout(5, true);
        assert_eq!(buffer.row_index_for_anchor(anchor), 1);
        let clamped = LogAnchor {
            line_id: anchor.line_id,
            row_in_line: 5,
        };
        assert_eq!(buffer.row_index_for_anchor(clamped), 3);
    }

    #[test]
    fn log_wrap_toggle_clamps_anchor_and_indicators() {
        let mut app = sample_app();
        for i in 0..30 {
            app.logs.push(format!("line-{i}"));
        }
        let _ = draw_at(&mut app, 100, 30);
        app.focus = Focus::Logs;
        press(&mut app, KeyCode::Char('k'));
        assert!(!app.log_follow);
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(text.contains("[paused]"), "{text}");
        assert!(text.contains("[wrap]"), "{text}");
        press(&mut app, KeyCode::Char('w'));
        assert_eq!(app.status, "log wrap off");
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(text.contains("[nowrap]"), "{text}");
        press(&mut app, KeyCode::Char('w'));
        assert_eq!(app.status, "log wrap on");
        let terminal = draw_at(&mut app, 100, 30);
        assert!(buffer_text(&terminal).contains("[wrap]"));

        let mut clamp_app = sample_app();
        clamp_app.logs.ensure_layout(10, true);
        clamp_app.logs.push("0123456789ABCDEF".into());
        let anchor = clamp_app.logs.anchor_at_row(1).unwrap();
        clamp_app.log_follow = false;
        clamp_app.log_anchor = Some(anchor);
        clamp_app.log_layout_width = 10;
        clamp_app.log_wrap = true;
        clamp_app.toggle_log_wrap();
        assert!(!clamp_app.log_wrap);
        assert_eq!(clamp_app.log_anchor.unwrap().row_in_line, 0);
    }

    #[test]
    fn details_scroll_wraps_clamps_and_resets_on_selection() {
        let mut app = many_needs_app();
        app.focus = Focus::Details;
        let _ = draw_at(&mut app, 100, 30);
        let inner = app.last_layout.as_ref().unwrap().inner[1];
        let (total, viewport) = details_geometry(&app, inner);
        let max_top = total.saturating_sub(viewport);
        assert!(
            max_top > 0,
            "fixture details must overflow: {total}/{viewport}"
        );
        press(&mut app, KeyCode::End);
        assert_eq!(app.detail_scroll, max_top);
        press(&mut app, KeyCode::PageDown);
        assert_eq!(app.detail_scroll, max_top);
        press(&mut app, KeyCode::Home);
        assert_eq!(app.detail_scroll, 0);
        press(&mut app, KeyCode::Char('j'));
        assert_eq!(app.detail_scroll, 1);
        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, Focus::Targets);
        press(&mut app, KeyCode::Char('j'));
        assert_eq!(
            app.detail_scroll, 0,
            "selection change resets details scroll"
        );

        app.focus = Focus::Details;
        let _ = draw_at(&mut app, 40, 10);
        press(&mut app, KeyCode::End);
        let big_scroll = app.detail_scroll;
        let _ = draw_at(&mut app, 100, 30);
        assert!(app.detail_scroll <= big_scroll);
        let inner = app.last_layout.as_ref().unwrap().inner[1];
        let (total, viewport) = details_geometry(&app, inner);
        assert!(app.detail_scroll <= total.saturating_sub(viewport));
    }

    #[test]
    fn large_log_5000_lines_responsive_below_budget() {
        let mut buffer = LogBuffer::default();
        let text = "x".repeat(120);
        let started = std::time::Instant::now();
        buffer.ensure_layout(1, true);
        for i in 0..5000 {
            buffer.push(format!("{i:04}{text}"));
        }
        assert_eq!(buffer.layout.line_rows.len(), 5000);
        assert!(buffer.total_rows() > 500_000);
        let rows = buffer.visible_rows(590_000, 10);
        assert_eq!(rows.len(), 10);
        assert!(rows.iter().all(|row| display_width(&row.text) <= 1));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(3),
            "width=1 cache too slow: {:?}",
            started.elapsed()
        );

        let mut app = sample_app();
        for i in 0..5000 {
            app.logs.push(format!("line-{i:04} {}", "y".repeat(80)));
        }
        app.focus = Focus::Logs;
        let draw_started = std::time::Instant::now();
        let _ = draw_at(&mut app, 100, 30);
        let first_draw = draw_started.elapsed();
        let rewraps = app.logs.wrap_counter;
        let second_started = std::time::Instant::now();
        let _ = draw_at(&mut app, 100, 30);
        let second_draw = second_started.elapsed();
        assert_eq!(
            rewraps, app.logs.wrap_counter,
            "draw rewrapped unchanged log"
        );
        assert!(app.logs.layout.line_rows.len() <= 5000);
        assert!(
            first_draw < std::time::Duration::from_secs(3),
            "large log first draw too slow: {first_draw:?}"
        );
        assert!(
            second_draw < std::time::Duration::from_secs(1),
            "large log redraw too slow: {second_draw:?}"
        );
    }

    #[test]
    fn outline_hit_test_respects_scroll_offset_and_expansion_and_expander() {
        let mut app = outline_expand_app(30);
        let _ = draw_at(&mut app, 100, 30);
        let inner = app.last_layout.as_ref().unwrap().inner[0];
        app.outline_scroll = 5;
        let _ = draw_at(&mut app, 100, 30);
        assert_eq!(app.outline_scroll, 5);
        let rows = app.flatten_rows();
        let first_visible = rows[5].clone();
        assert!(matches!(first_visible, Row::Node(_)));
        handle_mouse(
            &mut app,
            mouse_event(MouseEventKind::Down(MouseButton::Left), inner.x, inner.y),
            &Flags::default(),
        );
        let t04 = NodeKey::new(NodeKind::Target, "t04");
        assert_eq!(app.selection, Selection::Node(t04.clone()));
        assert!(app.node_expanded(&t04));
        let rows = app.flatten_rows();
        let node_row_index = rows
            .iter()
            .enumerate()
            .skip(app.outline_scroll)
            .find(|(_, row)| matches!(row, Row::Node(_)))
            .map(|(index, _)| index)
            .unwrap();
        let row_y = inner.y + (node_row_index - app.outline_scroll) as u16;
        let node_key = match &rows[node_row_index] {
            Row::Node(key) => key.clone(),
            _ => unreachable!(),
        };
        handle_mouse(
            &mut app,
            mouse_event(MouseEventKind::Down(MouseButton::Left), inner.x + 5, row_y),
            &Flags::default(),
        );
        assert_eq!(app.selection, Selection::Node(node_key));
        let rows = app.flatten_rows();
        let group_index = rows
            .iter()
            .enumerate()
            .find(|(index, row)| {
                *index >= app.outline_scroll && matches!(row, Row::ReferenceGroup { .. })
            })
            .map(|(index, _)| index);
        if let Some(group_index) = group_index {
            let before = app.selection.clone();
            let group_y = inner.y + (group_index - app.outline_scroll) as u16;
            handle_mouse(
                &mut app,
                mouse_event(
                    MouseEventKind::Down(MouseButton::Left),
                    inner.x + 6,
                    group_y,
                ),
                &Flags::default(),
            );
            assert_eq!(
                app.selection, before,
                "display-only group changed selection"
            );
        }
        let rows = app.flatten_rows();
        let reference_index = rows
            .iter()
            .enumerate()
            .find(|(index, row)| {
                *index >= app.outline_scroll && matches!(row, Row::Reference { .. })
            })
            .map(|(index, _)| index);
        if let Some(reference_index) = reference_index {
            let reference_y = inner.y + (reference_index - app.outline_scroll) as u16;
            handle_mouse(
                &mut app,
                mouse_event(
                    MouseEventKind::Down(MouseButton::Left),
                    inner.x + 8,
                    reference_y,
                ),
                &Flags::default(),
            );
            assert_eq!(
                app.selection,
                Selection::Node(NodeKey::new(NodeKind::Target, "t00"))
            );
        }
    }

    #[test]
    fn scrollbar_geometry_thumb_track_drag_and_track_click() {
        assert_eq!(round_half_up(45, 10), 5);
        assert_eq!(round_half_up(44, 10), 4);
        let inner = Rect::new(1, 4, 22, 10);
        assert!(scrollbar_geom(inner, 10, 10, 0).is_none());
        assert!(scrollbar_geom(inner, 100, 0, 0).is_none());
        assert!(scrollbar_geom(Rect::new(1, 4, 1, 10), 100, 10, 0).is_none());
        let geom = scrollbar_geom(inner, 100, 10, 45).unwrap();
        assert_eq!(geom.track, Rect::new(22, 4, 1, 10));
        assert_eq!(geom.thumb.height, 1);
        assert_eq!(geom.thumb.y, 9);
        let max_offset = 90usize;
        let mut offsets = Vec::new();
        for offset in [0usize, 1, 5, 45, 89, 90, 200] {
            let g = scrollbar_geom(inner, 100, 10, offset).unwrap();
            let top = (g.thumb.y - g.track.y) as usize;
            let back = scrollbar_offset_from_top(top, 10, 1, max_offset);
            let g2 = scrollbar_geom(inner, 100, 10, back).unwrap();
            let top2 = (g2.thumb.y - g2.track.y) as usize;
            assert!(top.abs_diff(top2) <= 1, "top {top} -> {back} -> {top2}");
            let quantization = max_offset.div_ceil(10);
            assert!(
                back.abs_diff(offset.min(max_offset)) <= quantization,
                "offset {offset} -> top {top} -> {back} exceeds quantization"
            );
            offsets.push(top);
        }
        assert_eq!(offsets[0], 0);
        assert_eq!(offsets[5], 9);
        let single = scrollbar_geom(Rect::new(1, 4, 5, 1), 5, 1, 0).unwrap();
        assert_eq!(single.thumb.height, 1);
        assert_eq!(single.thumb.y, 4);
        assert_eq!(scrollbar_offset_from_top(0, 1, 1, 4), 0);

        let mut app = many_targets_app(31);
        let _ = draw_at(&mut app, 100, 30);
        let layout = app.last_layout.clone().unwrap();
        let inner = layout.inner[0];
        let total = app.flatten_rows().len();
        let geom = scrollbar_geom(inner, total, inner.height as usize, 0).unwrap();
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                geom.track.x,
                geom.track.y + 2,
            ),
            &Flags::default(),
        );
        assert_eq!(
            app.scroll_drag,
            Some(ScrollDrag {
                pane: 0,
                grab_offset: 2
            })
        );
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Drag(MouseButton::Left),
                geom.track.x,
                geom.track.y + 8,
            ),
            &Flags::default(),
        );
        let expected = scrollbar_offset_from_top(
            6,
            inner.height as usize,
            geom.thumb.height as usize,
            total.saturating_sub(inner.height as usize),
        );
        assert_eq!(app.outline_scroll, expected);
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Up(MouseButton::Left),
                geom.track.x,
                geom.track.y + 8,
            ),
            &Flags::default(),
        );
        assert!(app.scroll_drag.is_none());
        let current =
            scrollbar_geom(inner, total, inner.height as usize, app.outline_scroll).unwrap();
        let track_bottom = geom.track.y + geom.track.height - 1;
        assert!(track_bottom >= current.thumb.y + current.thumb.height);
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                geom.track.x,
                track_bottom,
            ),
            &Flags::default(),
        );
        assert_eq!(app.outline_scroll, total - inner.height as usize);
    }

    #[test]
    fn scrollbar_hit_priority_blocks_row_selection() {
        let mut app = many_targets_app(31);
        let _ = draw_at(&mut app, 100, 30);
        app.focus = Focus::Details;
        let _ = draw_at(&mut app, 100, 30);
        let layout = app.last_layout.clone().unwrap();
        let inner = layout.inner[0];
        let total = app.flatten_rows().len();
        let geom = scrollbar_geom(inner, total, inner.height as usize, 0).unwrap();
        let before_selection = app.selection.clone();
        let before_focus = app.focus;
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                geom.track.x,
                geom.track.y + 2,
            ),
            &Flags::default(),
        );
        assert_eq!(app.selection, before_selection);
        assert_eq!(app.focus, before_focus);
        assert!(app.scroll_drag.is_some());
    }

    #[test]
    fn scrollbar_drag_cancel_on_geometry_changes() {
        let flags = workspace_flags("drag-cancel", "");
        let mut app = sample_app();
        let seed = || {
            Some(ScrollDrag {
                pane: 0,
                grab_offset: 1,
            })
        };
        app.scroll_drag = seed();
        app.set_section_expanded(NodeKind::Target, false);
        assert!(app.scroll_drag.is_none());
        app.scroll_drag = seed();
        app.apply_filter_query("beta".into());
        assert!(app.scroll_drag.is_none());
        app.scroll_drag = seed();
        app.toggle_log_wrap();
        assert!(app.scroll_drag.is_none());
        app.scroll_drag = seed();
        app.toggle_log_follow();
        assert!(app.scroll_drag.is_none());
        app.scroll_drag = seed();
        app.on_resize();
        assert!(app.scroll_drag.is_none());
        app.apply_filter_query(String::new());
        app.scroll_drag = seed();
        press_with(&mut app, KeyCode::Char('?'), &flags);
        assert!(app.scroll_drag.is_none());
        app.scroll_drag = seed();
        press_with(&mut app, KeyCode::Esc, &flags);
        assert!(app.scroll_drag.is_none());
        app.scroll_drag = seed();
        press_with(&mut app, KeyCode::Char('/'), &flags);
        assert!(app.scroll_drag.is_none());
        press_with(&mut app, KeyCode::Esc, &flags);
        app.scroll_drag = seed();
        app.refresh_from_queries(
            Ok(list_json(&["alpha", "beta"], &[])),
            Ok(sample_graph()),
            &flags,
        );
        assert!(app.scroll_drag.is_none());

        let mut expand = sample_app();
        let beta = NodeKey::new(NodeKind::Target, "beta");
        expand.selection = Selection::Node(beta);
        expand.scroll_drag = seed();
        expand.toggle_expand_selected(&Flags::default());
        assert!(expand.scroll_drag.is_none());
    }

    #[test]
    fn wheel_scrolls_hovered_pane_without_focus_change() {
        let mut app = many_needs_app();
        for i in 0..60 {
            app.logs.push(format!("line-{i}"));
        }
        let _ = draw_at(&mut app, 100, 30);
        assert_eq!(app.focus, Focus::Targets);
        let layout = app.last_layout.clone().unwrap();
        let events = layout.inner[2];
        handle_mouse(
            &mut app,
            mouse_event(MouseEventKind::ScrollUp, events.x + 2, events.y + 2),
            &Flags::default(),
        );
        assert!(!app.log_follow);
        assert!(app.log_anchor.is_some());
        assert_eq!(app.focus, Focus::Targets);
        let details = layout.inner[1];
        handle_mouse(
            &mut app,
            mouse_event(MouseEventKind::ScrollDown, details.x + 2, details.y + 2),
            &Flags::default(),
        );
        assert!(app.detail_scroll > 0);
        assert_eq!(app.focus, Focus::Targets);
        let outline = layout.inner[0];
        let before_selection = app.selection.clone();
        handle_mouse(
            &mut app,
            mouse_event(MouseEventKind::ScrollDown, outline.x + 4, outline.y + 2),
            &Flags::default(),
        );
        assert_ne!(app.selection, before_selection);
        assert_eq!(app.focus, Focus::Targets);
    }

    #[test]
    fn log_scrollbar_drag_sets_paused_anchor() {
        let mut app = sample_app();
        for i in 0..80 {
            app.logs.push(format!("line-{i}"));
        }
        let _ = draw_at(&mut app, 100, 30);
        assert!(app.log_follow);
        let layout = app.last_layout.clone().unwrap();
        let inner = layout.inner[2];
        let viewport = inner.height as usize;
        let total = app.logs.total_rows();
        let top = app.log_top_offset(viewport);
        let geom = scrollbar_geom(inner, total, viewport, top).unwrap();
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                geom.track.x,
                geom.thumb.y,
            ),
            &Flags::default(),
        );
        assert!(app.scroll_drag.is_some());
        let target_row = geom.track.y + 2;
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Drag(MouseButton::Left),
                geom.track.x,
                target_row,
            ),
            &Flags::default(),
        );
        assert!(!app.log_follow);
        assert!(app.log_anchor.is_some());
        let click_top = (target_row - geom.track.y) as usize;
        let expected_offset = scrollbar_offset_from_top(
            click_top,
            inner.height as usize,
            geom.thumb.height as usize,
            total.saturating_sub(viewport),
        );
        let anchor = app.log_anchor.unwrap();
        assert_eq!(app.logs.row_index_for_anchor(anchor), expected_offset);
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Up(MouseButton::Left),
                geom.track.x,
                target_row,
            ),
            &Flags::default(),
        );
        assert!(app.scroll_drag.is_none());
    }

    #[test]
    fn out_of_range_and_non_left_mouse_ignored() {
        let mut app = sample_app();
        let _ = draw_at(&mut app, 100, 30);
        let layout = app.last_layout.clone().unwrap();
        let inner = layout.inner[0];
        let before_selection = app.selection.clone();
        let before_focus = app.focus;
        for event in [
            mouse_event(
                MouseEventKind::Down(MouseButton::Right),
                inner.x + 4,
                inner.y + 1,
            ),
            mouse_event(
                MouseEventKind::Down(MouseButton::Middle),
                inner.x + 4,
                inner.y + 1,
            ),
            mouse_event(
                MouseEventKind::Drag(MouseButton::Right),
                inner.x + 4,
                inner.y + 1,
            ),
            mouse_event(MouseEventKind::Moved, inner.x + 4, inner.y + 1),
            mouse_event(
                MouseEventKind::Up(MouseButton::Left),
                inner.x + 4,
                inner.y + 1,
            ),
            mouse_event(MouseEventKind::Down(MouseButton::Left), 999, 999),
        ] {
            handle_mouse(&mut app, event, &Flags::default());
        }
        assert_eq!(app.selection, before_selection);
        assert_eq!(app.focus, before_focus);
        assert!(app.scroll_drag.is_none());
        app.mouse_requested = false;
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                inner.x + 4,
                inner.y + 1,
            ),
            &Flags::default(),
        );
        assert_eq!(app.selection, before_selection);
    }

    #[test]
    fn palette_popup_geometry_hit_rects() {
        assert!(popup_geometry(Rect::new(0, 0, 0, 0)).is_none());
        assert!(popup_geometry(Rect::new(0, 0, 1, 1)).is_none());
        assert!(popup_geometry(Rect::new(0, 0, 6, 5)).is_none());
        let geom = popup_geometry(Rect::new(0, 0, 100, 30)).unwrap();
        assert_eq!(geom.outer, Rect::new(11, 5, 78, 20));
        assert_eq!(geom.inner, Rect::new(12, 6, 76, 18));
        let small = popup_geometry(Rect::new(0, 0, 8, 8)).unwrap();
        assert_eq!(small.outer, Rect::new(2, 1, 4, 6));
        assert_eq!(small.inner, Rect::new(3, 2, 2, 4));
        let mut app = sample_app();
        app.open_palette();
        let _ = draw_at(&mut app, 1, 1);
        assert!(app.palette_popup.is_none());
        let _ = draw_at(&mut app, 6, 5);
        assert!(app.palette_popup.is_none());
        app.palette_activate(&Flags::default(), 0);
        assert!(app.palette_open);
        assert_eq!(app.status, "terminal too small for action palette");
        app.help_open = true;
        app.palette_open = false;
        let _ = draw_at(&mut app, 1, 1);
        assert!(app.help_popup.is_none());
        let _ = draw_at(&mut app, 6, 5);
        assert!(app.help_popup.is_none());
    }

    fn key_event(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    fn type_text(app: &mut App, flags: &Flags, text: &str) {
        for ch in text.chars() {
            let _ = handle_key(
                app,
                key_event(KeyCode::Char(ch), KeyModifiers::NONE),
                flags,
                0,
            );
        }
    }

    fn drain_running(app: &mut App) {
        let started = std::time::Instant::now();
        while app.running.is_some() && started.elapsed() < std::time::Duration::from_secs(3) {
            let now = started.elapsed().as_millis() as u64;
            if service_running(app, now).is_some() {
                break;
            }
            if app.running.is_some() {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        assert!(app.running.is_none(), "running job did not finish");
    }

    #[test]
    fn modal_key_precedence_matrix() {
        let flags = workspace_flags("modal-keys", "");
        // Normal idle Ctrl-C exits; idle Ctrl-C in modals closes modal without exit.
        let mut app = sample_app();
        assert_eq!(
            handle_key(
                &mut app,
                key_event(KeyCode::Char('c'), KeyModifiers::CONTROL),
                &flags,
                0
            ),
            KeyOutcome::Quit
        );
        app.open_filter();
        assert_eq!(app.input_mode(), InputMode::Filter);
        assert_eq!(
            handle_key(
                &mut app,
                key_event(KeyCode::Char('c'), KeyModifiers::CONTROL),
                &flags,
                0
            ),
            KeyOutcome::Continue
        );
        assert_eq!(app.input_mode(), InputMode::Normal);
        assert!(app.filter_query.is_empty());
        app.open_help();
        assert_eq!(
            handle_key(
                &mut app,
                key_event(KeyCode::Char('c'), KeyModifiers::CONTROL),
                &flags,
                0
            ),
            KeyOutcome::Continue
        );
        assert_eq!(app.input_mode(), InputMode::Normal);
        app.open_palette();
        assert_eq!(
            handle_key(
                &mut app,
                key_event(KeyCode::Char('c'), KeyModifiers::CONTROL),
                &flags,
                0
            ),
            KeyOutcome::Continue
        );
        assert_eq!(app.input_mode(), InputMode::Normal);

        // Ctrl-Z suspends from any mode.
        for mode in [
            InputMode::Normal,
            InputMode::Filter,
            InputMode::Help,
            InputMode::Palette,
        ] {
            let mut app = sample_app();
            match mode {
                InputMode::Normal => {}
                InputMode::Filter => app.open_filter(),
                InputMode::Help => app.open_help(),
                InputMode::Palette => app.open_palette(),
            }
            assert_eq!(
                handle_key(
                    &mut app,
                    key_event(KeyCode::Char('z'), KeyModifiers::CONTROL),
                    &flags,
                    0
                ),
                KeyOutcome::Suspend,
                "mode {mode:?}"
            );
        }

        // Running Ctrl-C cancels and keeps the modal open.
        for mode in [
            InputMode::Normal,
            InputMode::Filter,
            InputMode::Help,
            InputMode::Palette,
        ] {
            let mut app = sample_app();
            let (tx, rx) = mpsc::sync_channel::<UiEvent>(4);
            let _ = tx;
            app.running = Some(RunningJob {
                verb: "build",
                selector: "target:alpha".into(),
                node_key: Some(NodeKey::new(NodeKind::Target, "alpha")),
                rx,
                cancel: CancelState::default(),
                retry_signal: None,
                handle: None,
            });
            match mode {
                InputMode::Normal => {}
                InputMode::Filter => app.open_filter(),
                InputMode::Help => app.open_help(),
                InputMode::Palette => app.open_palette(),
            }
            assert_eq!(
                handle_key(
                    &mut app,
                    key_event(KeyCode::Char('c'), KeyModifiers::CONTROL),
                    &flags,
                    10
                ),
                KeyOutcome::Continue
            );
            assert!(app.running.as_ref().unwrap().cancel.pending());
            assert_eq!(app.input_mode(), mode, "modal closed by running Ctrl-C");
        }

        // Help consumes global letters and shortcuts.
        let mut app = sample_app();
        app.open_help();
        for ch in ['q', 'b', 'r', 'x', '/', ':', 'w', 'f'] {
            assert_eq!(
                handle_key(
                    &mut app,
                    key_event(KeyCode::Char(ch), KeyModifiers::NONE),
                    &flags,
                    0
                ),
                KeyOutcome::Continue
            );
            assert!(app.help_open, "help closed by {ch}");
            assert!(app.running.is_none());
            assert!(!app.filter_active);
            assert!(!app.palette_open);
            assert_eq!(
                app.selection,
                Selection::Node(NodeKey::new(NodeKind::Target, "alpha"))
            );
        }
        for code in [
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Enter,
            KeyCode::Char(' '),
            KeyCode::F(5),
        ] {
            assert_eq!(
                handle_key(&mut app, key_event(code, KeyModifiers::NONE), &flags, 0),
                KeyOutcome::Continue
            );
            assert!(app.help_open);
        }
        assert_eq!(
            handle_key(
                &mut app,
                key_event(KeyCode::Char('p'), KeyModifiers::CONTROL),
                &flags,
                0
            ),
            KeyOutcome::Continue
        );
        assert!(app.help_open && !app.palette_open);
        assert_eq!(
            handle_key(
                &mut app,
                key_event(KeyCode::Esc, KeyModifiers::NONE),
                &flags,
                0
            ),
            KeyOutcome::Continue
        );
        assert_eq!(app.input_mode(), InputMode::Normal);

        // Filter typing treats q/j/k/r/:/?/ as text; Enter applies, Esc clears.
        let mut app = sample_app();
        app.open_filter();
        type_text(&mut app, &flags, "qjkrbpc?:");
        assert_eq!(app.filter_query, "qjkrbpc?:");
        assert!(app.filter_active);
        assert!(app.running.is_none());
        assert_eq!(
            handle_key(
                &mut app,
                key_event(KeyCode::Tab, KeyModifiers::NONE),
                &flags,
                0
            ),
            KeyOutcome::Continue
        );
        assert_eq!(app.focus, Focus::Targets);
        assert_eq!(
            handle_key(
                &mut app,
                key_event(KeyCode::Char('p'), KeyModifiers::CONTROL),
                &flags,
                0
            ),
            KeyOutcome::Continue
        );
        assert!(!app.palette_open);
        assert_eq!(
            handle_key(
                &mut app,
                key_event(KeyCode::Char('u'), KeyModifiers::CONTROL),
                &flags,
                0
            ),
            KeyOutcome::Continue
        );
        assert!(app.filter_query.is_empty());
        type_text(&mut app, &flags, "alpha");
        assert_eq!(
            handle_key(
                &mut app,
                key_event(KeyCode::Enter, KeyModifiers::NONE),
                &flags,
                0
            ),
            KeyOutcome::Continue
        );
        assert_eq!(app.input_mode(), InputMode::Normal);
        assert_eq!(app.filter_query, "alpha");
        assert_eq!(
            handle_key(
                &mut app,
                key_event(KeyCode::Esc, KeyModifiers::NONE),
                &flags,
                0
            ),
            KeyOutcome::Continue
        );
        assert!(app.filter_query.is_empty());

        // Palette typing never triggers global keys; Ctrl-P and Esc close it.
        let mut app = sample_app();
        assert_eq!(
            handle_key(
                &mut app,
                key_event(KeyCode::Char('p'), KeyModifiers::CONTROL),
                &flags,
                0
            ),
            KeyOutcome::Continue
        );
        assert_eq!(app.input_mode(), InputMode::Palette);
        type_text(&mut app, &flags, "qjkrbpc?:/");
        assert_eq!(app.palette_query, "qjkrbpc?:/");
        assert!(app.palette_open);
        assert!(app.running.is_none());
        assert!(!app.help_open && !app.filter_active);
        assert_eq!(
            handle_key(
                &mut app,
                key_event(KeyCode::Char('p'), KeyModifiers::CONTROL),
                &flags,
                0
            ),
            KeyOutcome::Continue
        );
        assert_eq!(app.input_mode(), InputMode::Normal);
        app.open_palette();
        assert_eq!(
            handle_key(
                &mut app,
                key_event(KeyCode::Esc, KeyModifiers::NONE),
                &flags,
                0
            ),
            KeyOutcome::Continue
        );
        assert_eq!(app.input_mode(), InputMode::Normal);

        // Opening any modal closes the others (modals never stack).
        app.open_help();
        app.open_palette();
        assert_eq!(app.input_mode(), InputMode::Palette);
        assert!(!app.help_open && !app.filter_active);
        app.open_filter();
        assert_eq!(app.input_mode(), InputMode::Filter);
        assert!(!app.palette_open && !app.help_open);
        app.open_help();
        assert_eq!(app.input_mode(), InputMode::Help);
        assert!(!app.palette_open && !app.filter_active);
    }

    #[test]
    fn filter_typing_includes_global_letters_and_updates_counts() {
        let flags = workspace_flags("filter-global", "");
        let mut app = sample_app();
        app.open_filter();
        type_text(&mut app, &flags, "qjkrbpc?:");
        assert_eq!(app.filter_query, "qjkrbpc?:");
        let rows = app.flatten_rows();
        assert!(rows.contains(&Row::Section {
            kind: NodeKind::Target,
            total: 2,
            visible: 0,
            filtered: true
        }));
        assert!(rows.contains(&Row::Section {
            kind: NodeKind::Task,
            total: 0,
            visible: 0,
            filtered: true
        }));
        assert!(app.running.is_none());
        assert!(app.filter_active);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('u'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(app.filter_query.is_empty());
        type_text(&mut app, &flags, "a");
        assert_eq!(app.filter_query, "a");
        assert_eq!(
            app.selection,
            Selection::Node(NodeKey::new(NodeKind::Target, "alpha"))
        );
        press_with(&mut app, KeyCode::Down, &flags);
        assert_eq!(
            app.selection,
            Selection::Node(NodeKey::new(NodeKind::Target, "beta"))
        );
        assert!(app.filter_active, "Up/Down must keep filter input active");
        press_with(&mut app, KeyCode::Up, &flags);
        assert_eq!(
            app.selection,
            Selection::Node(NodeKey::new(NodeKind::Target, "alpha"))
        );
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('\u{1b}'), KeyModifiers::NONE),
            &flags,
            0,
        );
        assert_eq!(app.filter_query, "a", "control chars rejected in filter");
        type_text(&mut app, &flags, "alpha");
        assert_eq!(app.filter_query, "aalpha");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Backspace, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert_eq!(app.filter_query, "aalph");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('u'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        type_text(&mut app, &flags, "alpha");
        assert_eq!(
            app.selection,
            Selection::Node(NodeKey::new(NodeKind::Target, "alpha"))
        );
        let rows = app.flatten_rows();
        assert!(rows.contains(&Row::Section {
            kind: NodeKind::Target,
            total: 2,
            visible: 1,
            filtered: true
        }));
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(!app.filter_active);
        assert_eq!(app.filter_query, "alpha");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Esc, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(app.filter_query.is_empty());
        assert!(app.flatten_rows().contains(&Row::Section {
            kind: NodeKind::Target,
            total: 2,
            visible: 2,
            filtered: false
        }));
        // UTF-8 backspace deletes one character.
        app.open_filter();
        type_text(&mut app, &flags, "éa");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Backspace, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert_eq!(app.filter_query, "é");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Backspace, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(app.filter_query.is_empty());
    }

    #[test]
    fn filter_mouse_click_selects_and_wheel_scrolls_only() {
        let flags = workspace_flags("filter-mouse", "");
        let mut app = sample_app();
        app.open_filter();
        type_text(&mut app, &flags, "a");
        let _ = draw_at(&mut app, 100, 30);
        app.focus = Focus::Details;
        let layout = app.last_layout.clone().unwrap();
        let outline_inner = layout.inner[0];
        let before = app.selection.clone();
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::ScrollDown,
                outline_inner.x + 4,
                outline_inner.y + 1,
            ),
            &Flags::default(),
        );
        assert_ne!(app.selection, before);
        assert!(app.filter_active, "wheel over outline exited filter");
        assert_eq!(app.focus, Focus::Details, "wheel changed focus");
        let details_inner = layout.inner[1];
        let details_scroll = app.detail_scroll;
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::ScrollDown,
                details_inner.x + 2,
                details_inner.y + 2,
            ),
            &Flags::default(),
        );
        assert_eq!(app.detail_scroll, details_scroll);
        assert!(app.filter_active);
        assert_eq!(app.focus, Focus::Details);
        // Click beta row (row 2 -> y = inner.y + 2) selects it and exits Filter, keeping the query.
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                outline_inner.x + 5,
                outline_inner.y + 2,
            ),
            &Flags::default(),
        );
        assert_eq!(
            app.selection,
            Selection::Node(NodeKey::new(NodeKind::Target, "beta"))
        );
        assert_eq!(app.focus, Focus::Targets);
        assert_eq!(app.filter_query, "a");
        assert!(!app.filter_active);
        assert!(app.scroll_drag.is_none());
    }

    #[test]
    fn action_registry_covers_initial_actions_and_disabled_reasons() {
        let expected_ids = [
            "target.build",
            "target.test",
            "target.pack",
            "target.run",
            "target.clean",
            "task.run",
            "execution.cancel",
            "view.refresh",
            "view.filter",
            "logs.toggle_follow",
            "logs.toggle_wrap",
            "outline.expand_selected",
            "outline.collapse_selected",
            "outline.expand_all",
            "outline.collapse_all",
            "help.show",
        ];
        let ids: Vec<&str> = ACTIONS.iter().map(|action| action.id).collect();
        assert_eq!(ids, expected_ids);
        let mut unique = std::collections::HashSet::new();
        for action in ACTIONS {
            assert!(unique.insert(action.id));
            assert!(!action.title.is_empty());
            assert!(!action.id.contains("quit"));
            assert!(!action.title.to_lowercase().contains("quit"));
            assert!(!action.id.contains("shell"));
            assert!(!action.title.to_lowercase().contains("shell"));
        }

        let mut app = sample_app();
        // Idle Target selection.
        for id in [
            "target.build",
            "target.test",
            "target.pack",
            "target.run",
            "target.clean",
        ] {
            assert_eq!(app.palette_action_enabled(id), Ok(()));
        }
        assert_eq!(app.palette_action_enabled("task.run"), Err("select a task"));
        assert_eq!(
            app.palette_action_enabled("execution.cancel"),
            Err("no running execution")
        );
        assert_eq!(app.palette_action_enabled("view.refresh"), Ok(()));
        assert_eq!(app.palette_action_enabled("view.filter"), Ok(()));
        assert_eq!(app.palette_action_enabled("logs.toggle_follow"), Ok(()));
        assert_eq!(app.palette_action_enabled("logs.toggle_wrap"), Ok(()));
        assert_eq!(
            app.palette_action_enabled("outline.expand_selected"),
            Ok(())
        );
        assert_eq!(
            app.palette_action_enabled("outline.collapse_selected"),
            Ok(())
        );
        assert_eq!(app.palette_action_enabled("outline.expand_all"), Ok(()));
        assert_eq!(app.palette_action_enabled("outline.collapse_all"), Ok(()));
        assert_eq!(app.palette_action_enabled("help.show"), Ok(()));
        app.selection = Selection::Node(NodeKey::new(NodeKind::Target, "beta"));
        assert_eq!(
            app.palette_action_enabled("outline.expand_selected"),
            Ok(())
        );
        let leaf = app_for(
            list_json(&["leaf"], &[]),
            graph_json(&[("target", "leaf", &[])], &[]),
        );
        assert_eq!(
            leaf.palette_action_enabled("outline.expand_selected"),
            Err("selection has no expandable children")
        );
        assert_eq!(
            leaf.palette_action_enabled("outline.collapse_selected"),
            Err("selection has no expandable children")
        );

        // Task selection.
        app.selection = Selection::Node(NodeKey::new(NodeKind::Task, "demo"));
        for id in [
            "target.build",
            "target.test",
            "target.pack",
            "target.run",
            "target.clean",
        ] {
            assert_eq!(
                app.palette_action_enabled(id),
                Err("task selected (use task.run)")
            );
        }
        assert_eq!(app.palette_action_enabled("task.run"), Ok(()));

        // Section selection.
        app.selection = Selection::Section(NodeKind::Target);
        for id in [
            "target.build",
            "target.test",
            "target.pack",
            "target.run",
            "target.clean",
        ] {
            assert_eq!(app.palette_action_enabled(id), Err("no target selected"));
        }
        assert_eq!(app.palette_action_enabled("task.run"), Err("select a task"));
        assert_eq!(
            app.palette_action_enabled("outline.expand_selected"),
            Ok(())
        );

        // Reference selection.
        app.selection = Selection::Reference {
            from: NodeKey::new(NodeKind::Target, "alpha"),
            group: RefGroup::Needs,
            raw: "target:beta".into(),
        };
        for id in [
            "target.build",
            "target.test",
            "target.pack",
            "target.run",
            "target.clean",
        ] {
            assert_eq!(
                app.palette_action_enabled(id),
                Err("reference/section row selected")
            );
        }
        assert_eq!(app.palette_action_enabled("task.run"), Err("select a task"));
        assert_eq!(
            app.palette_action_enabled("outline.expand_selected"),
            Err("selection has no expandable children")
        );

        // Running state.
        app.selection = Selection::Node(NodeKey::new(NodeKind::Target, "alpha"));
        let (tx, rx) = mpsc::sync_channel::<UiEvent>(4);
        let _ = tx;
        app.running = Some(RunningJob {
            verb: "build",
            selector: "target:alpha".into(),
            node_key: Some(NodeKey::new(NodeKind::Target, "alpha")),
            rx,
            cancel: CancelState::default(),
            retry_signal: None,
            handle: None,
        });
        for id in [
            "target.build",
            "target.test",
            "target.pack",
            "target.run",
            "target.clean",
        ] {
            assert_eq!(
                app.palette_action_enabled(id),
                Err("execution already running")
            );
        }
        assert_eq!(
            app.palette_action_enabled("task.run"),
            Err("execution already running")
        );
        assert_eq!(app.palette_action_enabled("execution.cancel"), Ok(()));
        assert_eq!(
            app.palette_action_enabled("view.refresh"),
            Err("execution already running")
        );
        assert_eq!(app.palette_action_enabled("view.filter"), Ok(()));

        // Empty workspace.
        let empty = app_for(
            serde_json::json!({"targets": [], "tasks": [], "envs": [], "deps": [], "exec": []}),
            graph_json(&[], &[]),
        );
        assert_eq!(
            empty.palette_action_enabled("outline.expand_all"),
            Err("no targets or tasks")
        );
        assert_eq!(
            empty.palette_action_enabled("outline.collapse_all"),
            Err("no targets or tasks")
        );
    }

    #[test]
    fn palette_filter_select_execute_disabled_and_no_results() {
        let flags = workspace_flags("palette-filter", "");
        let mut app = sample_app();
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('p'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert_eq!(app.input_mode(), InputMode::Palette);
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(text.contains("Actions (16/16)"), "{text}");
        assert!(text.contains("Build target"), "{text}");
        assert!(text.contains("[b]"), "{text}");
        assert!(!text.contains("No matching actions"));
        type_text(&mut app, &flags, "refresh");
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(text.contains("Actions (1/16)"), "{text}");
        assert!(text.contains("Refresh workspace"), "{text}");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Esc, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert_eq!(app.input_mode(), InputMode::Normal);

        // Shortcut matching and disabled Enter behavior.
        app.open_palette();
        type_text(&mut app, &flags, "task");
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(text.contains("Run task"), "{text}");
        assert!(text.contains("(disabled: select a task)"), "{text}");
        assert!(text.contains("Actions (1/16)"), "{text}");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(app.palette_open, "disabled action closed palette");
        assert!(app.running.is_none());
        assert!(app.status.contains("select a task"), "{}", app.status);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Esc, KeyModifiers::NONE),
            &flags,
            0,
        );

        // No results: Enter/click no-op, stays open.
        app.open_palette();
        type_text(&mut app, &flags, "zzzz");
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(text.contains("Actions (0/16)"), "{text}");
        assert!(text.contains("No matching actions"), "{text}");
        let before_status = app.status.clone();
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(app.palette_open);
        assert_eq!(app.status, before_status);
        assert!(app.running.is_none());
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Esc, KeyModifiers::NONE),
            &flags,
            0,
        );

        // Execute a view action via filtered palette.
        app.open_palette();
        type_text(&mut app, &flags, "refresh");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(!app.palette_open);
        assert_eq!(app.status, "refreshed");
        app.open_palette();
        type_text(&mut app, &flags, "F5");
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(text.contains("Actions (1/16)"), "{text}");
        assert!(text.contains("Refresh workspace"), "{text}");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Esc, KeyModifiers::NONE),
            &flags,
            0,
        );
    }

    #[test]
    fn palette_clean_requires_confirmation_and_no_quit() {
        let mut flags = workspace_flags("palette-clean", "");
        flags.dry_run = true;
        let mut app = sample_app();
        app.open_palette();
        type_text(&mut app, &flags, "clean");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(app.palette_confirm.is_some());
        assert!(app.running.is_none());
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(text.contains("Actions (confirm)"), "{text}");
        assert!(
            text.contains("Clean target:alpha? Enter again to confirm, Esc cancel"),
            "{text}"
        );
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(!app.palette_open);
        let job = app.running.as_ref().expect("clean started after confirm");
        assert_eq!(job.verb, "clean");
        assert_eq!(job.selector, "target:alpha");
        drain_running(&mut app);

        // Esc cancels confirmation; q is a query char and never a quit action.
        let mut app = sample_app();
        app.open_palette();
        type_text(&mut app, &flags, "clean");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(app.palette_confirm.is_some());
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Esc, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(!app.palette_open);
        assert!(app.palette_confirm.is_none());
        assert!(app.running.is_none());
        app.open_palette();
        type_text(&mut app, &flags, "q");
        assert!(app.palette_open);
        assert_eq!(app.palette_query, "q");
        assert!(app.running.is_none());
        let terminal = draw_at(&mut app, 100, 30);
        assert!(buffer_text(&terminal).contains("No matching actions"));
    }

    #[test]
    fn palette_confirm_cancels_on_selection_change() {
        let mut flags = workspace_flags("palette-confirm-cancel", "");
        flags.dry_run = true;
        let open_clean_confirm = |flags: &Flags| -> App {
            let mut app = sample_app();
            app.open_palette();
            type_text(&mut app, flags, "clean");
            let _ = handle_key(
                &mut app,
                key_event(KeyCode::Enter, KeyModifiers::NONE),
                flags,
                0,
            );
            assert!(app.palette_confirm.is_some());
            app
        };

        let mut app = open_clean_confirm(&flags);
        let mut query = app.palette_query.clone();
        query.push('x');
        app.palette_query_changed(query);
        assert!(app.palette_confirm.is_none());
        assert!(app.palette_open);

        let mut app = open_clean_confirm(&flags);
        app.palette_move(-1);
        assert!(app.palette_confirm.is_none());

        let mut app = sample_app();
        app.open_palette();
        for _ in 0..4 {
            let _ = handle_key(
                &mut app,
                key_event(KeyCode::Down, KeyModifiers::NONE),
                &flags,
                0,
            );
        }
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert_eq!(
            app.palette_confirm.as_ref().unwrap().action_id,
            "target.clean"
        );
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Down, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(app.palette_confirm.is_none());

        let mut app = sample_app();
        app.open_palette();
        let _ = draw_at(&mut app, 100, 30);
        for _ in 0..4 {
            let _ = handle_key(
                &mut app,
                key_event(KeyCode::Down, KeyModifiers::NONE),
                &flags,
                0,
            );
        }
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(app.palette_confirm.is_some());
        let geom = popup_geometry(Rect::new(0, 0, 100, 30)).unwrap();
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                geom.inner.x + 2,
                geom.inner.y + 1,
            ),
            &flags,
        );
        assert!(app.palette_confirm.is_none());
        assert_eq!(app.palette_selected, 0);
        assert!(app.palette_open);
        assert!(app.running.is_none());

        let mut app = open_clean_confirm(&flags);
        app.on_resize();
        assert!(app.palette_confirm.is_none());

        let mut app = open_clean_confirm(&flags);
        app.close_palette();
        app.open_palette();
        assert!(app.palette_confirm.is_none());

        let mut app = open_clean_confirm(&flags);
        app.refresh_from_queries(
            Ok(list_json(&["alpha", "beta"], &[])),
            Ok(sample_graph()),
            &flags,
        );
        assert!(app.palette_confirm.is_none());

        let mut app = open_clean_confirm(&flags);
        app.set_selection(
            Selection::Node(NodeKey::new(NodeKind::Target, "beta")),
            &flags,
        );
        assert!(app.palette_confirm.is_none());

        // Revalidation fails if selection changed out from under the confirmation.
        let mut app = open_clean_confirm(&flags);
        app.selection = Selection::Node(NodeKey::new(NodeKind::Target, "beta"));
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(app.palette_confirm.is_none());
        assert!(app.running.is_none());
        assert!(
            app.status.contains("invalidated") || app.status.contains("disabled"),
            "{}",
            app.status
        );
    }

    #[test]
    fn palette_typing_does_not_trigger_global_keys() {
        let flags = workspace_flags("palette-typing", "");
        let mut app = sample_app();
        app.open_palette();
        let before_selection = app.selection.clone();
        let typed = "qjkrbpc:?/fwxt";
        for ch in typed.chars() {
            assert_eq!(
                handle_key(
                    &mut app,
                    key_event(KeyCode::Char(ch), KeyModifiers::NONE),
                    &flags,
                    0
                ),
                KeyOutcome::Continue,
                "char {ch} triggered quit/suspend"
            );
            assert!(app.palette_open);
            assert!(!app.help_open && !app.filter_active);
            assert!(app.running.is_none());
            assert_eq!(app.selection, before_selection);
        }
        assert_eq!(app.palette_query, typed);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('\u{1b}'), KeyModifiers::NONE),
            &flags,
            0,
        );
        assert_eq!(
            app.palette_query, typed,
            "control chars rejected in palette"
        );
    }

    #[test]
    fn palette_refresh_closes_before_dispatch() {
        let flags = workspace_flags("palette-dispatch", "");
        let mut app = sample_app();
        app.open_palette();
        type_text(&mut app, &flags, "refresh");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(!app.palette_open);
        assert_eq!(app.input_mode(), InputMode::Normal);
        assert_eq!(app.status, "refreshed");

        app.open_palette();
        type_text(&mut app, &flags, "filter");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(!app.palette_open);
        assert_eq!(app.input_mode(), InputMode::Filter);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Esc, KeyModifiers::NONE),
            &flags,
            0,
        );

        app.open_palette();
        type_text(&mut app, &flags, "help");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(!app.palette_open);
        assert_eq!(app.input_mode(), InputMode::Help);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Esc, KeyModifiers::NONE),
            &flags,
            0,
        );

        app.open_palette();
        type_text(&mut app, &flags, "follow");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(!app.palette_open);
        assert!(!app.log_follow);

        app.open_palette();
        type_text(&mut app, &flags, "wrap");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(!app.palette_open);
        assert!(!app.log_wrap);
        assert_eq!(app.status, "log wrap off");

        let mut dry = flags.clone();
        dry.dry_run = true;
        let mut exec_app = sample_app();
        exec_app.open_palette();
        type_text(&mut exec_app, &dry, "build");
        let _ = handle_key(
            &mut exec_app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &dry,
            0,
        );
        assert!(!exec_app.palette_open);
        let job = exec_app.running.as_ref().expect("build dispatched");
        assert_eq!(job.verb, "build");
        assert_eq!(job.selector, "target:alpha");
        drain_running(&mut exec_app);
    }

    #[test]
    fn palette_hit_test_uses_filtered_scrolled_rows() {
        let geom = popup_geometry(Rect::new(0, 0, 100, 12)).unwrap();
        assert!(palette_row_index(&geom, 0, geom.inner.x, geom.inner.y).is_none());
        assert_eq!(
            palette_row_index(&geom, 2, geom.inner.x, geom.inner.y + 1),
            Some(2)
        );
        assert!(
            palette_row_index(&geom, 2, geom.inner.x, geom.inner.y + geom.inner.height).is_none()
        );
        let tiny = PopupGeom {
            outer: Rect::new(0, 0, 3, 3),
            inner: Rect::new(1, 1, 1, 1),
        };
        assert!(palette_row_index(&tiny, 0, 1, 1).is_none());

        let mut app = sample_app();
        app.open_palette();
        let _ = draw_at(&mut app, 100, 12);
        app.palette_selected = 12;
        app.ensure_palette_selected_visible();
        let scroll = app.palette_scroll;
        assert!(scroll > 0, "fixture should scroll");
        let _ = draw_at(&mut app, 100, 12);
        assert_eq!(app.palette_scroll, scroll);
        let filtered = palette_visible_indices(&app, &app.palette_query);
        let geom = app.palette_popup.unwrap();
        let index = palette_row_index(
            &geom,
            app.palette_scroll,
            geom.inner.x + 2,
            geom.inner.y + 3,
        )
        .unwrap();
        assert_eq!(index, scroll + 2);
        assert!(index < filtered.len());
        assert_eq!(filtered[index], index);
    }

    #[test]
    fn palette_click_executes_only_filtered_scrolled_rows() {
        let mut flags = workspace_flags("palette-click", "");
        flags.dry_run = true;
        // Filtered row: query "test" maps row 0 to target.test, not target.build.
        let mut app = sample_app();
        app.open_palette();
        type_text(&mut app, &flags, "test");
        let _ = draw_at(&mut app, 100, 30);
        let geom = app.palette_popup.unwrap();
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                geom.inner.x + 2,
                geom.inner.y + 1,
            ),
            &flags,
        );
        assert!(!app.palette_open);
        let job = app.running.as_ref().expect("test action executed");
        assert_eq!(job.verb, "test");
        assert_eq!(job.selector, "target:alpha");
        drain_running(&mut app);

        // Scrolled row: click view.filter while the list is scrolled in a small terminal.
        let flags = workspace_flags("palette-click-scroll", "");
        let mut app = sample_app();
        app.open_palette();
        let _ = draw_at(&mut app, 100, 12);
        app.palette_selected = 12;
        app.ensure_palette_selected_visible();
        let scroll = app.palette_scroll;
        let _ = draw_at(&mut app, 100, 12);
        let geom = app.palette_popup.unwrap();
        let filtered = palette_visible_indices(&app, &app.palette_query);
        let filter_index = filtered
            .iter()
            .position(|index| ACTIONS[*index].id == "view.filter")
            .unwrap();
        assert!(filter_index >= scroll);
        let row = geom.inner.y + 1 + (filter_index - scroll) as u16;
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                geom.inner.x + 2,
                row,
            ),
            &flags,
        );
        assert!(!app.palette_open);
        assert_eq!(app.input_mode(), InputMode::Filter);

        // Disabled row click selects it and reports the disabled reason only.
        let mut app = sample_app();
        app.open_palette();
        let _ = draw_at(&mut app, 100, 30);
        let geom = app.palette_popup.unwrap();
        let filtered = palette_visible_indices(&app, &app.palette_query);
        let task_index = filtered
            .iter()
            .position(|index| ACTIONS[*index].id == "task.run")
            .unwrap();
        let row = geom.inner.y + 1 + task_index as u16;
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                geom.inner.x + 2,
                row,
            ),
            &flags,
        );
        assert!(app.palette_open);
        assert_eq!(app.palette_selected, task_index);
        assert!(app.status.contains("select a task"), "{}", app.status);
        assert!(app.running.is_none());
    }

    #[test]
    fn palette_click_same_clean_row_confirms() {
        let mut flags = workspace_flags("palette-click-clean", "");
        flags.dry_run = true;
        let mut app = sample_app();
        app.open_palette();
        type_text(&mut app, &flags, "clean");
        let _ = draw_at(&mut app, 100, 30);
        let geom = app.palette_popup.unwrap();
        let row = geom.inner.y + 1;
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                geom.inner.x + 2,
                row,
            ),
            &flags,
        );
        assert!(app.palette_confirm.is_some());
        assert!(app.running.is_none());
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                geom.inner.x + 2,
                row,
            ),
            &flags,
        );
        assert!(!app.palette_open);
        let job = app
            .running
            .as_ref()
            .expect("clean executed on second click");
        assert_eq!(job.verb, "clean");
        assert_eq!(job.selector, "target:alpha");
        drain_running(&mut app);
    }

    #[test]
    fn modal_prompts_sanitize_control_and_bidi_input() {
        let mut app = sample_app();
        app.open_filter();
        app.apply_filter_query("bad\x1b[31m\u{202e}".into());
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(!text.contains('\x1b'), "raw ESC in filter prompt:\n{text}");
        assert!(!text.contains('\u{202e}'), "raw bidi in filter prompt");
        assert!(text.contains("\\x1b[31m"), "{text}");
        assert!(text.contains("\\u{202E}"), "{text}");

        app.open_palette();
        app.palette_query = "bad\x1b[31m\u{202e}".into();
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(!text.contains('\x1b'), "raw ESC in palette:\n{text}");
        assert!(!text.contains('\u{202e}'), "raw bidi in palette");
        assert!(text.contains("\\x1b[31m"), "{text}");
        assert!(text.contains("\\u{202E}"), "{text}");

        app.close_palette();
        app.selection = Selection::Reference {
            from: NodeKey::new(NodeKind::Target, "alpha"),
            group: RefGroup::Needs,
            raw: "target:x\x1b[31m\u{202e}".into(),
        };
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(!text.contains('\x1b'), "raw ESC in reference details");
        assert!(!text.contains('\u{202e}'), "raw bidi in reference details");
        assert!(text.contains("reference:"), "{text}");
        assert!(
            text.contains("\\x1b[31m") || text.contains("\\x1b"),
            "{text}"
        );

        // Inputs reject control characters.
        app.open_filter();
        app.apply_filter_query(String::new());
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('\u{1b}'), KeyModifiers::NONE),
            &Flags::default(),
            0,
        );
        assert!(app.filter_query.is_empty());
        app.open_palette();
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('\u{1b}'), KeyModifiers::NONE),
            &Flags::default(),
            0,
        );
        assert!(app.palette_query.is_empty());
    }

    #[test]
    fn click_outside_modal_is_consumed_without_fallthrough() {
        let flags = workspace_flags("modal-click", "");
        let mut app = sample_app();
        let _ = draw_at(&mut app, 100, 30);
        let layout = app.last_layout.clone().unwrap();
        let outline_inner = layout.inner[0];
        let before_selection = app.selection.clone();
        let before_focus = app.focus;

        // Help: click outside closes, click inside is consumed, no outline selection.
        app.open_help();
        let _ = draw_at(&mut app, 100, 30);
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                outline_inner.x + 5,
                outline_inner.y + 2,
            ),
            &flags,
        );
        assert!(!app.help_open);
        assert_eq!(app.selection, before_selection);
        assert_eq!(app.focus, before_focus);
        app.open_help();
        let _ = draw_at(&mut app, 100, 30);
        let geom = app.help_popup.unwrap();
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                geom.inner.x + 2,
                geom.inner.y + 2,
            ),
            &flags,
        );
        assert!(app.help_open);
        assert_eq!(app.selection, before_selection);
        app.close_help();

        // Filter: other-pane clicks are consumed no-ops; outline click exits Filter.
        app.open_filter();
        let _ = draw_at(&mut app, 100, 30);
        let details_inner = layout.inner[1];
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                details_inner.x + 2,
                details_inner.y + 2,
            ),
            &flags,
        );
        assert!(app.filter_active);
        assert_eq!(app.focus, before_focus);
        assert_eq!(app.selection, before_selection);
        app.filter_active = false;

        // Palette: click outside closes and is not forwarded to outline row selection.
        app.open_palette();
        let _ = draw_at(&mut app, 100, 30);
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                outline_inner.x + 5,
                outline_inner.y + 2,
            ),
            &flags,
        );
        assert!(!app.palette_open);
        assert_eq!(app.selection, before_selection);
        assert_eq!(app.focus, before_focus);
        assert!(app.scroll_drag.is_none());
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
        assert_eq!(&app.logs.entries.back().unwrap().text, &app.status);
    }

    #[test]
    fn service_running_exits_on_pending_quit_after_done() {
        let _serial = crate::tui_exec::test_serial_lock();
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
    fn config_app() -> App {
        let list = serde_json::json!({
            "targets": ["alpha"],
            "tasks": ["build"],
            "envs": ["dev", "alt"],
            "deps": ["dv"],
            "exec": ["host"]
        });
        let graph = graph_json(&[("target", "alpha", &[]), ("task", "build", &[])], &[]);
        let doctor = serde_json::json!({"checks": [
            {"name": "env:dev", "status": "ok", "provider": "pixi", "manifest": "pixi.toml", "lockfile": "pixi.lock", "environment": "default", "prefix": ".pixi/envs/default", "active": true},
            {"name": "env:alt", "status": "warn", "provider": "system", "active": false, "hint": "host env"},
            {"name": "deps:dv", "status": "ok", "provider": "vcpkg", "manifest": "vcpkg.json", "profile": "-", "triplet": "-", "active": true},
            {"name": "exec:host", "status": "ok", "provider": "host", "active": true},
            {"name": "target:alpha", "status": "ok", "tool": "cmake", "detail": "cmake version 9", "hint": "install missing tool"}
        ]});
        App::from_queries_with_doctor(&Flags::default(), &list, Ok(graph), Ok(doctor))
    }

    #[test]
    fn workspace_model_includes_env_deps_exec_sections_and_doctor_metadata() {
        let app = config_app();
        assert_eq!(
            app.model.env_ids,
            vec!["alt".to_string(), "dev".to_string()]
        );
        assert_eq!(app.model.deps_ids, vec!["dv".to_string()]);
        assert_eq!(app.model.exec_ids, vec!["host".to_string()]);
        assert_eq!(app.model.active_env_ids, vec!["dev".to_string()]);
        let env = NodeKey::new(NodeKind::Env, "dev");
        assert_eq!(
            app.model
                .config_meta
                .get(&env)
                .unwrap()
                .get("provider")
                .and_then(Value::as_str),
            Some("pixi")
        );
        let rows = app.flatten_rows();
        let kinds: Vec<NodeKind> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Section { kind, .. } => Some(*kind),
                _ => None,
            })
            .collect();
        assert_eq!(
            kinds,
            vec![
                NodeKind::Target,
                NodeKind::Task,
                NodeKind::Env,
                NodeKind::Deps,
                NodeKind::Exec
            ]
        );
        assert!(rows.contains(&Row::Node(env)));
    }

    #[test]
    fn outline_shows_config_sections_counts_and_empty_dash_states() {
        let list =
            serde_json::json!({"targets": [], "tasks": [], "envs": [], "deps": [], "exec": []});
        let app = app_for(list, graph_json(&[], &[]));
        let rows = app.flatten_rows();
        for kind in [
            NodeKind::Target,
            NodeKind::Task,
            NodeKind::Env,
            NodeKind::Deps,
            NodeKind::Exec,
        ] {
            assert!(rows.contains(&Row::Section {
                kind,
                total: 0,
                visible: 0,
                filtered: false
            }));
        }
        assert_eq!(
            rows.iter()
                .filter(|row| row == &&Row::Inert("-".into()))
                .count(),
            5
        );
        let mut app = config_app();
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        for token in [
            "Environments (2)",
            "Dependencies (1)",
            "Execution (1)",
            "dev [active]",
            "alt",
        ] {
            assert!(text.contains(token), "missing {token:?} in:\n{text}");
        }
    }

    #[test]
    fn config_node_details_show_provider_manifest_lock_active_and_hints() {
        let app = config_app();
        let key = NodeKey::new(NodeKind::Env, "dev");
        let lines = detail_lines_for_node(&key, None, &app.model);
        assert!(lines.contains(&"provider: pixi".to_string()), "{lines:?}");
        assert!(
            lines.contains(&"manifest: pixi.toml".to_string()),
            "{lines:?}"
        );
        assert!(
            lines.contains(&"lockfile: pixi.lock".to_string()),
            "{lines:?}"
        );
        assert!(
            lines.contains(&"environment: default".to_string()),
            "{lines:?}"
        );
        assert!(
            lines.contains(&"prefix: .pixi/envs/default".to_string()),
            "{lines:?}"
        );
        assert!(
            lines.contains(&"active: true [active]".to_string()),
            "{lines:?}"
        );
        assert!(lines.contains(&"hint: -".to_string()), "{lines:?}");
        let alt = detail_lines_for_node(&NodeKey::new(NodeKind::Env, "alt"), None, &app.model);
        assert!(alt.contains(&"active: false".to_string()), "{alt:?}");
        assert!(alt.contains(&"hint: host env".to_string()), "{alt:?}");
        let deps = detail_lines_for_node(&NodeKey::new(NodeKind::Deps, "dv"), None, &app.model);
        assert!(deps.contains(&"provider: vcpkg".to_string()), "{deps:?}");
        assert!(
            deps.contains(&"manifest: vcpkg.json".to_string()),
            "{deps:?}"
        );
        let exec = detail_lines_for_node(&NodeKey::new(NodeKind::Exec, "host"), None, &app.model);
        assert!(exec.contains(&"provider: host".to_string()), "{exec:?}");
    }

    #[test]
    fn config_nodes_filter_by_id_kind_provider_and_preserve_refresh_state() {
        let mut app = config_app();
        app.filter_query = "pixi".into();
        let rows = app.flatten_rows();
        assert!(rows.contains(&Row::Node(NodeKey::new(NodeKind::Env, "dev"))));
        assert!(!rows.contains(&Row::Node(NodeKey::new(NodeKind::Env, "alt"))));
        app.filter_query = "vcpkg".into();
        let rows = app.flatten_rows();
        assert!(rows.contains(&Row::Node(NodeKey::new(NodeKind::Deps, "dv"))));
        app.filter_query.clear();
        let env_key = NodeKey::new(NodeKind::Env, "dev");
        app.set_selection(Selection::Node(env_key.clone()), &Flags::default());
        app.section_expanded_set_for_test(NodeKind::Deps, false);
        let list = serde_json::json!({
            "targets": ["alpha"], "tasks": ["build"], "envs": ["dev", "alt"],
            "deps": ["dv"], "exec": ["host"]
        });
        let graph = graph_json(&[("target", "alpha", &[]), ("task", "build", &[])], &[]);
        let doctor = serde_json::json!({"checks": [
            {"name": "env:dev", "status": "ok", "provider": "pixi", "active": false},
            {"name": "env:alt", "status": "ok", "provider": "system", "active": true}
        ]});
        app.refresh_from_queries_with_doctor(Ok(list), Ok(graph), Ok(doctor), &Flags::default());
        assert_eq!(app.selection, Selection::Node(env_key));
        assert!(app.model.active_env_ids.contains(&"alt".to_string()));
        assert!(!app.section_expanded(NodeKind::Deps));
        assert_eq!(app.status, "refreshed");
    }

    #[test]
    fn config_nodes_ignore_target_actions_and_palette_marks_disabled() {
        let mut app = config_app();
        let env_key = NodeKey::new(NodeKind::Env, "dev");
        app.set_selection(Selection::Node(env_key.clone()), &Flags::default());
        for id in [
            "target.build",
            "target.test",
            "target.pack",
            "target.run",
            "target.clean",
        ] {
            assert_eq!(
                app.palette_action_enabled(id),
                Err("read-only config node selected"),
                "{id}"
            );
        }
        for verb in ["build", "test", "pack", "run", "clean"] {
            assert_eq!(
                app.exec_plan_for_selection(verb).unwrap_err(),
                "read-only config node selected"
            );
        }
        press(&mut app, KeyCode::Char('b'));
        assert_eq!(app.status, "read-only config node selected");
    }

    #[test]
    fn target_details_show_resolved_bindings_and_active_env_marker() {
        let mut app = config_app();
        let alpha = NodeKey::new(NodeKind::Target, "alpha");
        app.details.insert(
            alpha.clone(),
            Ok(DescribeInfo {
                selector: "target:alpha".into(),
                kind: "target".into(),
                id: "alpha".into(),
                adapter: Some("cmake".into()),
                needs: Some(Vec::new()),
                platforms: Vec::new(),
                platform_set: None,
                defaulted: HashSet::new(),
                env: Some("dev".into()),
                exec: Some("host".into()),
                deps: Some("dv".into()),
            }),
        );
        app.set_selection(Selection::Node(alpha.clone()), &Flags::default());
        let lines = app.detail_lines();
        assert!(lines.contains(&"env: dev (pixi)".to_string()), "{lines:?}");
        assert!(
            lines.contains(&"exec: host (host)".to_string()),
            "{lines:?}"
        );
        assert!(lines.contains(&"deps: dv (vcpkg)".to_string()), "{lines:?}");
        assert!(lines.contains(&"tool: cmake ok".to_string()), "{lines:?}");
        assert!(
            lines.contains(&"tool hint: install missing tool".to_string()),
            "{lines:?}"
        );
        let text = buffer_text(&draw_at(&mut app, 120, 30));
        assert!(text.contains("dev [active]"), "{text}");
    }

    #[test]
    fn target_details_mark_effective_default_platform_and_bindings() {
        let mut app = config_app();
        let alpha = NodeKey::new(NodeKind::Target, "alpha");
        app.details.insert(
            alpha.clone(),
            Ok(DescribeInfo {
                selector: "target:alpha".into(),
                kind: "target".into(),
                id: "alpha".into(),
                adapter: Some("cmake".into()),
                needs: Some(Vec::new()),
                platforms: vec!["linux-x64".into()],
                platform_set: Some("linux".into()),
                defaulted: ["platforms", "platformSet", "env", "exec", "deps"]
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
                env: Some("dev".into()),
                exec: Some("host".into()),
                deps: Some("dv".into()),
            }),
        );
        app.set_selection(Selection::Node(alpha), &Flags::default());
        let lines = app.detail_lines();
        for expected in [
            "platforms: linux-x64 (default)",
            "platformSet: linux (default)",
            "env: dev (pixi) (default)",
            "exec: host (host) (default)",
            "deps: dv (vcpkg) (default)",
        ] {
            assert!(lines.contains(&expected.to_string()), "{lines:?}");
        }
    }

    #[test]
    fn mouse_click_wheel_and_scrollbar_work_on_config_sections() {
        let mut app = config_app();
        let _ = draw_at(&mut app, 100, 24);
        let layout = app.last_layout.clone().unwrap();
        let rows = app.flatten_rows();
        let alt_index = rows
            .iter()
            .position(|row| row == &Row::Node(NodeKey::new(NodeKind::Env, "alt")))
            .unwrap();
        let inner = layout.inner[0];
        let y = inner.y + (alt_index - app.outline_scroll) as u16;
        handle_mouse_at(
            &mut app,
            mouse_event(MouseEventKind::Down(MouseButton::Left), inner.x + 3, y),
            &Flags::default(),
            0,
        );
        assert_eq!(
            app.selection,
            Selection::Node(NodeKey::new(NodeKind::Env, "alt"))
        );
        // Wheel over the outline moves selection across config rows.
        handle_mouse_at(
            &mut app,
            mouse_event(MouseEventKind::ScrollDown, inner.x + 3, y),
            &Flags::default(),
            0,
        );
        assert_eq!(
            app.selection,
            Selection::Node(NodeKey::new(NodeKind::Env, "dev"))
        );
        // Scrollbar track click and thumb drag move config sections without changing selection.
        let _ = draw_at(&mut app, 40, 8);
        let layout = app.last_layout.clone().unwrap();
        let inner = layout.inner[0];
        let total = app.flatten_rows().len();
        let height = inner.height as usize;
        let geom = scrollbar_geom(inner, total, height, app.outline_scroll).unwrap();
        let selection_before = app.selection.clone();
        let track_bottom = geom.track.y + geom.track.height - 1;
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                geom.track.x,
                track_bottom,
            ),
            &Flags::default(),
            0,
        );
        assert_eq!(app.outline_scroll, total - height);
        assert_eq!(app.selection, selection_before);
        let _ = draw_at(&mut app, 40, 8);
        let layout = app.last_layout.clone().unwrap();
        let inner = layout.inner[0];
        let geom = scrollbar_geom(inner, total, height, app.outline_scroll).unwrap();
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                geom.thumb.x,
                geom.thumb.y,
            ),
            &Flags::default(),
            0,
        );
        assert!(app.scroll_drag.is_some());
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Drag(MouseButton::Left),
                geom.thumb.x,
                geom.track.y,
            ),
            &Flags::default(),
            0,
        );
        assert_eq!(app.outline_scroll, 0);
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Up(MouseButton::Left),
                geom.thumb.x,
                geom.track.y,
            ),
            &Flags::default(),
            0,
        );
        assert!(app.scroll_drag.is_none());
        assert_eq!(app.selection, selection_before);
    }

    #[test]
    fn refresh_atomically_swaps_doctor_and_config_rows_without_state_writes() {
        let mut app = config_app();
        let env_key = NodeKey::new(NodeKind::Env, "dev");
        app.set_selection(Selection::Node(env_key.clone()), &Flags::default());
        app.filter_query = "dev".into();
        let list = serde_json::json!({
            "targets": ["alpha"], "tasks": [], "envs": ["dev"], "deps": [], "exec": []
        });
        let graph = graph_json(&[("target", "alpha", &[])], &[]);
        let doctor = serde_json::json!({"checks": [
            {"name": "env:dev", "status": "warn", "provider": "pixi", "active": true, "hint": "materialize"}
        ]});
        app.refresh_from_queries_with_doctor(
            Ok(list.clone()),
            Ok(graph.clone()),
            Ok(doctor),
            &Flags::default(),
        );
        assert_eq!(app.filter_query, "dev");
        assert_eq!(app.selection, Selection::Node(env_key.clone()));
        let lines = app.detail_lines();
        assert!(
            lines.contains(&"hint: materialize".to_string()),
            "{lines:?}"
        );
        // Doctor failure keeps old metadata and logs error instead of partial swap.
        app.refresh_from_queries_with_doctor(
            Ok(serde_json::json!({"targets": [], "tasks": [], "envs": [], "deps": [], "exec": []})),
            Ok(graph),
            Err("error doctor: boom".into()),
            &Flags::default(),
        );
        assert!(app.model.nodes.contains_key(&env_key));
        assert!(app
            .logs
            .entries
            .back()
            .unwrap()
            .text
            .contains("error doctor: boom"));
    }
}
