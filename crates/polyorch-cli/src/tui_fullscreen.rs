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
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::{Frame, Terminal};
use serde_json::Value;
use unicode_width::UnicodeWidthChar;

use crate::tui::{render_error, sanitize_terminal_text};
use crate::tui_action::{
    action_def, all_actions, target_action_ids, target_action_verb, target_unsupported_verb_reason,
    ActionDef, TargetCapability,
};
use crate::tui_edit::EditSession;
use crate::tui_exec::{
    abort_active_child, cancel_running_child, run_with_mode, signal_active_child, StreamSignalMode,
    TuiExecRequest,
};
use crate::tui_files::{is_protected_path, FilePreview, FileRow, FileRowKind, FileTree};
use crate::tui_layout::{
    layout_areas, normalize_focus, LayoutAreas, LayoutMode, PaneId, PanelState,
};
use crate::{query_data, Flags};
use polyorch_core::fs::WriteOutcome;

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

pub(crate) fn debug_hook_enabled_with(
    name: &str,
    debug_build: bool,
    mut lookup: impl FnMut(&str) -> bool,
) -> bool {
    debug_build && lookup(name)
}

pub(crate) fn debug_hook_enabled(name: &str) -> bool {
    debug_hook_enabled_with(name, cfg!(debug_assertions), |key| {
        std::env::var_os(key).is_some()
    })
}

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
        if debug_hook_enabled("POLYORCH_TUI_TEST_MOUSE_FAIL") {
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
pub(crate) enum NodeKind {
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
pub(crate) struct NodeKey {
    pub(crate) kind: NodeKind,
    pub(crate) id: String,
}

impl NodeKey {
    pub(crate) fn new(kind: NodeKind, id: impl Into<String>) -> Self {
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
    verbs: Option<Vec<String>>,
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
            verbs: data.get("verbs").and_then(Value::as_array).map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            }),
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

    fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
        self.layout.line_rows.clear();
        self.layout.total_rows = 0;
        self.layout.generation = self.layout.generation.saturating_add(1);
        self.wrap_counter += 1;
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
    if ch == '\t' || ch == '\u{2800}' {
        1
    } else {
        UnicodeWidthChar::width(ch).unwrap_or(0)
    }
}

fn display_width(text: &str) -> usize {
    text.chars().map(char_display_width).sum()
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
    pane: PaneId,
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
    let action = action_def(id).expect("footer action must exist in action registry");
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
        LogKind::Error => {
            let style = set_fg(Style::default(), color, Color::Red);
            if color {
                style
            } else {
                style.add_modifier(Modifier::BOLD)
            }
        }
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
    rx: Option<Receiver<UiEvent>>,
    cancel: CancelState,
    retry_signal: Option<i32>,
    handle: Option<JoinHandle<()>>,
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
    ActionGroup {
        target: NodeKey,
    },
    Action {
        target: NodeKey,
        action_id: &'static str,
    },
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
            Row::Section { .. }
                | Row::Node(_)
                | Row::ActionGroup { .. }
                | Row::Action { .. }
                | Row::Reference { .. }
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Selection {
    Section(NodeKind),
    Node(NodeKey),
    ActionGroup {
        target: NodeKey,
    },
    TargetAction {
        target: NodeKey,
        action_id: &'static str,
    },
    Reference {
        from: NodeKey,
        group: RefGroup,
        raw: String,
    },
}

fn selection_parent_target(selection: &Selection) -> Option<&NodeKey> {
    match selection {
        Selection::Node(key) if key.kind == NodeKind::Target => Some(key),
        Selection::ActionGroup { target } | Selection::TargetAction { target, .. } => Some(target),
        _ => None,
    }
}

fn normalize_selection_for_execution(selection: &Selection) -> Selection {
    match selection {
        Selection::ActionGroup { target } | Selection::TargetAction { target, .. } => {
            Selection::Node(target.clone())
        }
        other => other.clone(),
    }
}

fn selection_for_row(row: &Row) -> Option<Selection> {
    match row {
        Row::Section { kind, .. } => Some(Selection::Section(*kind)),
        Row::Node(key) => Some(Selection::Node(key.clone())),
        Row::ActionGroup { target } => Some(Selection::ActionGroup {
            target: target.clone(),
        }),
        Row::Action { target, action_id } => Some(Selection::TargetAction {
            target: target.clone(),
            action_id,
        }),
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
    Confirm,
    Prompt,
    Edit,
    Normal,
    Filter,
    Help,
    Palette,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum MainView {
    Details,
    File(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FilePrompt {
    NewFile { parent: String },
    NewFolder { parent: String },
    Rename { rel: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FileOpKind {
    NewFilePrompt(String),
    NewFolderPrompt(String),
    RenamePrompt(String),
    DeletePrompt(String),
    EditFile(String),
    DeleteConfirmed(String),
    RenameApply { rel: String, new_name: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PendingAction {
    Quit,
    ExitEdit,
    SelectWorkspaceNode(Selection),
    ExecuteTargetAction {
        selection: Selection,
        action_id: &'static str,
    },
    SelectFile(String),
    Refresh,
    FileOp(FileOpKind),
    ExecutionStart(&'static str),
    CloseEditByToggleOff,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ConfirmKind {
    Delete { rel: String, recursive: bool },
    Unsaved { pending: PendingAction },
    Clean { target: Selection },
}

const ORCA_LINK_GUARD_MARKERS: [&str; 6] = [
    "ORCA_TERMINAL_HANDLE",
    "ORCA_PANE_KEY",
    "ORCA_APP_VERSION",
    "ORCA_VERSION",
    "ORCA_USER_DATA",
    "ORCA_WORKSPACE_ID",
];

fn orca_file_link_guard_from_vars(mut lookup: impl FnMut(&str) -> bool) -> bool {
    ORCA_LINK_GUARD_MARKERS.iter().any(|key| lookup(key))
}

fn orca_file_link_guard_from_env() -> bool {
    orca_file_link_guard_from_vars(|key| std::env::var_os(key).is_some())
}

const HOST_LINK_GUARD: &str = "\u{2800}";

fn guarded_host_label(label: &str, guard: bool) -> String {
    if guard {
        // Leading blank braille cell keeps the token non-ASCII for Orca's path parser,
        // so host file-link detection ignores it instead of stealing the mouse click.
        format!("{HOST_LINK_GUARD}{label}")
    } else {
        label.to_string()
    }
}

fn host_link_separator(guard: bool) -> &'static str {
    if guard {
        HOST_LINK_GUARD
    } else {
        " "
    }
}

fn can_edit(app: &App) -> Result<(), &'static str> {
    if app.edit_lock.is_some() {
        Err("editing disabled in this mode")
    } else if !app.edit_enabled {
        Err("editing is off (Ctrl-E)")
    } else {
        Ok(())
    }
}

fn palette_filtered_indices(query: &str) -> Vec<usize> {
    let query = query.to_lowercase();
    let actions = all_actions();
    actions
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

fn context_order(focus: PaneId, action_id: &str) -> usize {
    let list: &[&str] = match focus {
        PaneId::Files => &[
            "files.open",
            "files.new",
            "files.new_folder",
            "files.rename",
            "files.delete",
            "files.edit",
            "files.toggle_show_all",
            "files.filter",
            "view.refresh",
            "help.show",
        ],
        PaneId::Main => &[
            "main.toggle_wrap",
            "main.edit",
            "main.back",
            "view.filter",
            "view.refresh",
        ],
        PaneId::Logs => &[
            "logs.clear",
            "logs.toggle_follow",
            "logs.toggle_wrap",
            "logs.top",
            "logs.bottom",
            "execution.cancel",
        ],
        PaneId::Workspace => &[],
    };
    list.iter()
        .position(|id| *id == action_id)
        .unwrap_or(usize::MAX)
}

fn palette_context_priority(app: &App, action_id: &str) -> u8 {
    if app.running.is_some() {
        return if action_id == "execution.cancel" {
            0
        } else {
            1
        };
    }
    match app.focus {
        PaneId::Files => {
            if context_order(PaneId::Files, action_id) != usize::MAX {
                0
            } else if action_id.starts_with("files.") {
                1
            } else {
                2
            }
        }
        PaneId::Main => {
            if context_order(PaneId::Main, action_id) != usize::MAX {
                0
            } else if action_id.starts_with("main.") {
                1
            } else {
                2
            }
        }
        PaneId::Logs => {
            if context_order(PaneId::Logs, action_id) != usize::MAX {
                0
            } else if action_id.starts_with("logs.") || action_id == "execution.cancel" {
                1
            } else {
                2
            }
        }
        PaneId::Workspace => match &app.selection {
            Selection::Node(key) if key.kind == NodeKind::Task => {
                if action_id == "task.run" {
                    0
                } else if action_id.starts_with("target.") {
                    2
                } else {
                    1
                }
            }
            Selection::Node(key) if key.kind == NodeKind::Target => {
                if action_id.starts_with("target.") {
                    0
                } else {
                    1
                }
            }
            Selection::ActionGroup { .. } | Selection::TargetAction { .. } => {
                if action_id.starts_with("target.") {
                    0
                } else {
                    1
                }
            }
            _ => {
                if matches!(action_id, "view.refresh" | "view.filter" | "help.show") {
                    0
                } else if action_id.starts_with("target.") || action_id == "task.run" {
                    2
                } else {
                    1
                }
            }
        },
    }
}

fn palette_visible_indices(app: &App, query: &str) -> Vec<usize> {
    let mut indices = palette_filtered_indices(query);
    let actions = all_actions();
    indices.sort_by_key(|index| {
        let action = &actions[*index];
        (
            palette_context_priority(app, action.id),
            context_order(app.focus, action.id),
            *index,
        )
    });
    indices
}
fn parent_rel(rel: &str) -> &str {
    match rel.rsplit_once('/') {
        Some((parent, _)) => parent,
        None => "",
    }
}

fn selection_selector(selection: &Selection) -> String {
    match selection {
        Selection::Node(key) => key.selector(),
        Selection::ActionGroup { target } | Selection::TargetAction { target, .. } => {
            target.selector()
        }
        Selection::Section(kind) => kind.title().to_string(),
        Selection::Reference { raw, .. } => raw.clone(),
    }
}

fn palette_prompt(app: &App) -> String {
    if let Some(ConfirmKind::Clean { target }) = &app.confirm {
        format!(
            "Clean {}? Enter again to confirm, Esc cancel",
            sanitize_terminal_text(&selection_selector(target))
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

const FILE_DOUBLE_CLICK_MS: u64 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PaneControl {
    Collapse,
    Zoom,
    ExpandStub,
    Rail,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PaneHit {
    rect: Rect,
    pane: PaneId,
    control: PaneControl,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DetailActionHit {
    rect: Rect,
    action_id: &'static str,
    index: usize,
}

struct App {
    model: WorkspaceModel,
    disabled: Option<&'static str>,
    selection: Selection,
    focus: PaneId,
    states: HashMap<NodeKey, NodeState>,
    capabilities: HashMap<NodeKey, TargetCapability>,
    details: HashMap<NodeKey, Result<DescribeInfo, String>>,
    expanded: HashMap<NodeKey, bool>,
    actions_expanded: HashMap<NodeKey, bool>,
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
    edit_enabled: bool,
    edit_lock: Option<&'static str>,
    show_all: bool,
    panel: PanelState,
    files: Option<FileTree>,
    files_error: Option<String>,
    files_selection: usize,
    files_scroll: usize,
    files_filter_query: String,
    files_filter_active: bool,
    preview_cache: Option<(String, Result<FilePreview, String>)>,
    main_view: MainView,
    main_scroll: usize,
    main_wrap: bool,
    edit: Option<EditSession>,
    last_navigator: PaneId,
    last_non_files_focus: PaneId,
    file_prompt: Option<FilePrompt>,
    prompt_input: String,
    confirm: Option<ConfirmKind>,
    modal_error: Option<String>,
    modal_popup: Option<PopupGeom>,
    confirm_cancel_hit: Option<Rect>,
    confirm_ok_hit: Option<Rect>,
    confirm_save_hit: Option<Rect>,
    confirm_discard_hit: Option<Rect>,
    pane_hits: Vec<PaneHit>,
    detail_action_hits: Vec<DetailActionHit>,
    details_action_focus: Option<usize>,
    log_action_hits: Vec<DetailActionHit>,
    log_action_focus: Option<usize>,
    files_last_click: Option<(String, u64)>,
    orca_file_link_guard: bool,
}

impl App {
    #[cfg(test)]
    fn from_queries(flags: &Flags, list: &Value, graph: Result<Value, String>) -> Self {
        let mut app = Self::from_queries_with_doctor(
            flags,
            list,
            graph,
            Ok(serde_json::json!({"checks": []})),
        );
        let targets: Vec<NodeKey> = app
            .model
            .nodes
            .keys()
            .filter(|key| key.kind == NodeKind::Target)
            .cloned()
            .collect();
        for key in targets {
            app.capabilities.insert(
                key,
                TargetCapability::Known(
                    ["build", "test", "pack", "clean", "run"]
                        .into_iter()
                        .map(str::to_string)
                        .collect(),
                ),
            );
        }
        app.disabled = None;
        app.orca_file_link_guard = false;
        app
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
            focus: PaneId::Workspace,
            states: HashMap::new(),
            capabilities: HashMap::new(),
            details: HashMap::new(),
            expanded: HashMap::new(),
            actions_expanded: HashMap::new(),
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
            edit_enabled: false,
            edit_lock: if flags.dry_run {
                Some("dry-run")
            } else if flags.frozen {
                Some("frozen")
            } else {
                None
            },
            show_all: false,
            panel: PanelState::default(),
            files: None,
            files_error: None,
            files_selection: 0,
            files_scroll: 0,
            files_filter_query: String::new(),
            files_filter_active: false,
            preview_cache: None,
            main_view: MainView::Details,
            main_scroll: 0,
            main_wrap: true,
            edit: None,
            last_navigator: PaneId::Workspace,
            last_non_files_focus: PaneId::Workspace,
            file_prompt: None,
            prompt_input: String::new(),
            confirm: None,
            modal_error: None,
            modal_popup: None,
            confirm_cancel_hit: None,
            confirm_ok_hit: None,
            confirm_save_hit: None,
            confirm_discard_hit: None,
            pane_hits: Vec::new(),
            detail_action_hits: Vec::new(),
            details_action_focus: None,
            log_action_hits: Vec::new(),
            log_action_focus: None,
            files_last_click: None,
            orca_file_link_guard: orca_file_link_guard_from_env(),
        };
        match crate::workspace_root(flags) {
            Ok(root) => match FileTree::open(root) {
                Ok(tree) => app.files = Some(tree),
                Err(err) => app.files_error = Some(sanitize_terminal_text(&err)),
            },
            Err(err) => {
                app.files_error = Some(sanitize_terminal_text(&format!(
                    "workspace files unavailable: {}",
                    err.diagnostic.message
                )));
            }
        }
        if let Some(error) = graph_error {
            app.append_error_line(error);
        }
        app
    }

    fn ensure_selected_describe(&mut self, flags: &Flags) {
        self.ensure_describe_for_selection(&self.selection.clone(), flags);
    }

    fn ensure_describe_for_selection(&mut self, selection: &Selection, flags: &Flags) {
        let key = match selection {
            Selection::Node(key) => Some(key.clone()),
            Selection::ActionGroup { target } | Selection::TargetAction { target, .. } => {
                Some(target.clone())
            }
            _ => None,
        };
        if let Some(key) = key {
            if key.kind.is_config() {
                return;
            }
            let needs_retry = match self.details.get(&key) {
                Some(Ok(_)) => {
                    key.kind == NodeKind::Target
                        && !matches!(
                            self.capabilities.get(&key),
                            Some(TargetCapability::Known(_))
                        )
                }
                Some(Err(_)) | None => true,
            };
            if needs_retry {
                self.details.remove(&key);
                if key.kind == NodeKind::Target && !self.capabilities.contains_key(&key) {
                    self.capabilities
                        .insert(key.clone(), TargetCapability::Unknown);
                }
                self.ensure_describe(&key, flags);
            }
        }
    }

    fn clamp_help_scroll(&mut self) {
        if let Some(geom) = popup_geometry(self.last_area).or(self.help_popup) {
            let rows = help_wrapped_rows(geom.inner.width);
            let max_top = rows.len().saturating_sub(geom.inner.height as usize);
            self.help_scroll = self.help_scroll.min(max_top);
        } else if self.last_area.width > 0 {
            let rows = help_wrapped_rows(self.last_area.width);
            let max_top = rows.len().saturating_sub(1);
            self.help_scroll = self.help_scroll.min(max_top);
        }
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
        if self.confirm.is_some() {
            InputMode::Confirm
        } else if self.file_prompt.is_some() {
            InputMode::Prompt
        } else if self.edit.is_some() {
            InputMode::Edit
        } else if self.palette_open {
            InputMode::Palette
        } else if self.help_open {
            InputMode::Help
        } else if self.filter_active || self.files_filter_active {
            InputMode::Filter
        } else {
            InputMode::Normal
        }
    }

    fn clear_confirm_hits(&mut self) {
        self.confirm_cancel_hit = None;
        self.confirm_ok_hit = None;
        self.confirm_save_hit = None;
        self.confirm_discard_hit = None;
    }

    fn set_modal_error(&mut self, message: impl Into<String>) {
        self.modal_error = Some(sanitize_terminal_text(&message.into()));
    }

    fn open_help(&mut self) {
        self.modal_error = None;
        self.palette_open = false;
        self.filter_active = false;
        self.files_filter_active = false;
        self.help_open = true;
        self.help_scroll = 0;
        self.clear_palette_confirm();
        self.cancel_drag();
    }

    fn close_help(&mut self) {
        self.modal_error = None;
        self.help_open = false;
        self.help_scroll = 0;
        self.cancel_drag();
    }

    fn open_filter(&mut self) {
        self.modal_error = None;
        self.palette_open = false;
        self.help_open = false;
        self.filter_active = true;
        self.files_filter_active = false;
        self.clear_palette_confirm();
        self.cancel_drag();
    }

    fn open_files_filter(&mut self) {
        self.modal_error = None;
        self.palette_open = false;
        self.help_open = false;
        self.files_filter_active = true;
        self.filter_active = false;
        self.clear_palette_confirm();
        self.cancel_drag();
    }

    fn open_palette(&mut self) {
        self.modal_error = None;
        self.help_open = false;
        self.filter_active = false;
        self.files_filter_active = false;
        self.palette_open = true;
        self.palette_query.clear();
        self.palette_selected = 0;
        self.palette_scroll = 0;
        self.clear_palette_confirm();
        self.cancel_drag();
    }

    fn close_palette(&mut self) {
        self.modal_error = None;
        self.palette_open = false;
        self.clear_palette_confirm();
        self.cancel_drag();
    }

    fn activate_footer_action(&mut self, action: FooterAction, flags: &Flags, now_ms: u64) {
        match action {
            FooterAction::Palette => self.open_palette(),
            FooterAction::Action(action_id) => {
                let _ = self.dispatch_action(action_id, flags, now_ms);
            }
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

    fn palette_action_enabled(&self, action_id: &str) -> Result<(), String> {
        let running = self.running.is_some();
        match action_id {
            "target.build" | "target.test" | "target.pack" | "target.run" | "target.clean" => {
                if let Some(reason) = self.disabled {
                    Err(reason.to_string())
                } else if running {
                    Err("execution already running".to_string())
                } else {
                    let selection = execution_context(self).map_err(str::to_string)?;
                    match &selection {
                        Selection::Node(key) => match key.kind {
                            NodeKind::Target => {
                                let verb = target_action_verb(action_id).ok_or_else(|| {
                                    "adapter does not support this verb".to_string()
                                })?;
                                self.target_verb_enabled(key, verb).map_err(str::to_string)
                            }
                            NodeKind::Task => Err("task supports run only (r)".to_string()),
                            NodeKind::Env | NodeKind::Deps | NodeKind::Exec => {
                                Err("read-only config node selected".to_string())
                            }
                        },
                        Selection::Section(_) => Err("no target selected".to_string()),
                        Selection::ActionGroup { .. } | Selection::TargetAction { .. } => {
                            Err("no target selected".to_string())
                        }
                        Selection::Reference { .. } => {
                            Err("reference row not executable (Enter jumps)".to_string())
                        }
                    }
                }
            }
            "task.run" => {
                if let Some(reason) = self.disabled {
                    Err(reason.to_string())
                } else if running {
                    Err("execution already running".to_string())
                } else {
                    let selection = execution_context(self).map_err(str::to_string)?;
                    match &selection {
                        Selection::Node(key) if key.kind == NodeKind::Task => Ok(()),
                        Selection::Node(key) if key.kind.is_config() => {
                            Err("read-only config node selected".to_string())
                        }
                        _ => Err("select a task".to_string()),
                    }
                }
            }
            "execution.cancel" => {
                if running {
                    Ok(())
                } else {
                    Err("no running execution".to_string())
                }
            }
            "view.refresh" => {
                if running {
                    Err("execution already running".to_string())
                } else {
                    Ok(())
                }
            }
            "files.open" => match self.selected_file_row() {
                Some(row) => match row.kind {
                    FileRowKind::File => Ok(()),
                    FileRowKind::Symlink | FileRowKind::Other | FileRowKind::Error => {
                        Err("file is not a regular file".to_string())
                    }
                    FileRowKind::Dir => Err("no file selected".to_string()),
                    FileRowKind::Truncated => Err("no file selected".to_string()),
                },
                None => Err("no file selected".to_string()),
            },
            "files.new" | "files.new_folder" => can_edit(self).map_err(str::to_string),
            "files.rename" | "files.delete" => {
                can_edit(self).map_err(str::to_string)?;
                let row = self
                    .selected_file_row()
                    .ok_or_else(|| "no file selected".to_string())?;
                if is_protected_path(&row.rel) {
                    return Err("protected state directory is read-only".to_string());
                }
                match row.kind {
                    FileRowKind::File | FileRowKind::Dir => Ok(()),
                    _ => Err("file is not a regular file".to_string()),
                }
            }
            "files.edit" => {
                can_edit(self).map_err(str::to_string)?;
                let row = self
                    .selected_file_row()
                    .ok_or_else(|| "no file selected".to_string())?;
                if is_protected_path(&row.rel) {
                    return Err("protected state directory is read-only".to_string());
                }
                match row.kind {
                    FileRowKind::File if row.read_only => Err("file is read-only".to_string()),
                    FileRowKind::File => Ok(()),
                    FileRowKind::Dir => Err("cannot edit a directory".to_string()),
                    _ => Err("file is not a regular file".to_string()),
                }
            }
            "files.toggle_show_all" | "files.filter" => Ok(()),
            "main.toggle_wrap" | "main.back" => Ok(()),
            "main.edit" => {
                can_edit(self).map_err(str::to_string)?;
                match &self.main_view {
                    MainView::File(rel) => {
                        if is_protected_path(rel) {
                            Err("protected state directory is read-only".to_string())
                        } else if let Some(tree) = self.files.as_ref() {
                            match tree.is_read_only(rel) {
                                Ok(true) => Err("file is read-only".to_string()),
                                Ok(false) => Ok(()),
                                Err(reason) => Err(reason),
                            }
                        } else {
                            Err("workspace files unavailable".to_string())
                        }
                    }
                    MainView::Details => Err("no file preview selected".to_string()),
                }
            }
            "view.toggle_edit" => {
                if self.edit_lock.is_some() {
                    Err("editing disabled in this mode".to_string())
                } else {
                    Ok(())
                }
            }
            "view.toggle_zoom" | "view.toggle_sidebar" | "view.toggle_logs" => {
                if self.layout_controls_available() {
                    Ok(())
                } else {
                    Err("layout controls require wide layout".to_string())
                }
            }
            "view.toggle_pane_collapse" => {
                if !self.layout_controls_available() {
                    Err("layout controls require wide layout".to_string())
                } else if self.focus == PaneId::Main {
                    Err("Main pane cannot be collapsed".to_string())
                } else {
                    Ok(())
                }
            }
            "logs.clear" => {
                if self.logs.is_empty() {
                    Err("no logs to clear".to_string())
                } else {
                    Ok(())
                }
            }
            "logs.top" | "logs.bottom" => {
                if self.logs.is_empty() {
                    Err("no logs".to_string())
                } else {
                    Ok(())
                }
            }
            "view.filter" | "logs.toggle_follow" | "logs.toggle_wrap" | "help.show"
            | "view.focus_files" => Ok(()),
            "outline.expand_selected" | "outline.collapse_selected" => match &self.selection {
                Selection::Section(_) | Selection::ActionGroup { .. } => Ok(()),
                Selection::Node(key) if self.has_children(key) => Ok(()),
                _ => Err("selection has no expandable children".to_string()),
            },
            "outline.expand_all" | "outline.collapse_all" => {
                if self.model.nodes.is_empty() {
                    Err("no targets or tasks".to_string())
                } else {
                    Ok(())
                }
            }
            _ => Err("unknown action".to_string()),
        }
    }

    fn clear_palette_confirm(&mut self) {
        if matches!(self.confirm, Some(ConfirmKind::Clean { .. })) {
            self.confirm = None;
        }
    }

    fn palette_move(&mut self, delta: isize) {
        if matches!(self.confirm, Some(ConfirmKind::Clean { .. })) {
            self.clear_palette_confirm();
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
        self.clear_palette_confirm();
    }

    fn dispatch_action(
        &mut self,
        action_id: &'static str,
        flags: &Flags,
        now_ms: u64,
    ) -> KeyOutcome {
        if let Err(reason) = self.palette_action_enabled(action_id) {
            self.set_status_error(format!("action disabled: {reason}"));
            return KeyOutcome::Continue;
        }
        self.close_palette();
        if action_id == "target.clean" {
            if let Some(key) = selection_parent_target(&self.selection) {
                let target = Selection::Node(key.clone());
                self.modal_error = None;
                self.clear_confirm_hits();
                self.confirm = Some(ConfirmKind::Clean { target });
            }
            return KeyOutcome::Continue;
        }
        self.execute_action(action_id, flags, now_ms);
        KeyOutcome::Continue
    }

    fn execute_action(&mut self, action_id: &'static str, flags: &Flags, now_ms: u64) {
        match action_id {
            "target.build" => {
                let _ = self.request_execution("build", flags, now_ms);
            }
            "target.test" => {
                let _ = self.request_execution("test", flags, now_ms);
            }
            "target.pack" => {
                let _ = self.request_execution("pack", flags, now_ms);
            }
            "target.run" | "task.run" => {
                let _ = self.request_execution("run", flags, now_ms);
            }
            "target.clean" => {
                let _ = self.request_execution("clean", flags, now_ms);
            }
            "execution.cancel" => {
                if self.running.is_some() {
                    self.request_cancel(now_ms, false);
                }
            }
            "view.refresh" => self.refresh(flags),
            "view.filter" => self.open_filter(),
            "view.focus_files" => {
                if self.current_layout_mode() == LayoutMode::Ide {
                    if self.panel.is_collapsed(PaneId::Files) {
                        self.panel.set_collapsed(PaneId::Files, false);
                    }
                    self.focus_pane(PaneId::Files);
                } else if self.focus != PaneId::Files {
                    self.focus_pane(PaneId::Files);
                } else {
                    let target = self.last_non_files_focus;
                    self.focus_pane(target);
                }
            }
            "files.open" => {
                if let Some(row) = self.selected_file_row() {
                    if row.kind == FileRowKind::File {
                        let _ =
                            self.execute_pending(PendingAction::SelectFile(row.rel), flags, now_ms);
                    }
                }
            }
            "files.new" => {
                let parent = self.selected_parent_dir();
                self.request_file_op(FileOpKind::NewFilePrompt(parent), flags, now_ms);
            }
            "files.new_folder" => {
                let parent = self.selected_parent_dir();
                self.request_file_op(FileOpKind::NewFolderPrompt(parent), flags, now_ms);
            }
            "files.rename" => {
                if let Some(rel) = self.selected_file_rel() {
                    self.request_file_op(FileOpKind::RenamePrompt(rel), flags, now_ms);
                }
            }
            "files.delete" => {
                if let Some(rel) = self.selected_file_rel() {
                    self.request_file_op(FileOpKind::DeletePrompt(rel), flags, now_ms);
                }
            }
            "files.edit" => {
                if let Some(rel) = self.selected_file_rel() {
                    self.request_file_op(FileOpKind::EditFile(rel), flags, now_ms);
                }
            }
            "files.toggle_show_all" => self.toggle_show_all(),
            "files.filter" => self.open_files_filter(),
            "main.toggle_wrap" => self.toggle_main_wrap(),
            "main.edit" => {
                if let MainView::File(rel) = self.main_view.clone() {
                    self.request_file_op(FileOpKind::EditFile(rel), flags, now_ms);
                }
            }
            "main.back" => {
                let target = self.last_navigator;
                self.focus_pane(target);
            }
            "view.toggle_edit" => self.toggle_edit_gate(flags, now_ms),
            "view.toggle_zoom" => self.toggle_zoom(),
            "view.toggle_pane_collapse" => self.toggle_collapse_focused(),
            "view.toggle_sidebar" => self.toggle_sidebar(),
            "view.toggle_logs" => self.toggle_logs(),
            "logs.clear" => self.clear_logs(),
            "logs.toggle_follow" => self.toggle_log_follow(),
            "logs.toggle_wrap" => self.toggle_log_wrap(),
            "logs.top" => self.log_home(),
            "logs.bottom" => self.log_end(),
            "outline.expand_selected" => self.set_selected_expansion(true),
            "outline.collapse_selected" => self.set_selected_expansion(false),
            "outline.expand_all" => {
                if self.capabilities.is_empty() {
                    self.hydrate_capabilities(flags);
                }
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
        if let Some(geom) = geom {
            if geom.inner.height <= 1 {
                self.set_status_error("terminal too small for action palette");
                return;
            }
        }
        let filtered = palette_visible_indices(self, &self.palette_query);
        if filtered.is_empty() {
            return;
        }
        let selected = self.palette_selected.min(filtered.len() - 1);
        let actions = all_actions();
        let action = actions[filtered[selected]];
        let _ = self.dispatch_action(action.id, flags, now_ms);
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
        key.kind == NodeKind::Target
            || !self.model.needs(key).is_empty()
            || !self.model.dependents(key).is_empty()
    }

    fn actions_group_expanded(&self, key: &NodeKey) -> bool {
        *self.actions_expanded.get(key).unwrap_or(&false)
    }

    fn target_verb_enabled(&self, key: &NodeKey, verb: &str) -> Result<(), &'static str> {
        if key.kind != NodeKind::Target {
            return Ok(());
        }
        match self.capabilities.get(key) {
            Some(TargetCapability::Known(verbs)) => {
                if verbs.iter().any(|supported| supported == verb) {
                    Ok(())
                } else {
                    Err(target_unsupported_verb_reason(verb))
                }
            }
            Some(TargetCapability::Unknown) | None => {
                Err("target capability unknown (describe unavailable)")
            }
        }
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
                if key.kind == NodeKind::Target {
                    rows.push(Row::ActionGroup {
                        target: key.clone(),
                    });
                    if self.actions_group_expanded(&key) {
                        for action_id in target_action_ids() {
                            rows.push(Row::Action {
                                target: key.clone(),
                                action_id,
                            });
                        }
                    }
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
            (Selection::ActionGroup { target }, Row::ActionGroup { target: row_target }) => {
                target == row_target
            }
            (
                Selection::TargetAction { target, action_id },
                Row::Action {
                    target: row_target,
                    action_id: row_action,
                },
            ) => target == row_target && action_id == row_action,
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

    fn apply_capability_result(
        &mut self,
        result: Result<HashMap<NodeKey, TargetCapability>, String>,
    ) {
        let targets: Vec<NodeKey> = self
            .model
            .nodes
            .keys()
            .filter(|key| key.kind == NodeKind::Target)
            .cloned()
            .collect();
        match result {
            Ok(map) => {
                self.capabilities = map;
                for key in targets {
                    self.capabilities
                        .entry(key)
                        .or_insert(TargetCapability::Unknown);
                }
            }
            Err(error) => {
                self.capabilities.clear();
                for key in targets {
                    self.capabilities.insert(key, TargetCapability::Unknown);
                }
                self.append_error_line(error);
            }
        }
    }

    fn hydrate_capabilities(&mut self, flags: &Flags) {
        let result = crate::target_capabilities(flags);
        self.apply_capability_result(result);
    }

    fn retry_selected_capability(&mut self, flags: &Flags) {
        let selection = self.selection.clone();
        self.ensure_describe_for_selection(&selection, flags);
    }

    fn ensure_describe(&mut self, key: &NodeKey, flags: &Flags) {
        if key.kind.is_config() || self.details.contains_key(key) {
            return;
        }
        let selector = key.selector();
        match query_data("describe", Some(&selector), flags) {
            Ok(data) => {
                let info = DescribeInfo::from_value(&data, &selector);
                if key.kind == NodeKind::Target {
                    let capability = match &info.verbs {
                        Some(verbs) => TargetCapability::Known(verbs.clone()),
                        None => TargetCapability::Unknown,
                    };
                    self.capabilities.insert(key.clone(), capability);
                }
                self.details.insert(key.clone(), Ok(info));
            }
            Err(error) => {
                let line = render_error("describe", &error);
                self.logs.push(line.clone());
                self.details.insert(key.clone(), Err(line));
                if key.kind == NodeKind::Target {
                    self.capabilities
                        .insert(key.clone(), TargetCapability::Unknown);
                }
            }
        }
    }

    fn set_selection(&mut self, selection: Selection, flags: &Flags) {
        self.selection = selection;
        self.clear_palette_confirm();
        if matches!(self.confirm, Some(ConfirmKind::Clean { .. })) {
            self.confirm = None;
        }
        self.detail_scroll = 0;
        self.main_view = MainView::Details;
        self.details_action_focus = None;
        self.cancel_drag();
        self.retry_selected_capability(flags);
        if let Selection::TargetAction { target, action_id } = &self.selection {
            if let Some(verb) = target_action_verb(action_id) {
                if let Err(reason) = self.target_verb_enabled(target, verb) {
                    self.set_status_error(format!("action disabled: {reason}"));
                }
            }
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
            Selection::ActionGroup { target } | Selection::TargetAction { target, .. } => {
                detail_lines_for_node(target, self.details.get(target), &self.model)
            }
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

    fn toggle_expand_selected(&mut self, flags: &Flags, now_ms: u64) {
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
            Selection::ActionGroup { target } => {
                let expanded = self.actions_group_expanded(&target);
                self.actions_expanded.insert(target, !expanded);
                self.cancel_drag();
            }
            Selection::TargetAction { target, action_id } => {
                let selection = Selection::TargetAction { target, action_id };
                self.activate_target_action(selection, action_id, flags, now_ms);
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
            Selection::ActionGroup { target } => {
                self.actions_expanded.insert(target, expanded);
                self.cancel_drag();
            }
            Selection::TargetAction { .. } | Selection::Reference { .. } => {}
        }
    }

    fn activate_target_action(
        &mut self,
        selection: Selection,
        action_id: &'static str,
        flags: &Flags,
        now_ms: u64,
    ) {
        let pending = PendingAction::ExecuteTargetAction {
            selection,
            action_id,
        };
        if self.guard_edit(pending.clone()) {
            let _ = self.execute_pending(pending, flags, now_ms);
        }
    }

    fn cancel_drag(&mut self) {
        self.scroll_drag = None;
    }

    fn on_resize(&mut self) {
        self.cancel_drag();
        self.files_last_click = None;
        if matches!(self.confirm, Some(ConfirmKind::Clean { .. })) {
            self.confirm = None;
        }
    }

    fn outline_viewport_h(&self) -> usize {
        self.last_layout
            .as_ref()
            .map(|layout| layout.inner_pane(PaneId::Workspace).height as usize)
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
            .map(|layout| logs_content_inner(layout.inner_pane(PaneId::Logs)).height as usize)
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

    fn clear_logs(&mut self) {
        self.cancel_drag();
        self.logs.clear();
        self.log_anchor = None;
        self.log_follow = true;
        self.set_status_info("logs cleared");
    }

    fn move_log_action_focus(&mut self, delta: isize) {
        if self.focus != PaneId::Logs || self.edit.is_some() {
            return;
        }
        let ids = logs_action_ids();
        let next = match self.log_action_focus {
            None if delta < 0 => ids.len() - 1,
            None => 0,
            Some(index) => (index as isize + delta).clamp(0, ids.len() as isize - 1) as usize,
        };
        self.log_action_focus = Some(next);
        if let Err(reason) = self.palette_action_enabled(ids[next]) {
            self.set_status_error(format!("action disabled: {reason}"));
        } else if self.status.starts_with("action disabled:") {
            self.status.clear();
            self.status_kind = StatusKind::Info;
        }
    }

    fn activate_focused_log_action(&mut self, flags: &Flags, now_ms: u64) {
        if self.focus != PaneId::Logs || self.edit.is_some() {
            return;
        }
        let Some(index) = self.log_action_focus else {
            return;
        };
        self.activate_log_action_at(index, flags, now_ms);
    }

    fn activate_log_action_at(&mut self, index: usize, flags: &Flags, now_ms: u64) {
        let ids = logs_action_ids();
        let Some(action_id) = ids.get(index).copied() else {
            return;
        };
        self.log_action_focus = Some(index);
        self.dispatch_log_action(action_id, flags, now_ms);
    }

    fn dispatch_log_action(&mut self, action_id: &'static str, flags: &Flags, now_ms: u64) {
        let _ = self.dispatch_action(action_id, flags, now_ms);
    }

    fn move_details_action_focus(&mut self, delta: isize) {
        if self.focus != PaneId::Main
            || self.edit.is_some()
            || !matches!(self.main_view, MainView::Details)
        {
            return;
        }
        let ids = details_action_ids(self);
        if ids.is_empty() {
            self.details_action_focus = None;
            return;
        }
        let next = match self.details_action_focus {
            None if delta < 0 => ids.len() - 1,
            None => 0,
            Some(index) => (index as isize + delta).clamp(0, ids.len() as isize - 1) as usize,
        };
        self.details_action_focus = Some(next);
        if let Err(reason) = self.palette_action_enabled(ids[next]) {
            self.set_status_error(format!("action disabled: {reason}"));
        } else if self.status.starts_with("action disabled:") {
            self.status.clear();
            self.status_kind = StatusKind::Info;
        }
    }

    fn activate_focused_details_action(&mut self, flags: &Flags, now_ms: u64) {
        if self.focus != PaneId::Main
            || self.edit.is_some()
            || !matches!(self.main_view, MainView::Details)
        {
            return;
        }
        let index = self.details_action_focus.or_else(|| match &self.selection {
            Selection::TargetAction { target, action_id } if target.kind == NodeKind::Target => {
                details_action_ids(self)
                    .iter()
                    .position(|candidate| *candidate == *action_id)
            }
            _ => None,
        });
        let Some(index) = index else {
            return;
        };
        self.activate_details_action_at(index, flags, now_ms);
    }

    fn activate_details_action_at(&mut self, index: usize, flags: &Flags, now_ms: u64) {
        let ids = details_action_ids(self);
        let Some(action_id) = ids.get(index).copied() else {
            return;
        };
        self.details_action_focus = Some(index);
        self.dispatch_details_action(action_id, flags, now_ms);
    }

    fn dispatch_details_action(&mut self, action_id: &'static str, flags: &Flags, now_ms: u64) {
        let _ = self.dispatch_action(action_id, flags, now_ms);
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

    fn exec_plan_for_selection_value(
        &self,
        selection: &Selection,
        mut verb: &'static str,
    ) -> Result<ExecPlan, &'static str> {
        let selection = normalize_selection_for_execution(selection);
        match &selection {
            Selection::Node(key) => match key.kind {
                NodeKind::Task if verb == "run" => Ok(ExecPlan {
                    verb,
                    selector: key.selector(),
                    node: key.clone(),
                }),
                NodeKind::Task => Err("task supports run only (r)"),
                NodeKind::Env | NodeKind::Deps | NodeKind::Exec => {
                    Err("read-only config node selected")
                }
                NodeKind::Target => {
                    if !matches!(verb, "build" | "test" | "pack" | "run" | "clean") {
                        verb = "run";
                    }
                    self.target_verb_enabled(key, verb)?;
                    Ok(ExecPlan {
                        verb,
                        selector: key.selector(),
                        node: key.clone(),
                    })
                }
            },
            Selection::ActionGroup { .. } | Selection::TargetAction { .. } => {
                Err("no target selected")
            }
            Selection::Reference { .. } => Err("reference row not executable (Enter jumps)"),
            Selection::Section(_) => {
                if verb == "run" {
                    Err("no target or task selected")
                } else {
                    Err("no target selected")
                }
            }
        }
    }

    #[cfg(test)]
    fn exec_plan_for_selection(&self, verb: &'static str) -> Result<ExecPlan, &'static str> {
        self.exec_plan_for_selection_value(&self.selection, verb)
    }

    fn start_execution(&mut self, verb: &'static str, flags: &Flags) {
        if let Some(reason) = self.disabled {
            self.set_status_error(format!("action disabled: {reason}"));
            return;
        }
        if self.running.is_some() {
            self.set_status_error("execution already running");
            return;
        }
        if !self.guard_edit(PendingAction::ExecutionStart(verb)) {
            return;
        }
        let selection = match execution_context(self) {
            Ok(selection) => selection,
            Err(reason) => {
                self.set_status_error(reason);
                return;
            }
        };
        match self.exec_plan_for_selection_value(&selection, verb) {
            Ok(plan) => self.spawn_execution(plan, flags),
            Err(status) => self.set_status_error(status),
        }
    }

    fn spawn_execution(&mut self, plan: ExecPlan, flags: &Flags) {
        if let Some(reason) = self.disabled {
            self.set_status_error(format!("action disabled: {reason}"));
            return;
        }
        if self.running.is_some() {
            self.set_status_error("execution already running");
            return;
        }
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
            rx: Some(rx),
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
        self.clear_palette_confirm();
        let (new_model, _) = WorkspaceModel::build_with_doctor(list, Ok(graph), Ok(doctor));
        let old_states = std::mem::take(&mut self.states);
        self.states = old_states
            .into_iter()
            .filter(|(key, _)| new_model.nodes.contains_key(key))
            .collect();
        self.expanded
            .retain(|key, _| new_model.nodes.contains_key(key));
        self.actions_expanded
            .retain(|key, _| new_model.nodes.contains_key(key));
        self.model = new_model;
        self.details.clear();
        self.hydrate_capabilities(flags);
        let rows = self.flatten_rows();
        if self.selected_row_index(&rows).is_none() {
            self.select_first_visible(flags);
        } else {
            self.ensure_selected_describe(flags);
        }
        self.outline_scroll = self.outline_scroll.min(rows.len().saturating_sub(1));
        self.refresh_files();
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
        if !self.guard_edit(PendingAction::Refresh) {
            return;
        }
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

    fn current_layout_mode(&self) -> LayoutMode {
        self.last_layout
            .as_ref()
            .map(|layout| layout.mode)
            .unwrap_or(LayoutMode::Ide)
    }

    fn focus_pane(&mut self, pane: PaneId) {
        if pane != PaneId::Files {
            self.files_last_click = None;
        }
        let mode = self.current_layout_mode();
        if mode == LayoutMode::Ide {
            if let Some(zoom) = self.panel.zoomed {
                if zoom != pane && zoom.region() == pane.region() {
                    self.panel.zoomed = None;
                }
            }
        }
        let pane = normalize_focus(pane, mode, self.panel);
        if self.focus != pane {
            self.details_action_focus = None;
            self.log_action_focus = None;
        }
        if pane != PaneId::Files {
            self.last_non_files_focus = pane;
        }
        if matches!(pane, PaneId::Workspace | PaneId::Files) {
            self.panel.last_sidebar_focus = pane;
            self.last_navigator = pane;
        }
        self.focus = pane;
        self.cancel_drag();
    }

    fn cycle_focus(&mut self, forward: bool) {
        let mode = self.current_layout_mode();
        let next = self.focus.cycle_visible(mode, self.panel, forward);
        self.focus_pane(next);
    }

    fn layout_controls_available(&self) -> bool {
        self.current_layout_mode() == LayoutMode::Ide
    }

    fn toggle_zoom(&mut self) {
        if !self.layout_controls_available() {
            self.set_status_error("layout controls require wide layout");
            return;
        }
        self.cancel_drag();
        let pane = self.focus;
        if self.panel.zoomed == Some(pane) {
            self.panel.zoomed = None;
            self.set_status_info("restored layout");
        } else {
            if pane != PaneId::Main {
                self.panel.set_collapsed(pane, false);
            }
            self.panel.zoomed = Some(pane);
            if matches!(pane, PaneId::Workspace | PaneId::Files) {
                self.panel.last_sidebar_focus = pane;
            }
            self.set_status_info(format!("zoomed {}", pane.name()));
        }
    }

    fn expand_pane(&mut self, pane: PaneId) {
        if pane == PaneId::Main {
            return;
        }
        if self.panel.is_collapsed(pane) {
            self.panel.set_collapsed(pane, false);
            if matches!(pane, PaneId::Workspace | PaneId::Files) {
                self.panel.last_sidebar_focus = pane;
            }
            self.focus_pane(pane);
            self.set_status_info(format!("expanded {}", pane.name()));
        }
    }

    fn toggle_pane_collapse(&mut self, pane: PaneId) {
        if !self.layout_controls_available() {
            self.set_status_error("layout controls require wide layout");
            return;
        }
        if pane == PaneId::Main {
            self.set_status_error("Main pane cannot be collapsed");
            return;
        }
        self.cancel_drag();
        if self.panel.is_collapsed(pane) {
            self.expand_pane(pane);
            return;
        }
        if self.panel.zoomed == Some(pane) {
            self.panel.zoomed = None;
        }
        self.panel.set_collapsed(pane, true);
        match pane {
            PaneId::Workspace => {
                if !self.panel.is_collapsed(PaneId::Files) {
                    self.focus_pane(PaneId::Files);
                } else {
                    self.focus_pane(PaneId::Main);
                }
            }
            PaneId::Files => {
                if !self.panel.is_collapsed(PaneId::Workspace) {
                    self.focus_pane(PaneId::Workspace);
                } else {
                    self.focus_pane(PaneId::Main);
                }
            }
            PaneId::Logs => self.focus_pane(PaneId::Main),
            PaneId::Main => {}
        }
        self.set_status_info(format!("collapsed {}", pane.name()));
    }

    fn toggle_collapse_focused(&mut self) {
        self.toggle_pane_collapse(self.focus);
    }

    fn activate_pane_hit(&mut self, hit: PaneHit) {
        self.cancel_drag();
        match hit.control {
            PaneControl::Collapse => self.toggle_pane_collapse(hit.pane),
            PaneControl::Zoom => {
                self.focus_pane(hit.pane);
                self.toggle_zoom();
            }
            PaneControl::ExpandStub | PaneControl::Rail => self.expand_pane(hit.pane),
        }
    }

    fn toggle_sidebar(&mut self) {
        if !self.layout_controls_available() {
            self.set_status_error("layout controls require wide layout");
            return;
        }
        self.cancel_drag();
        if self.panel.sidebar_both_collapsed() {
            let target = if matches!(
                self.panel.last_sidebar_focus,
                PaneId::Workspace | PaneId::Files
            ) {
                self.panel.last_sidebar_focus
            } else {
                PaneId::Workspace
            };
            self.panel.set_collapsed(PaneId::Workspace, false);
            self.panel.set_collapsed(PaneId::Files, false);
            self.focus_pane(target);
            self.set_status_info("sidebar shown");
        } else {
            self.panel.set_collapsed(PaneId::Workspace, true);
            self.panel.set_collapsed(PaneId::Files, true);
            if matches!(
                self.panel.zoomed,
                Some(PaneId::Workspace) | Some(PaneId::Files)
            ) {
                self.panel.zoomed = None;
            }
            if matches!(self.focus, PaneId::Workspace | PaneId::Files) {
                self.focus_pane(PaneId::Main);
            }
            self.set_status_info("sidebar collapsed");
        }
    }

    fn toggle_logs(&mut self) {
        if !self.layout_controls_available() {
            self.set_status_error("layout controls require wide layout");
            return;
        }
        self.cancel_drag();
        if self.panel.is_collapsed(PaneId::Logs) {
            self.panel.set_collapsed(PaneId::Logs, false);
            self.focus_pane(PaneId::Logs);
            self.set_status_info("logs expanded");
        } else {
            if self.panel.zoomed == Some(PaneId::Logs) {
                self.panel.zoomed = None;
            }
            self.panel.set_collapsed(PaneId::Logs, true);
            if self.focus == PaneId::Logs {
                self.focus_pane(PaneId::Main);
            }
            self.set_status_info("logs collapsed");
        }
    }

    fn edit_dirty(&self) -> bool {
        self.edit
            .as_ref()
            .map(|edit| edit.is_dirty())
            .unwrap_or(false)
    }

    fn open_unsaved(&mut self, pending: PendingAction) {
        self.modal_error = None;
        self.clear_confirm_hits();
        self.confirm = Some(ConfirmKind::Unsaved { pending });
        self.palette_open = false;
        self.help_open = false;
        self.filter_active = false;
        self.files_filter_active = false;
        self.cancel_drag();
    }

    fn guard_edit(&mut self, pending: PendingAction) -> bool {
        if self.edit_dirty() {
            self.open_unsaved(pending);
            false
        } else {
            true
        }
    }

    fn close_edit_session(&mut self) {
        if let Some(edit) = self.edit.take() {
            let rel = edit.current_rel();
            if !edit.new_file {
                if let Some(rel) = rel {
                    self.main_view = MainView::File(rel);
                } else {
                    self.main_view = MainView::Details;
                }
            } else {
                self.main_view = MainView::Details;
            }
            self.preview_cache = None;
            self.main_scroll = 0;
            self.cancel_drag();
        }
    }

    fn toggle_edit_gate(&mut self, flags: &Flags, now_ms: u64) {
        self.cancel_drag();
        if self.edit_lock.is_some() {
            self.set_status_error("editing disabled in this mode");
            return;
        }
        if self.edit_enabled {
            if self.edit_dirty() {
                self.open_unsaved(PendingAction::CloseEditByToggleOff);
                return;
            }
            self.edit_enabled = false;
            self.close_edit_session();
            self.set_status_info("edit off");
        } else {
            self.edit_enabled = true;
            self.set_status_info("edit on");
        }
        let _ = (flags, now_ms);
    }

    fn filtered_file_indices(&self) -> Vec<usize> {
        let Some(tree) = &self.files else {
            return Vec::new();
        };
        let query = self.files_filter_query.to_lowercase();
        tree.rows()
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                query.is_empty()
                    || row.label.to_lowercase().contains(&query)
                    || row.rel.to_lowercase().contains(&query)
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn clamp_files_selection(&mut self) {
        let count = self.filtered_file_indices().len();
        if count == 0 {
            self.files_selection = 0;
            self.files_scroll = 0;
        } else if self.files_selection >= count {
            self.files_selection = count - 1;
        }
    }

    fn selected_file_row(&self) -> Option<FileRow> {
        let indices = self.filtered_file_indices();
        if indices.is_empty() {
            return None;
        }
        let pos = self.files_selection.min(indices.len() - 1);
        let row_index = indices[pos];
        self.files.as_ref()?.rows().get(row_index).cloned()
    }

    fn selected_file_rel(&self) -> Option<String> {
        self.selected_file_row().map(|row| row.rel)
    }

    fn select_file_rel(&mut self, rel: &str) -> bool {
        let indices = self.filtered_file_indices();
        for (pos, row_index) in indices.into_iter().enumerate() {
            if self
                .files
                .as_ref()
                .and_then(|tree| tree.rows().get(row_index))
                .map(|row| row.rel == rel)
                .unwrap_or(false)
            {
                self.files_selection = pos;
                return true;
            }
        }
        self.clamp_files_selection();
        false
    }

    fn files_viewport_h(&self) -> usize {
        self.last_layout
            .as_ref()
            .map(|layout| layout.inner_pane(PaneId::Files).height as usize)
            .unwrap_or(8)
            .max(1)
    }

    fn ensure_files_selection_visible(&mut self) {
        self.clamp_files_selection();
        let viewport = self.files_viewport_h();
        let count = self.filtered_file_indices().len();
        let max_scroll = count.saturating_sub(viewport);
        self.files_scroll = self.files_scroll.min(max_scroll);
        if self.files_selection < self.files_scroll {
            self.files_scroll = self.files_selection;
        } else if self.files_selection >= self.files_scroll + viewport {
            self.files_scroll = self.files_selection + 1 - viewport;
        }
        self.files_scroll = self.files_scroll.min(max_scroll);
    }

    fn refresh_files(&mut self) {
        self.cancel_drag();
        self.files_last_click = None;
        let previous = self.selected_file_rel();
        let mut error = None;
        if let Some(tree) = self.files.as_mut() {
            if let Err(err) = tree.refresh() {
                error = Some(sanitize_terminal_text(&err));
            }
        }
        if let Some(err) = error {
            self.files_error = Some(err);
        }
        if let Some(rel) = previous {
            self.select_file_rel(&rel);
        } else {
            self.clamp_files_selection();
        }
        self.preview_cache = None;
    }

    fn invalidate_preview(&mut self) {
        self.preview_cache = None;
    }

    fn cached_preview(&mut self, rel: &str) -> Result<FilePreview, String> {
        if let Some((key, result)) = &self.preview_cache {
            if key == rel {
                return result.clone();
            }
        }
        let result = match &self.files {
            Some(tree) => tree.preview(rel),
            None => Err(self
                .files_error
                .clone()
                .unwrap_or_else(|| "workspace files unavailable".to_string())),
        };
        self.preview_cache = Some((rel.to_string(), result.clone()));
        result
    }

    fn toggle_show_all(&mut self) {
        self.files_last_click = None;
        self.show_all = !self.show_all;
        let mut error = None;
        if let Some(tree) = self.files.as_mut() {
            if let Err(err) = tree.set_show_all(self.show_all) {
                error = Some(sanitize_terminal_text(&err));
            }
        }
        self.preview_cache = None;
        self.files_selection = 0;
        self.files_scroll = 0;
        self.cancel_drag();
        if let Some(err) = error {
            self.set_status_error(err);
        } else {
            self.set_status_info(format!(
                "show all {}",
                if self.show_all { "on" } else { "off" }
            ));
        }
    }

    fn toggle_main_wrap(&mut self) {
        self.main_wrap = !self.main_wrap;
        self.main_scroll = 0;
        self.cancel_drag();
        self.set_status_info(format!(
            "main wrap {}",
            if self.main_wrap { "on" } else { "off" }
        ));
    }

    fn start_edit_file(&mut self, rel: &str) -> Result<(), String> {
        can_edit(self).map_err(str::to_string)?;
        if is_protected_path(rel) {
            return Err("protected state directory is read-only".to_string());
        }
        let session = {
            let files = self
                .files
                .as_ref()
                .ok_or_else(|| "workspace files unavailable".to_string())?;
            EditSession::open(files.fs_root(), rel)?
        };
        self.edit = Some(session);
        self.main_view = MainView::File(rel.to_string());
        self.main_scroll = 0;
        self.preview_cache = None;
        self.focus_pane(PaneId::Main);
        self.set_status_info(format!("editing {}", sanitize_terminal_text(rel)));
        Ok(())
    }

    fn start_new_file_draft(&mut self, parent: &str, name: &str) -> Result<(), String> {
        can_edit(self).map_err(str::to_string)?;
        let session = EditSession::new_file(parent, name)?;
        let rel = session
            .current_rel()
            .ok_or_else(|| "invalid file name".to_string())?;
        let exists = {
            let files = self
                .files
                .as_ref()
                .ok_or_else(|| "workspace files unavailable".to_string())?;
            files.fs_root().path_exists_strict(&rel).map_err(|err| {
                format!(
                    "cannot check file: {}",
                    sanitize_terminal_text(&err.to_string())
                )
            })?
        };
        if exists {
            return Err("file already exists".to_string());
        }
        self.edit = Some(session);
        self.main_view = MainView::File(rel);
        self.main_scroll = 0;
        self.preview_cache = None;
        self.focus_pane(PaneId::Main);
        self.set_status_info("new file draft (unsaved)");
        Ok(())
    }

    fn save_current_edit(&mut self) -> Result<Option<String>, String> {
        can_edit(self).map_err(str::to_string)?;
        let clean_existing = self
            .edit
            .as_ref()
            .map(|edit| !edit.new_file && !edit.is_dirty())
            .unwrap_or(false);
        if clean_existing {
            let rel = self.edit.as_ref().and_then(|edit| edit.current_rel());
            self.set_status_info("no changes");
            return Ok(rel);
        }
        let was_new;
        let rel;
        let save_outcome;
        {
            let edit_slot = &mut self.edit;
            let files_slot = &self.files;
            let edit = edit_slot
                .as_mut()
                .ok_or_else(|| "no edit session".to_string())?;
            let root = files_slot
                .as_ref()
                .ok_or_else(|| "workspace files unavailable".to_string())?
                .fs_root();
            was_new = edit.new_file;
            let outcome = edit.save(root)?;
            rel = edit.current_rel();
            save_outcome = Some(outcome);
        }
        let _ = was_new;
        self.invalidate_preview();
        self.refresh_files();
        if let (Some(rel), Some(outcome)) = (&rel, save_outcome) {
            self.select_file_rel(rel);
            self.main_view = MainView::File(rel.clone());
            self.set_status_success(save_status_text(rel, outcome));
        }
        Ok(rel)
    }

    fn execute_pending(
        &mut self,
        pending: PendingAction,
        flags: &Flags,
        now_ms: u64,
    ) -> KeyOutcome {
        match pending {
            PendingAction::Quit => KeyOutcome::Quit,
            PendingAction::ExitEdit => {
                self.close_edit_session();
                KeyOutcome::Continue
            }
            PendingAction::SelectWorkspaceNode(selection) => {
                self.close_edit_session();
                self.set_selection(selection, flags);
                self.focus_pane(PaneId::Workspace);
                KeyOutcome::Continue
            }
            PendingAction::ExecuteTargetAction {
                selection,
                action_id,
            } => {
                self.close_edit_session();
                self.set_selection(selection, flags);
                self.focus_pane(PaneId::Workspace);
                let _ = self.dispatch_action(action_id, flags, now_ms);
                KeyOutcome::Continue
            }
            PendingAction::SelectFile(rel) => {
                self.close_edit_session();
                self.main_view = MainView::File(rel.clone());
                self.main_scroll = 0;
                self.select_file_rel(&rel);
                self.invalidate_preview();
                let _ = self.cached_preview(&rel);
                self.focus_pane(PaneId::Main);
                KeyOutcome::Continue
            }
            PendingAction::Refresh => {
                self.refresh(flags);
                KeyOutcome::Continue
            }
            PendingAction::FileOp(kind) => {
                self.execute_file_op(kind, flags, now_ms);
                KeyOutcome::Continue
            }
            PendingAction::ExecutionStart(verb) => {
                self.start_execution(verb, flags);
                KeyOutcome::Continue
            }
            PendingAction::CloseEditByToggleOff => {
                self.close_edit_session();
                self.edit_enabled = false;
                self.set_status_info("edit off");
                KeyOutcome::Continue
            }
        }
    }

    fn open_file_preview(&mut self, rel: &str, flags: &Flags, now_ms: u64) {
        if self.guard_edit(PendingAction::SelectFile(rel.to_string())) {
            let _ = self.execute_pending(PendingAction::SelectFile(rel.to_string()), flags, now_ms);
        }
    }

    fn activate_files_row(&mut self, row: &FileRow, flags: &Flags, now_ms: u64) {
        match row.kind {
            FileRowKind::Dir => {
                if let Some(tree) = self.files.as_mut() {
                    let _ = tree.toggle(&row.rel);
                }
                self.invalidate_preview();
                let rel = row.rel.clone();
                self.select_file_rel(&rel);
                self.ensure_files_selection_visible();
            }
            FileRowKind::File => self.open_file_preview(&row.rel, flags, now_ms),
            _ => self.set_status_error("file is not a regular file"),
        }
    }

    fn selected_parent_dir(&self) -> String {
        match self.selected_file_row() {
            Some(row) if row.kind == FileRowKind::Dir => row.rel,
            Some(row) => parent_rel(&row.rel).to_string(),
            None => String::new(),
        }
    }

    fn request_file_op(&mut self, kind: FileOpKind, flags: &Flags, now_ms: u64) {
        if let Err(reason) = can_edit(self) {
            self.set_status_error(reason);
            return;
        }
        let prompt_first = matches!(
            kind,
            FileOpKind::RenamePrompt(_) | FileOpKind::DeletePrompt(_)
        );
        if !prompt_first && !self.guard_edit(PendingAction::FileOp(kind.clone())) {
            return;
        }
        if prompt_first {
            // Confirmations/prompts appear before the unsaved guard resolves.
            self.execute_file_op(kind, flags, now_ms);
            return;
        }
        self.execute_file_op(kind, flags, now_ms);
    }

    fn execute_file_op(&mut self, kind: FileOpKind, flags: &Flags, now_ms: u64) {
        match kind {
            FileOpKind::NewFilePrompt(parent) => {
                self.modal_error = None;
                self.clear_confirm_hits();
                self.file_prompt = Some(FilePrompt::NewFile { parent });
                self.prompt_input.clear();
                self.palette_open = false;
                self.help_open = false;
                self.filter_active = false;
                self.files_filter_active = false;
                self.cancel_drag();
            }
            FileOpKind::NewFolderPrompt(parent) => {
                self.modal_error = None;
                self.clear_confirm_hits();
                self.file_prompt = Some(FilePrompt::NewFolder { parent });
                self.prompt_input.clear();
                self.palette_open = false;
                self.help_open = false;
                self.filter_active = false;
                self.files_filter_active = false;
                self.cancel_drag();
            }
            FileOpKind::RenamePrompt(rel) => {
                self.modal_error = None;
                self.clear_confirm_hits();
                self.file_prompt = Some(FilePrompt::Rename { rel });
                self.prompt_input.clear();
                self.palette_open = false;
                self.help_open = false;
                self.filter_active = false;
                self.files_filter_active = false;
                self.cancel_drag();
            }
            FileOpKind::DeletePrompt(rel) => {
                self.open_delete_confirm(&rel);
            }
            FileOpKind::EditFile(rel) => {
                if let Err(error) = self.start_edit_file(&rel) {
                    self.set_status_error(error);
                }
            }
            FileOpKind::DeleteConfirmed(rel) => {
                let pending = PendingAction::FileOp(FileOpKind::DeleteConfirmed(rel.clone()));
                if self.guard_edit(pending) {
                    self.perform_delete(&rel);
                }
            }
            FileOpKind::RenameApply { rel, new_name } => {
                let pending = PendingAction::FileOp(FileOpKind::RenameApply {
                    rel: rel.clone(),
                    new_name: new_name.clone(),
                });
                if self.guard_edit(pending) {
                    match self.perform_rename(&rel, &new_name) {
                        Ok(new_rel) => self.set_status_success(format!(
                            "renamed to {}",
                            sanitize_terminal_text(&new_rel)
                        )),
                        Err(err) => self.set_status_error(sanitize_terminal_text(&err)),
                    }
                }
            }
        }
        let _ = (flags, now_ms);
    }

    fn open_delete_confirm(&mut self, rel: &str) {
        self.modal_error = None;
        self.clear_confirm_hits();
        if is_protected_path(rel) {
            self.set_status_error("protected state directory is read-only");
            return;
        }
        let recursive = self
            .files
            .as_ref()
            .and_then(|tree| {
                tree.rows()
                    .iter()
                    .find(|row| row.rel == rel)
                    .map(|row| row.kind == FileRowKind::Dir)
            })
            .unwrap_or(false);
        self.confirm = Some(ConfirmKind::Delete {
            rel: rel.to_string(),
            recursive,
        });
        self.palette_open = false;
        self.help_open = false;
        self.filter_active = false;
        self.files_filter_active = false;
        self.cancel_drag();
    }

    fn perform_delete(&mut self, rel: &str) {
        let mut error = None;
        if let Some(tree) = self.files.as_mut() {
            if let Err(err) = tree.delete(rel) {
                error = Some(sanitize_terminal_text(&err));
            }
        }
        if let Some(err) = error {
            self.set_status_error(err);
            return;
        }
        let prefix = format!("{rel}/");
        let edit_affected = self
            .edit
            .as_ref()
            .and_then(|edit| edit.current_rel())
            .map(|cur| cur == rel || cur.starts_with(&prefix))
            .unwrap_or(false);
        if edit_affected {
            self.edit = None;
            self.main_view = MainView::Details;
            self.main_scroll = 0;
        }
        if let MainView::File(main_rel) = &self.main_view {
            if main_rel == rel || main_rel.starts_with(&prefix) {
                self.main_view = MainView::Details;
                self.main_scroll = 0;
            }
        }
        self.invalidate_preview();
        self.refresh_files();
        self.clamp_files_selection();
        self.set_status_success(format!("deleted {}", sanitize_terminal_text(rel)));
    }

    fn perform_rename(&mut self, rel: &str, new_name: &str) -> Result<String, String> {
        let new_rel = {
            let tree = self
                .files
                .as_mut()
                .ok_or_else(|| "workspace files unavailable".to_string())?;
            tree.rename(rel, new_name)?
        };
        let prefix = format!("{rel}/");
        if let Some(edit) = self.edit.as_mut() {
            if let Some(cur) = edit.current_rel() {
                let updated = if cur == rel {
                    Some(new_rel.clone())
                } else {
                    cur.strip_prefix(&prefix)
                        .map(|rest| format!("{new_rel}/{rest}"))
                };
                if let Some(updated) = updated {
                    edit.rename_target(&updated)?;
                }
            }
        }
        if let MainView::File(main_rel) = self.main_view.clone() {
            let updated = if main_rel == rel {
                Some(new_rel.clone())
            } else {
                main_rel
                    .strip_prefix(&prefix)
                    .map(|rest| format!("{new_rel}/{rest}"))
            };
            if let Some(updated) = updated {
                self.main_view = MainView::File(updated);
                self.preview_cache = None;
            }
        }
        self.invalidate_preview();
        self.refresh_files();
        self.select_file_rel(&new_rel);
        Ok(new_rel)
    }

    fn submit_file_prompt(&mut self) {
        let Some(prompt) = self.file_prompt.clone() else {
            return;
        };
        let input = self.prompt_input.clone();
        match prompt {
            FilePrompt::NewFile { parent } => match self.start_new_file_draft(&parent, &input) {
                Ok(()) => {
                    self.file_prompt = None;
                    self.prompt_input.clear();
                    self.modal_error = None;
                    if let Some(tree) = self.files.as_mut() {
                        if !parent.is_empty() {
                            let _ = tree.set_expanded(&parent, true);
                        }
                    }
                }
                Err(err) => self.set_modal_error(err),
            },
            FilePrompt::NewFolder { parent } => {
                if let Err(reason) = can_edit(self) {
                    self.set_modal_error(reason);
                    return;
                }
                let result = {
                    let Some(tree) = self.files.as_mut() else {
                        self.set_modal_error("workspace files unavailable");
                        return;
                    };
                    tree.create_dir(&parent, &input)
                };
                match result {
                    Ok(rel) => {
                        self.file_prompt = None;
                        self.prompt_input.clear();
                        self.modal_error = None;
                        self.invalidate_preview();
                        self.refresh_files();
                        self.select_file_rel(&rel);
                        self.set_status_success(format!(
                            "created folder {}",
                            sanitize_terminal_text(&rel)
                        ));
                    }
                    Err(err) => self.set_modal_error(err),
                }
            }
            FilePrompt::Rename { rel } => {
                if let Err(reason) = can_edit(self) {
                    self.set_modal_error(reason);
                    return;
                }
                let pending = PendingAction::FileOp(FileOpKind::RenameApply {
                    rel: rel.clone(),
                    new_name: input.clone(),
                });
                if !self.guard_edit(pending) {
                    self.file_prompt = None;
                    self.prompt_input.clear();
                    return;
                }
                match self.perform_rename(&rel, &input) {
                    Ok(new_rel) => {
                        self.file_prompt = None;
                        self.prompt_input.clear();
                        self.modal_error = None;
                        self.set_status_success(format!(
                            "renamed to {}",
                            sanitize_terminal_text(&new_rel)
                        ));
                    }
                    Err(err) => self.set_modal_error(err),
                }
            }
        }
    }

    fn full_screen_context(&self, verb: &'static str) -> Result<ExecPlan, &'static str> {
        let selection = execution_context(self)?;
        self.exec_plan_for_selection_value(&selection, verb)
    }

    fn request_execution(&mut self, verb: &'static str, flags: &Flags, now_ms: u64) -> KeyOutcome {
        if let Some(reason) = self.disabled {
            self.set_status_error(format!("action disabled: {reason}"));
            return KeyOutcome::Continue;
        }
        if self.running.is_some() {
            self.set_status_error("execution already running");
            return KeyOutcome::Continue;
        }
        if !self.guard_edit(PendingAction::ExecutionStart(verb)) {
            return KeyOutcome::Continue;
        }
        let _ = now_ms;
        match self.full_screen_context(verb) {
            Ok(plan) => self.spawn_execution(plan, flags),
            Err(status) => self.set_status_error(status),
        }
        KeyOutcome::Continue
    }

    fn confirm_cancel(&mut self) {
        if matches!(self.confirm, Some(ConfirmKind::Clean { .. })) {
            self.palette_open = false;
        }
        self.confirm = None;
        self.modal_error = None;
        self.clear_confirm_hits();
        self.cancel_drag();
    }

    fn confirm_accept(&mut self, flags: &Flags, now_ms: u64) -> KeyOutcome {
        let Some(confirm) = self.confirm.clone() else {
            return KeyOutcome::Continue;
        };
        match confirm {
            ConfirmKind::Delete { rel, .. } => {
                self.confirm = None;
                self.modal_error = None;
                self.clear_confirm_hits();
                let pending = PendingAction::FileOp(FileOpKind::DeleteConfirmed(rel.clone()));
                if self.guard_edit(pending) {
                    self.perform_delete(&rel);
                }
                KeyOutcome::Continue
            }
            ConfirmKind::Clean { target } => {
                let current = selection_parent_target(&self.selection)
                    .map(|key| Selection::Node(key.clone()))
                    .unwrap_or(Selection::Section(NodeKind::Target));
                if target == current && self.palette_action_enabled("target.clean").is_ok() {
                    self.confirm = None;
                    self.modal_error = None;
                    self.clear_confirm_hits();
                    self.palette_open = false;
                    self.execute_action("target.clean", flags, now_ms);
                } else {
                    self.confirm = None;
                    self.modal_error = None;
                    self.clear_confirm_hits();
                    self.palette_open = false;
                    if let Err(reason) = self.palette_action_enabled("target.clean") {
                        self.set_status_error(format!("action disabled: {reason}"));
                    } else {
                        self.set_status_error("clean confirmation invalidated");
                    }
                }
                KeyOutcome::Continue
            }
            ConfirmKind::Unsaved { .. } => KeyOutcome::Continue,
        }
    }

    fn confirm_unsaved_save(&mut self, flags: &Flags, now_ms: u64) -> KeyOutcome {
        let Some(ConfirmKind::Unsaved { pending }) = self.confirm.clone() else {
            return KeyOutcome::Continue;
        };
        match self.save_current_edit() {
            Ok(_) => {
                self.confirm = None;
                self.modal_error = None;
                self.clear_confirm_hits();
                self.execute_pending(pending, flags, now_ms)
            }
            Err(error) => {
                let message = sanitize_terminal_text(&error);
                self.set_modal_error(message.clone());
                self.set_status_error(message);
                KeyOutcome::Continue
            }
        }
    }

    fn confirm_unsaved_discard(&mut self, flags: &Flags, now_ms: u64) -> KeyOutcome {
        let Some(ConfirmKind::Unsaved { pending }) = self.confirm.clone() else {
            return KeyOutcome::Continue;
        };
        self.confirm = None;
        self.modal_error = None;
        self.clear_confirm_hits();
        self.close_edit_session();
        self.execute_pending(pending, flags, now_ms)
    }

    fn move_files_selection(&mut self, delta: isize) {
        let count = self.filtered_file_indices().len();
        if count == 0 {
            self.files_selection = 0;
            self.files_scroll = 0;
            return;
        }
        let current = self.files_selection.min(count - 1);
        let next = (current as isize + delta).clamp(0, count as isize - 1) as usize;
        self.files_selection = next;
        self.ensure_files_selection_visible();
    }

    fn files_edge(&mut self, last: bool) {
        let count = self.filtered_file_indices().len();
        if count == 0 {
            self.files_selection = 0;
            return;
        }
        self.files_selection = if last { count - 1 } else { 0 };
        self.ensure_files_selection_visible();
    }

    fn files_page(&mut self, pages: isize) {
        let page = self.files_viewport_h() as isize;
        self.move_files_selection(pages * page);
    }

    fn main_viewport(&self) -> Rect {
        self.last_layout
            .as_ref()
            .map(|layout| layout.inner_pane(PaneId::Main))
            .unwrap_or(Rect::new(0, 0, 60, 12))
    }

    fn scroll_main_by(&mut self, delta: isize) {
        let inner = self.main_viewport();
        if self.edit.is_some() {
            let width = main_content_width(self, inner)
                .map(|(width, _)| width)
                .unwrap_or(inner.width as usize);
            let total = self
                .edit
                .as_ref()
                .map(|edit| edit_cursor_visual_for(edit, width).2)
                .unwrap_or(0);
            let max_top = total.saturating_sub(inner.height as usize);
            self.main_scroll = if delta < 0 {
                self.main_scroll.saturating_sub(delta.unsigned_abs())
            } else {
                (self.main_scroll + delta as usize).min(max_top)
            };
        } else if matches!(self.main_view, MainView::File(_)) {
            let rows = main_preview_rows(self, inner.width as usize);
            let max_top = rows.len().saturating_sub(inner.height as usize);
            self.main_scroll = if delta < 0 {
                self.main_scroll.saturating_sub(delta.unsigned_abs())
            } else {
                (self.main_scroll + delta as usize).min(max_top)
            };
        } else {
            self.scroll_details_by(delta, inner.width, inner.height);
        }
    }

    fn main_home(&mut self) {
        let inner = self.main_viewport();
        if self.edit.is_some() || matches!(self.main_view, MainView::File(_)) {
            self.main_scroll = 0;
        } else {
            self.detail_scroll = 0;
            let _ = inner;
        }
    }

    fn main_end(&mut self) {
        let inner = self.main_viewport();
        if self.edit.is_some() {
            let width = main_content_width(self, inner)
                .map(|(width, _)| width)
                .unwrap_or(inner.width as usize);
            let total = self
                .edit
                .as_ref()
                .map(|edit| edit_cursor_visual_for(edit, width).2)
                .unwrap_or(0);
            self.main_scroll = total.saturating_sub(inner.height as usize);
        } else if matches!(self.main_view, MainView::File(_)) {
            let total = main_preview_rows(self, inner.width as usize).len();
            self.main_scroll = total.saturating_sub(inner.height as usize);
        } else {
            let (total, viewport) = details_geometry(self, inner);
            self.detail_scroll = total.saturating_sub(viewport);
        }
    }

    fn ensure_edit_cursor_visible(&mut self) {
        let inner = self.main_viewport();
        let width = main_content_width(self, inner)
            .map(|(width, _)| width)
            .unwrap_or(inner.width.max(1) as usize);
        let Some((cursor_row, _col, total_rows)) = edit_cursor_visual(&self.edit, width) else {
            return;
        };
        let viewport = inner.height as usize;
        if viewport == 0 {
            return;
        }
        let max_top = total_rows.saturating_sub(viewport);
        if cursor_row < self.main_scroll {
            self.main_scroll = cursor_row;
        } else if cursor_row >= self.main_scroll + viewport {
            self.main_scroll = cursor_row + 1 - viewport;
        }
        self.main_scroll = self.main_scroll.min(max_top);
    }
}

fn execution_context(app: &App) -> Result<Selection, &'static str> {
    if app.focus == PaneId::Workspace
        || (app.focus == PaneId::Main && matches!(app.main_view, MainView::Details))
    {
        Ok(normalize_selection_for_execution(&app.selection))
    } else {
        Err("execution needs a Workspace target")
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
        "Layout: IDE at width >= 100 and body >= 18; otherwise Compact/Stacked/Single fallback with four focusable views Workspace, Files (full body), Main, Logs; footer Files/Back toggles full-body Files",
        "Panes: Workspace and Files sidebar; Main Details/preview/edit; Logs below Main",
        "Layout: z toggles pane zoom; h folds/expands focused tool pane; click title buttons or collapsed stubs; rail restores hidden sidebar",
        "Workspace: j/k/Up/Down select; PgUp/PgDn/Home/End; Enter/Space expand/run or jump; Left/Right collapse/expand; target Actions group lists Build/Test/Pack/Run/Clean (unsupported disabled with reason); / filter",
        "Files: j/k select; Enter/Space or double-click file previews in Main; Right/Left or click toggles dirs; n new file; N new folder; F2 rename; Delete delete; e edit; a Show all; / filter; default-visible dot directories (protected dirs stay read-only)",
        "Main: j/k/PgUp/PgDn/Home/End scroll; w wrap; e edit previewed file; Details action bar Left/Right focus action buttons, Enter run, Esc leave focus; Esc back to last navigator; / filter workspace",
        "Logs: j/k/PgUp/PgDn/Home/End scroll; f follow; w wrap; Clear l; g/G top/bottom; Logs action bar Left/Right focus action buttons, Enter run; x cancel running execution",
        "Edit: type text; Enter newline; Tab spaces; arrows/Home/End/PgUp/PgDn; Ctrl-S save; Ctrl-Z undo; Ctrl-Y redo; Esc exit with unsaved guard",
        "Edit gate: Ctrl-E toggles editing (default off); --dry-run/--frozen lock editing off; writes refused while off; [ro] marks protected/read-only files; save statuses report saved <rel> with durability best-effort/unconfirmed variants",
        "Hidden directories such as .pixi/.polyorch/.git are default-visible dot directories (protected dirs stay read-only); Show all reveals hidden dotfiles",
        "Execution: b/t/p/r/c from Workspace or Main Details; Details action bar buttons mirror target build/test/pack/run/clean and task run; task supports run only (r); x/Ctrl-C cancel; q quits (reaps child); Ctrl-Z suspend outside Edit",
        "Action Palette: Ctrl-P or : opens; type to filter; Up/Down select; Enter run; Esc close; clean requires confirmation",
        "Help: ? toggles; Esc closes; j/k/PgUp/PgDn/Home/End scroll",
        "Mouse: click visible panes/rows/Details action buttons/footer; wheel hovered pane; scrollbar drag/track; confirm buttons; --no-mouse keyboard-only fallback",
        "Copy/paste: mouse capture intercepts terminal selection; use --no-mouse or terminal bypass modifier such as Shift/Option for copy-paste/clipboard selection",
        "Filter: / live filter focused navigator; Enter apply; Esc clear; Up/Down select",
        "Refresh: F5 or Ctrl-R read-only query preserves selection/expansion/filter/logs",
        "No color: --no-color or non-empty NO_COLOR disables colors; success/error tokens stay bold",
        "Full-screen interactive mode; line mode: --plain or non-TTY/CI/TERM unavailable/dumb/dry-run",
        "Thin frontend: existing query/NDJSON engine; selected local file contents stay in memory and are never logged; child redaction and cleanup",
        "Notes: Ctrl-E edit toggle; Show all a; Main is never collapsed; protected state directories stay read-only; --dry-run/--frozen lock editing",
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

pub(crate) fn save_status_text(rel: &str, outcome: WriteOutcome) -> String {
    let rel = sanitize_terminal_text(rel);
    match outcome {
        WriteOutcome::Synced => format!("saved {rel}"),
        WriteOutcome::DurabilityUnsupported => {
            format!("saved {rel} (durability best-effort)")
        }
        WriteOutcome::DurabilityUnconfirmed => {
            format!("saved {rel} (durability unconfirmed)")
        }
    }
}

fn edit_sanitized_rows(edit: &EditSession, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut rows = Vec::new();
    for line in &edit.lines {
        let sanitized = sanitize_terminal_text(line);
        rows.extend(wrap_line_display(&sanitized, width, true));
    }
    if rows.is_empty() {
        rows.push(String::new());
    }
    rows
}

fn edit_content_width(edit: &EditSession, inner: Rect) -> (usize, bool) {
    let full_width = (inner.width as usize).max(1);
    let viewport = inner.height as usize;
    if inner.width >= 2 && viewport > 0 {
        let full_rows = edit_cursor_visual_for(edit, full_width).2;
        if full_rows > viewport {
            return (full_width - 1, true);
        }
    }
    (full_width, false)
}

fn main_content_width(app: &App, inner: Rect) -> Option<(usize, bool)> {
    app.edit
        .as_ref()
        .map(|edit| edit_content_width(edit, inner))
}

fn edit_total_rows(edit: &Option<EditSession>, width: usize) -> usize {
    edit.as_ref()
        .map(|session| edit_cursor_visual_for(session, width).2)
        .unwrap_or(0)
}

fn edit_cursor_visual_for(edit: &EditSession, width: usize) -> (usize, usize, usize) {
    let width = width.max(1);
    let mut total_before = 0usize;
    let mut total_rows = 0usize;
    let mut cursor_abs = (0usize, 0usize);
    for (line_index, line) in edit.lines.iter().enumerate() {
        let sanitized = sanitize_terminal_text(line);
        let rows = wrap_line_display(&sanitized, width, true);
        let row_count = rows.len();
        if line_index == edit.cursor_row {
            let prefix: String = line.chars().take(edit.cursor_col).collect();
            let sanitized_prefix = sanitize_terminal_text(&prefix);
            let cursor_byte = sanitized_prefix.len().min(sanitized.len());
            let prefix_width = display_width(&sanitized_prefix);
            let mut chosen_row = None;
            let mut last_row_index = 0usize;
            for_each_wrapped_row(&sanitized, width, true, |row_index, start, end| {
                if chosen_row.is_none() && cursor_byte >= start && cursor_byte < end {
                    chosen_row = Some((
                        row_index,
                        display_width(&sanitized[start..cursor_byte.min(end)]),
                    ));
                }
                last_row_index = row_index;
                true
            });
            let (mut row, mut col) = match chosen_row {
                Some(pair) => pair,
                None => {
                    if cursor_byte >= sanitized.len() {
                        let last = rows.last().cloned().unwrap_or_default();
                        (last_row_index, display_width(&last))
                    } else {
                        (last_row_index, prefix_width)
                    }
                }
            };
            if col >= width {
                row += 1;
                col = 0;
            }
            cursor_abs = (total_before + row, col);
        }
        total_before += row_count;
        total_rows += row_count;
    }
    if cursor_abs.0 >= total_rows {
        total_rows = cursor_abs.0 + 1;
    }
    (cursor_abs.0, cursor_abs.1, total_rows)
}

fn edit_cursor_visual(edit: &Option<EditSession>, width: usize) -> Option<(usize, usize, usize)> {
    edit.as_ref()
        .map(|session| edit_cursor_visual_for(session, width))
}

fn preview_rows_for(app: &mut App, rel: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    match app.cached_preview(rel) {
        Ok(preview) => {
            let mut rows = Vec::new();
            if preview.binary {
                rows.push("[binary file]".to_string());
            }
            if preview.invalid_utf8 {
                rows.push("[invalid UTF-8 - lossy preview]".to_string());
            }
            for line in &preview.lines {
                let sanitized = sanitize_terminal_text(line);
                rows.extend(wrap_line_display(&sanitized, width, app.main_wrap));
            }
            if preview.truncated {
                rows.push(format!("[truncated at {} bytes]", preview.bytes));
            }
            if rows.is_empty() {
                rows.push(String::new());
            }
            rows
        }
        Err(error) => vec![format!("error: {}", sanitize_terminal_text(&error))],
    }
}

fn main_preview_rows(app: &mut App, width: usize) -> Vec<String> {
    match app.main_view.clone() {
        MainView::File(rel) => preview_rows_for(app, &rel, width),
        MainView::Details => Vec::new(),
    }
}

fn edit_render_lines(
    edit: &EditSession,
    inner: Rect,
    scroll: usize,
    color: bool,
) -> Vec<Line<'static>> {
    if inner.width == 0 || inner.height == 0 {
        return Vec::new();
    }
    let (width, _) = edit_content_width(edit, inner);
    let rows = edit_sanitized_rows(edit, width);
    let (cursor_row, cursor_col, total_rows) = edit_cursor_visual_for(edit, width);
    let _ = color;
    let viewport = inner.height as usize;
    let mut lines = Vec::new();
    for index in scroll..scroll.saturating_add(viewport).min(total_rows) {
        let row = match rows.get(index) {
            Some(row) => row.clone(),
            None if index == cursor_row => String::new(),
            None => break,
        };
        if index == cursor_row {
            let mut prefix = String::new();
            let mut suffix = String::new();
            let mut cursor_glyph = " ".to_string();
            let mut used = 0usize;
            let mut placed = false;
            for ch in row.chars() {
                let w = char_display_width(ch);
                if !placed && used >= cursor_col {
                    cursor_glyph = ch.to_string();
                    placed = true;
                } else if placed {
                    suffix.push(ch);
                } else {
                    prefix.push(ch);
                    used += w;
                }
            }
            if !placed {
                cursor_glyph = " ".to_string();
            }
            let cursor_style = Style::default().add_modifier(Modifier::REVERSED);
            lines.push(Line::from(vec![
                Span::raw(prefix),
                Span::styled(cursor_glyph, cursor_style),
                Span::raw(suffix),
            ]));
        } else {
            lines.push(Line::from(row));
        }
    }
    lines
}

fn modal_prompt(app: &App) -> Option<String> {
    if let Some(confirm) = &app.confirm {
        match confirm {
            ConfirmKind::Delete { rel, recursive } => {
                let warning = if *recursive {
                    " (recursive delete)"
                } else {
                    ""
                };
                Some(format!(
                    "delete {}{}? Y/Enter confirm, N/Esc cancel",
                    sanitize_terminal_text(rel),
                    warning
                ))
            }
            ConfirmKind::Unsaved { .. } => {
                Some("unsaved changes: s/Enter save, d discard, Esc cancel".to_string())
            }
            ConfirmKind::Clean { target } => Some(format!(
                "Clean {}? Y/Enter confirm, N/Esc cancel",
                sanitize_terminal_text(&selection_selector(target))
            )),
        }
    } else if let Some(prompt) = &app.file_prompt {
        match prompt {
            FilePrompt::NewFile { parent } => Some(format!(
                "new file in {}: {}_",
                if parent.is_empty() {
                    "."
                } else {
                    parent.as_str()
                },
                sanitize_terminal_text(&app.prompt_input)
            )),
            FilePrompt::NewFolder { parent } => Some(format!(
                "new folder in {}: {}_",
                if parent.is_empty() {
                    "."
                } else {
                    parent.as_str()
                },
                sanitize_terminal_text(&app.prompt_input)
            )),
            FilePrompt::Rename { rel } => Some(format!(
                "rename {} to: {}_",
                sanitize_terminal_text(rel),
                sanitize_terminal_text(&app.prompt_input)
            )),
        }
    } else if app.palette_open {
        Some(palette_prompt(app))
    } else if app.help_open {
        Some("help: j/k scroll  ?/Esc close".to_string())
    } else if app.files_filter_active {
        Some(format!(
            "files filter: {}_ (Enter apply, Esc clear)",
            sanitize_terminal_text(&app.files_filter_query)
        ))
    } else if app.filter_active {
        Some(format!(
            "filter: {}_ (Enter apply, Esc clear)",
            sanitize_terminal_text(&app.filter_query)
        ))
    } else {
        None
    }
}

fn state_suffix(app: &App, compact: bool) -> String {
    let edit = if app.edit_enabled { "on" } else { "off" };
    let all = if app.show_all { "on" } else { "off" };
    let zoom = app.panel.zoomed.map(|pane| pane.name()).unwrap_or("none");
    if compact {
        format!("  e:{edit} a:{all} z:{zoom}")
    } else {
        format!("  edit:{edit}  all:{all}  zoom:{zoom}")
    }
}

fn truncate_display_width(text: &str, max: usize) -> String {
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let w = char_display_width(ch);
        if used + w > max {
            break;
        }
        out.push(ch);
        used += w;
    }
    out
}

fn compose_status_line(base: &str, suffix: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let suffix = sanitize_terminal_text(suffix);
    let suffix_w = display_width(&suffix);
    if suffix_w >= width {
        return truncate_display_width(&suffix, width);
    }
    let safe_base = sanitize_terminal_text(base);
    let base_clipped = truncate_display_width(&safe_base, width - suffix_w);
    format!("{base_clipped}{suffix}")
}

fn footer_token_plan(
    app: &App,
    layout: &LayoutAreas,
) -> (Vec<FooterHint>, Vec<FooterHint>, Option<String>) {
    let width = layout.footer_hints.map(|area| area.width).unwrap_or(0);
    let compact = width < 48;
    let fallback = layout.mode != LayoutMode::Ide;
    let leading =
        if layout.footer_status.is_some() || fallback {
            None
        } else {
            Some(modal_prompt(app).unwrap_or_else(|| {
                format!("focus:{}{}", app.focus.name(), state_suffix(app, true))
            }))
        };
    if app.confirm.is_some() {
        let required = if matches!(app.confirm, Some(ConfirmKind::Unsaved { .. })) {
            vec![
                FooterHint::plain("s/Enter save"),
                FooterHint::plain("d discard"),
                FooterHint::plain("Esc cancel"),
            ]
        } else {
            vec![
                FooterHint::plain("Y/Enter confirm"),
                FooterHint::plain("N/Esc cancel"),
            ]
        };
        return (required, Vec::new(), leading);
    }
    if app.file_prompt.is_some() {
        return (
            vec![
                FooterHint::plain("Enter confirm"),
                FooterHint::plain("Esc cancel"),
                FooterHint::plain("Ctrl-U clear"),
            ],
            Vec::new(),
            leading,
        );
    }
    if app.edit.is_some() {
        return (
            vec![
                FooterHint::plain("Ctrl-S save"),
                FooterHint::plain("Esc exit"),
                FooterHint::plain("Ctrl-Z undo"),
                FooterHint::plain("Ctrl-Y redo"),
            ],
            vec![
                FooterHint::plain("Arrows move"),
                FooterHint::plain("Enter newline"),
                FooterHint::plain("Tab spaces"),
            ],
            leading,
        );
    }
    if app.palette_open {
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
            leading,
        );
    }
    if app.files_filter_active || app.filter_active {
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
    let required = if fallback {
        let files_hint = if app.focus == PaneId::Files {
            FooterHint {
                text: "Back".to_string(),
                action: Some(FooterAction::Action("view.focus_files")),
            }
        } else {
            footer_action_hint("view.focus_files")
        };
        vec![
            FooterHint::plain("Tab"),
            files_hint,
            FooterHint {
                text: "Acts".to_string(),
                action: Some(FooterAction::Palette),
            },
            FooterHint::plain("?"),
            FooterHint::plain("q"),
        ]
    } else if compact {
        vec![
            FooterHint::plain("Tab"),
            FooterHint {
                text: "Acts".to_string(),
                action: Some(FooterAction::Palette),
            },
            FooterHint::plain("?"),
            FooterHint::plain("q"),
        ]
    } else {
        vec![
            FooterHint::plain("Tab focus"),
            footer_palette_hint(false),
            FooterHint::plain("? help"),
            FooterHint::plain("q quit"),
        ]
    };
    let run_action = match &app.selection {
        Selection::Node(key) if key.kind == NodeKind::Task => "task.run",
        _ => "target.run",
    };
    let optional: Vec<FooterHint> = match app.focus {
        PaneId::Workspace => vec![
            footer_action_hint("target.build"),
            footer_action_hint("target.test"),
            footer_action_hint(run_action),
            footer_action_hint("view.filter"),
        ],
        PaneId::Files => vec![
            footer_action_hint("files.open"),
            footer_action_hint("files.new"),
            footer_action_hint("files.new_folder"),
            footer_action_hint("files.rename"),
            footer_action_hint("files.delete"),
            footer_action_hint("files.edit"),
            footer_action_hint("files.toggle_show_all"),
            footer_action_hint("files.filter"),
        ],
        PaneId::Main => vec![
            FooterHint::plain("Scroll j/k"),
            footer_action_hint("main.toggle_wrap"),
            footer_action_hint("main.edit"),
            footer_action_hint("main.back"),
            footer_action_hint("view.filter"),
        ],
        PaneId::Logs => vec![
            FooterHint::plain("Scroll j/k"),
            footer_action_hint("logs.toggle_follow"),
            footer_action_hint("logs.toggle_wrap"),
            footer_action_hint("execution.cancel"),
        ],
    };
    (required, optional, leading)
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
            Row::ActionGroup { target } => {
                let glyph = if app.actions_group_expanded(target) {
                    "▾"
                } else {
                    "▸"
                };
                lines.push(Line::styled(format!("  {glyph} Actions"), base));
            }
            Row::Action { target, action_id } => {
                let action = action_def(action_id);
                let label = match action {
                    Some(action) => match action.shortcut {
                        Some(shortcut) => {
                            format!("{} {}", action.footer_label, shortcut)
                        }
                        None => action.footer_label.to_string(),
                    },
                    None => action_id.to_string(),
                };
                let enabled = target_action_verb(action_id)
                    .map(|verb| app.target_verb_enabled(target, verb).is_ok())
                    .unwrap_or(false);
                let suffix = if enabled { "" } else { " (disabled)" };
                let mut style = base;
                if !enabled {
                    style = style.add_modifier(Modifier::DIM);
                }
                lines.push(Line::styled(format!("      {label}{suffix}"), style));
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

fn details_action_ids(app: &App) -> Vec<&'static str> {
    let mut ids = Vec::new();
    match &app.selection {
        Selection::Node(key) if key.kind == NodeKind::Target => {
            ids.extend(target_action_ids().iter().copied());
        }
        Selection::ActionGroup { target } | Selection::TargetAction { target, .. }
            if target.kind == NodeKind::Target =>
        {
            ids.extend(target_action_ids().iter().copied());
        }
        Selection::Node(key) if key.kind == NodeKind::Task => ids.push("task.run"),
        _ => {}
    }
    if app.running.is_some() {
        ids.push("execution.cancel");
    }
    ids
}

const LOGS_ACTION_IDS: &[&str] = &[
    "logs.clear",
    "logs.toggle_follow",
    "logs.toggle_wrap",
    "logs.top",
    "logs.bottom",
];

fn logs_action_ids() -> &'static [&'static str] {
    LOGS_ACTION_IDS
}

fn logs_content_inner(inner: Rect) -> Rect {
    let bar_height = u16::from(inner.height > 0);
    Rect::new(
        inner.x,
        inner.y + bar_height,
        inner.width,
        inner.height.saturating_sub(bar_height),
    )
}

fn details_action_bar_height(app: &App, inner_height: u16) -> u16 {
    if inner_height > 0 && !details_action_ids(app).is_empty() {
        1
    } else {
        0
    }
}

fn details_content_inner(app: &App, inner: Rect) -> Rect {
    let bar_height = details_action_bar_height(app, inner.height);
    Rect::new(
        inner.x,
        inner.y + bar_height,
        inner.width,
        inner.height.saturating_sub(bar_height),
    )
}

fn details_geometry(app: &App, inner: Rect) -> (usize, usize) {
    let content = details_content_inner(app, inner);
    let (rows, _) = details_rows_for_inner(app, content);
    (rows.len(), content.height as usize)
}

#[derive(Clone, Debug)]
struct DetailActionButton {
    index: usize,
    action: ActionDef,
    label: String,
    rect: Rect,
    enabled: bool,
}

fn detail_action_button_label(action: ActionDef, compact: bool) -> String {
    if compact {
        match action.shortcut {
            Some(shortcut) => format!("[{shortcut}]"),
            None => format!("[{}]", action.footer_label),
        }
    } else {
        match action.shortcut {
            Some(shortcut) => format!("[{} {shortcut}]", action.footer_label),
            None => format!("[{}]", action.footer_label),
        }
    }
}

fn action_bar_buttons(app: &App, ids: &[&'static str], inner: Rect) -> Vec<DetailActionButton> {
    if ids.is_empty() || inner.width == 0 || inner.height == 0 {
        return Vec::new();
    }
    let actions: Vec<(usize, ActionDef)> = ids
        .iter()
        .enumerate()
        .filter_map(|(index, id)| action_def(id).map(|action| (index, action)))
        .collect();
    let full: Vec<String> = actions
        .iter()
        .map(|(_, action)| detail_action_button_label(*action, false))
        .collect();
    let compact: Vec<String> = actions
        .iter()
        .map(|(_, action)| detail_action_button_label(*action, true))
        .collect();
    let width = inner.width as usize;
    let full_width =
        full.iter().map(|label| display_width(label)).sum::<usize>() + full.len().saturating_sub(1);
    let labels = if full_width <= width { full } else { compact };
    let mut buttons = Vec::new();
    let mut x = inner.x;
    let right = inner.x.saturating_add(inner.width);
    for ((index, action), label) in actions.into_iter().zip(labels) {
        let label_width = display_width(&label) as u16;
        let visible_width = right.saturating_sub(x).min(label_width);
        if visible_width == 0 {
            break;
        }
        buttons.push(DetailActionButton {
            index,
            action,
            label,
            rect: Rect::new(x, inner.y, visible_width, 1),
            enabled: app.palette_action_enabled(action.id).is_ok(),
        });
        x = x.saturating_add(label_width).saturating_add(1);
        if x >= right {
            break;
        }
    }
    buttons
}

fn details_action_buttons(app: &App, inner: Rect) -> Vec<DetailActionButton> {
    action_bar_buttons(app, &details_action_ids(app), inner)
}

fn render_action_bar_buttons(
    frame: &mut Frame,
    buttons: &[DetailActionButton],
    focus: Option<usize>,
    hits: &mut Vec<DetailActionHit>,
) {
    for button in buttons {
        let mut style = Style::default();
        if !button.enabled {
            style = style.add_modifier(Modifier::DIM);
        }
        if focus == Some(button.index) {
            style = style.add_modifier(Modifier::REVERSED | Modifier::BOLD);
        }
        frame.render_widget(
            Paragraph::new(Line::styled(button.label.clone(), style)),
            button.rect,
        );
        hits.push(DetailActionHit {
            rect: button.rect,
            action_id: button.action.id,
            index: button.index,
        });
    }
}

fn logs_action_buttons(app: &App, inner: Rect) -> Vec<DetailActionButton> {
    action_bar_buttons(app, logs_action_ids(), inner)
}

fn pane_scroll_content_inner(app: &App, layout: &LayoutAreas, pane: PaneId) -> Rect {
    let inner = layout.inner_pane(pane);
    match pane {
        PaneId::Main if app.edit.is_none() && matches!(app.main_view, MainView::Details) => {
            details_content_inner(app, inner)
        }
        PaneId::Logs => logs_content_inner(inner),
        _ => inner,
    }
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

fn pane_title(app: &App, layout: &LayoutAreas, pane: PaneId) -> (String, Style) {
    let focus = pane == app.focus;
    let prefix = if focus { "▸ " } else { "" };
    let single = if layout.mode == LayoutMode::Single {
        let index = match pane {
            PaneId::Workspace => 1,
            PaneId::Files => 2,
            PaneId::Main => 3,
            PaneId::Logs => 4,
        };
        format!(" [{index}/4]")
    } else {
        String::new()
    };
    let sep = host_link_separator(app.orca_file_link_guard);
    let title = match pane {
        PaneId::Workspace => format!("{prefix}Workspace{single}"),
        PaneId::Files => format!("{prefix}Files{single}"),
        PaneId::Main => {
            if let Some(edit) = &app.edit {
                let rel = edit.current_rel().unwrap_or_default();
                let dirty = if edit.is_dirty() { " *" } else { "" };
                format!(
                    "{prefix}Edit:{sep}{}{dirty}{single}",
                    sanitize_terminal_text(&rel)
                )
            } else {
                match &app.main_view {
                    MainView::Details => format!("{prefix}Details{single}"),
                    MainView::File(rel) => format!(
                        "{prefix}Preview:{sep}{}{single}",
                        sanitize_terminal_text(rel)
                    ),
                }
            }
        }
        PaneId::Logs => format!(
            "{prefix}Logs{single} ({} lines) [{}] [{}]",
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
    app: &mut App,
    layout: &LayoutAreas,
    pane: PaneId,
    lines: Vec<Line<'static>>,
) {
    let rect = layout.pane(pane);
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    let (title, border_style) = pane_title(app, layout, pane);
    let mut buttons: Vec<(String, PaneControl)> = Vec::new();
    if layout.mode == LayoutMode::Ide {
        if pane != PaneId::Main {
            let glyph = if app.panel.is_collapsed(pane) {
                "▸"
            } else {
                "▾"
            };
            buttons.push((format!("[{glyph}]"), PaneControl::Collapse));
        }
        let zoom_glyph = if app.panel.zoomed == Some(pane) {
            "▣"
        } else {
            "□"
        };
        buttons.push((format!("[{zoom_glyph}]"), PaneControl::Zoom));
    }
    let total_width: u16 = buttons
        .iter()
        .map(|(label, _)| display_width(label) as u16)
        .sum();
    let inner_w = rect.width.saturating_sub(2);
    let show_buttons = inner_w >= total_width;
    let title_max = if show_buttons {
        inner_w.saturating_sub(total_width + 1) as usize
    } else {
        inner_w as usize
    };
    let title = truncate_display_width(&title, title_max);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(border_style)
        .title(Line::styled(title, border_style));
    let paragraph = Paragraph::new(lines).block(block);
    frame.render_widget(paragraph, rect);
    if show_buttons {
        let mut x = rect.x + rect.width - 1 - total_width;
        for (label, control) in buttons {
            let width = display_width(&label) as u16;
            let hit_rect = Rect::new(x, rect.y, width, 1);
            app.pane_hits.push(PaneHit {
                rect: hit_rect,
                pane,
                control,
            });
            frame.render_widget(
                Paragraph::new(Line::styled(label, border_style)),
                Rect::new(x, rect.y, width, 1),
            );
            x += width;
        }
    }
}

fn draw_pane_stub(frame: &mut Frame, app: &mut App, pane: PaneId, rect: Rect) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    let focus = app.focus == pane;
    let label = match pane {
        PaneId::Workspace => "Workspace".to_string(),
        PaneId::Files => "Files".to_string(),
        PaneId::Logs => format!("Logs ({} lines)", app.logs.len()),
        PaneId::Main => "Main".to_string(),
    };
    let text = format!("▸ {label} [collapsed]");
    let style = if focus {
        if app.color {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().add_modifier(Modifier::BOLD | Modifier::REVERSED)
        }
    } else {
        Style::default()
    };
    frame.render_widget(ratatui::widgets::Clear, rect);
    frame.render_widget(
        Paragraph::new(Line::styled(sanitize_terminal_text(&text), style)),
        rect,
    );
    app.pane_hits.push(PaneHit {
        rect,
        pane,
        control: PaneControl::ExpandStub,
    });
}

fn draw_sidebar_rail(frame: &mut Frame, app: &mut App, rect: Rect) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    frame.render_widget(ratatui::widgets::Clear, rect);
    for (pane, label) in [(PaneId::Workspace, "W"), (PaneId::Files, "F")] {
        let Some(y) = rect.y.checked_add(match pane {
            PaneId::Workspace => 0,
            PaneId::Files => 2,
            _ => 0,
        }) else {
            continue;
        };
        if y >= rect.y + rect.height {
            continue;
        }
        let focus = app.focus == pane;
        let style = if focus {
            Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD)
        } else {
            Style::default()
        };
        frame.render_widget(
            Paragraph::new(Line::styled(label.to_string(), style)),
            Rect::new(rect.x, y, 1, 1),
        );
        let hit_h = if rect.height >= 4 && y + 2 <= rect.y + rect.height {
            2
        } else {
            1
        };
        app.pane_hits.push(PaneHit {
            rect: Rect::new(rect.x, y, 1, hit_h),
            pane,
            control: PaneControl::Rail,
        });
    }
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

fn main_geometry(app: &mut App, inner: Rect) -> (usize, usize, usize) {
    let viewport = inner.height as usize;
    if inner.width == 0 || viewport == 0 {
        return (0, viewport, 0);
    }
    if app.edit.is_some() {
        let width = main_content_width(app, inner)
            .map(|(width, _)| width)
            .unwrap_or(inner.width as usize);
        let total = app
            .edit
            .as_ref()
            .map(|edit| edit_cursor_visual_for(edit, width).2)
            .unwrap_or(0);
        let offset = app.main_scroll.min(total.saturating_sub(viewport));
        return (total, viewport, offset);
    }
    if matches!(app.main_view, MainView::File(_)) {
        let rows = main_preview_rows(app, inner.width as usize);
        let total = rows.len();
        let offset = app.main_scroll.min(total.saturating_sub(viewport));
        return (total, viewport, offset);
    }
    let content = details_content_inner(app, inner);
    let viewport = content.height as usize;
    let (rows, _) = details_rows_for_inner(app, content);
    let total = rows.len();
    let offset = app.detail_scroll.min(total.saturating_sub(viewport));
    (total, viewport, offset)
}

fn pane_scrollbar_geom(app: &mut App, layout: &LayoutAreas, pane: PaneId) -> Option<ScrollbarGeom> {
    let inner = layout.inner_pane(pane);
    if inner.width == 0 || inner.height == 0 {
        return None;
    }
    match pane {
        PaneId::Workspace => {
            let total = app.flatten_rows().len();
            let viewport = inner.height as usize;
            scrollbar_geom(inner, total, viewport, app.outline_scroll)
        }
        PaneId::Files => {
            let total = app.filtered_file_indices().len();
            let viewport = inner.height as usize;
            scrollbar_geom(inner, total, viewport, app.files_scroll)
        }
        PaneId::Main => {
            let (total, viewport, offset) = main_geometry(app, inner);
            let scroll_inner = if app.edit.is_none() && matches!(app.main_view, MainView::Details) {
                details_content_inner(app, inner)
            } else {
                inner
            };
            scrollbar_geom(scroll_inner, total, viewport, offset)
        }
        PaneId::Logs => {
            let content = logs_content_inner(inner);
            let (_width, viewport, top, _) = prepare_log_view(app, content);
            scrollbar_geom(content, app.logs.total_rows(), viewport, top)
        }
    }
}

fn apply_scrollbar_top(app: &mut App, layout: &LayoutAreas, pane: PaneId, desired_top: usize) {
    let inner = layout.inner_pane(pane);
    let viewport = inner.height as usize;
    if viewport == 0 || inner.width < 2 {
        return;
    }
    match pane {
        PaneId::Workspace => {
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
        PaneId::Files => {
            let total = app.filtered_file_indices().len();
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
            app.files_scroll = offset.min(max_offset);
        }
        PaneId::Main => {
            let (total, _viewport, _offset) = main_geometry(app, inner);
            let (scroll_inner, scroll_viewport) =
                if app.edit.is_none() && matches!(app.main_view, MainView::Details) {
                    let content = details_content_inner(app, inner);
                    (content, content.height as usize)
                } else {
                    (inner, viewport)
                };
            let Some(base) = scrollbar_geom(scroll_inner, total, scroll_viewport, 0) else {
                return;
            };
            let max_offset = total.saturating_sub(scroll_viewport);
            let offset = scrollbar_offset_from_top(
                desired_top,
                scroll_viewport,
                base.thumb.height as usize,
                max_offset,
            );
            if app.edit.is_some() || matches!(app.main_view, MainView::File(_)) {
                app.main_scroll = offset.min(max_offset);
            } else {
                app.detail_scroll = offset.min(max_offset);
            }
        }
        PaneId::Logs => {
            let content = logs_content_inner(inner);
            let (_width, log_viewport, _top, _) = prepare_log_view(app, content);
            let total = app.logs.total_rows();
            let Some(base) = scrollbar_geom(content, total, log_viewport, 0) else {
                return;
            };
            let max_offset = total.saturating_sub(log_viewport);
            let offset = scrollbar_offset_from_top(
                desired_top,
                log_viewport,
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
    now_ms: u64,
) {
    app.focus_pane(PaneId::Workspace);
    let inner = layout.inner_pane(PaneId::Workspace);
    if !point_in(inner, column, row) {
        return;
    }
    let rows = app.flatten_rows();
    let row_index = app.outline_scroll + (row - inner.y) as usize;
    let Some(row_data) = rows.get(row_index).cloned() else {
        return;
    };
    if let Row::ActionGroup { target } = &row_data {
        app.set_selection(
            Selection::ActionGroup {
                target: target.clone(),
            },
            flags,
        );
        let expanded = app.actions_group_expanded(target);
        app.actions_expanded.insert(target.clone(), !expanded);
        app.cancel_drag();
        app.ensure_selection_visible_layout();
        return;
    }
    if let Row::Action { target, action_id } = &row_data {
        let selection = Selection::TargetAction {
            target: target.clone(),
            action_id,
        };
        app.activate_target_action(selection, action_id, flags, now_ms);
        app.ensure_selection_visible_layout();
        return;
    }
    let col_in = column - inner.x;
    let expander_hit = col_in < 2;
    let expandable = match &row_data {
        Row::Section { .. } => true,
        Row::Node(key) => app.has_children(key),
        _ => false,
    };
    if expander_hit && expandable {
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
            let selection = Selection::Section(kind);
            if app.guard_edit(PendingAction::SelectWorkspaceNode(selection.clone())) {
                let _ =
                    app.execute_pending(PendingAction::SelectWorkspaceNode(selection), flags, 0);
                app.ensure_selection_visible_layout();
            }
        }
        Row::Node(key) => {
            let selection = Selection::Node(key);
            if app.guard_edit(PendingAction::SelectWorkspaceNode(selection.clone())) {
                let _ =
                    app.execute_pending(PendingAction::SelectWorkspaceNode(selection), flags, 0);
                app.ensure_selection_visible_layout();
            }
        }
        Row::ActionGroup { target } => {
            app.set_selection(Selection::ActionGroup { target }, flags);
        }
        Row::Action { target, action_id } => {
            let selection = Selection::TargetAction { target, action_id };
            app.activate_target_action(selection, action_id, flags, now_ms);
        }
        Row::Reference { raw, .. } => {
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
            let actions = all_actions();
            let action = actions[registry_index];
            app.palette_selected = action_index.min(filtered.len() - 1);
            app.ensure_palette_selected_visible();
            let _ = app.dispatch_action(action.id, flags, now_ms);
        }
        _ => {}
    }
}

fn handle_confirm_mouse(app: &mut App, mouse: &MouseEvent, flags: &Flags, now_ms: u64) {
    if !matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
        return;
    }
    let unsaved = matches!(app.confirm, Some(ConfirmKind::Unsaved { .. }));
    if unsaved {
        if let Some(rect) = app.confirm_save_hit {
            if point_in(rect, mouse.column, mouse.row) {
                let _ = app.confirm_unsaved_save(flags, now_ms);
                return;
            }
        }
        if let Some(rect) = app.confirm_discard_hit {
            if point_in(rect, mouse.column, mouse.row) {
                let _ = app.confirm_unsaved_discard(flags, now_ms);
                return;
            }
        }
    }
    if let Some(rect) = app.confirm_cancel_hit {
        if point_in(rect, mouse.column, mouse.row) {
            app.confirm_cancel();
            return;
        }
    }
    if !unsaved {
        if let Some(rect) = app.confirm_ok_hit {
            if point_in(rect, mouse.column, mouse.row) {
                let _ = app.confirm_accept(flags, now_ms);
            }
        }
    }
}

fn handle_filter_mouse(
    app: &mut App,
    mouse: &MouseEvent,
    flags: &Flags,
    column: u16,
    row: u16,
    now_ms: u64,
) {
    let Some(layout) = app.last_layout.clone() else {
        return;
    };
    if app.files_filter_active {
        let inner = layout.inner_pane(PaneId::Files);
        match mouse.kind {
            MouseEventKind::ScrollUp if point_in(layout.pane(PaneId::Files), column, row) => {
                app.move_files_selection(-1);
            }
            MouseEventKind::ScrollDown if point_in(layout.pane(PaneId::Files), column, row) => {
                app.move_files_selection(1);
            }
            MouseEventKind::Down(MouseButton::Left)
                if point_in(layout.pane(PaneId::Files), column, row) =>
            {
                if point_in(inner, column, row) {
                    let index = app.files_scroll + (row - inner.y) as usize;
                    if index < app.filtered_file_indices().len() {
                        app.files_selection = index;
                    }
                }
                app.focus_pane(PaneId::Files);
                app.files_filter_active = false;
                app.cancel_drag();
            }
            _ => {}
        }
        return;
    }
    if app.filter_active {
        let inner = layout.inner_pane(PaneId::Workspace);
        match mouse.kind {
            MouseEventKind::ScrollUp if point_in(layout.pane(PaneId::Workspace), column, row) => {
                app.move_selection(-1, flags);
            }
            MouseEventKind::ScrollDown if point_in(layout.pane(PaneId::Workspace), column, row) => {
                app.move_selection(1, flags);
            }
            MouseEventKind::Down(MouseButton::Left)
                if point_in(layout.pane(PaneId::Workspace), column, row) =>
            {
                let _ = inner;
                outline_click(app, &layout, column, row, flags, true, now_ms);
                app.focus_pane(PaneId::Workspace);
                app.filter_active = false;
                app.cancel_drag();
            }
            _ => {}
        }
    }
}

fn handle_mouse_at(app: &mut App, mouse: MouseEvent, flags: &Flags, now_ms: u64) {
    let column = mouse.column;
    let row = mouse.row;
    if !app.mouse_requested || app.mouse_failed {
        return;
    }
    if app.confirm.is_some() {
        handle_confirm_mouse(app, &mouse, flags, now_ms);
        return;
    }
    if app.file_prompt.is_some() {
        return;
    }
    if app.edit.is_some() {
        if matches!(
            mouse.kind,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
        ) {
            if let Some(layout) = app.last_layout.clone() {
                if point_in(layout.pane(PaneId::Main), column, row) {
                    let delta = if mouse.kind == MouseEventKind::ScrollUp {
                        -3
                    } else {
                        3
                    };
                    app.scroll_main_by(delta);
                }
            }
        }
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
    if app.filter_active || app.files_filter_active {
        handle_filter_mouse(app, &mouse, flags, column, row, now_ms);
        return;
    }
    if let Some(drag) = app.scroll_drag {
        match mouse.kind {
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(layout) = app.last_layout.clone() {
                    if point_in(layout.body, column, row) {
                        let inner = pane_scroll_content_inner(app, &layout, drag.pane);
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
            let had_edit_dirty = app.edit_dirty();
            app.cancel_drag();
            if had_edit_dirty {
                if let FooterAction::Action(id) = hit.action {
                    if id == "view.toggle_edit" {
                        app.open_unsaved(PendingAction::CloseEditByToggleOff);
                        return;
                    }
                }
            }
            app.activate_footer_action(hit.action, flags, now_ms);
            return;
        }
    }
    if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
        if let Some(hit) = app
            .pane_hits
            .iter()
            .find(|hit| point_in(hit.rect, column, row))
            .copied()
        {
            app.activate_pane_hit(hit);
            return;
        }
    }
    if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
        if let Some(hit) = app
            .detail_action_hits
            .iter()
            .find(|hit| point_in(hit.rect, column, row))
            .copied()
        {
            app.cancel_drag();
            app.focus_pane(PaneId::Main);
            app.activate_details_action_at(hit.index, flags, now_ms);
            return;
        }
    }
    if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
        if let Some(hit) = app
            .log_action_hits
            .iter()
            .find(|hit| point_in(hit.rect, column, row))
            .copied()
        {
            app.cancel_drag();
            app.focus_pane(PaneId::Logs);
            app.activate_log_action_at(hit.index, flags, now_ms);
            return;
        }
    }
    let Some(layout) = app.last_layout.clone() else {
        return;
    };
    if !point_in(layout.body, column, row) {
        return;
    }
    let order = [PaneId::Workspace, PaneId::Files, PaneId::Main, PaneId::Logs];
    let Some(pane) = order
        .into_iter()
        .find(|pane| point_in(layout.pane(*pane), column, row))
    else {
        return;
    };
    match mouse.kind {
        MouseEventKind::ScrollUp => {
            match pane {
                PaneId::Workspace => app.move_selection(-1, flags),
                PaneId::Files => app.move_files_selection(-1),
                PaneId::Main => app.scroll_main_by(-3),
                PaneId::Logs => {
                    let viewport = logs_content_inner(layout.inner_pane(PaneId::Logs))
                        .height
                        .max(1) as usize;
                    app.scroll_logs_by(-3, viewport);
                }
            }
            return;
        }
        MouseEventKind::ScrollDown => {
            match pane {
                PaneId::Workspace => app.move_selection(1, flags),
                PaneId::Files => app.move_files_selection(1),
                PaneId::Main => app.scroll_main_by(3),
                PaneId::Logs => {
                    let viewport = logs_content_inner(layout.inner_pane(PaneId::Logs))
                        .height
                        .max(1) as usize;
                    app.scroll_logs_by(3, viewport);
                }
            }
            return;
        }
        MouseEventKind::Down(MouseButton::Left) => {}
        _ => return,
    }
    let inner = layout.inner_pane(pane);
    if inner.width > 0 && inner.height > 0 && column == inner.x + inner.width - 1 {
        if let Some(geom) = pane_scrollbar_geom(app, &layout, pane) {
            if point_in(geom.track, column, row) {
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
    }
    match pane {
        PaneId::Workspace => outline_click(app, &layout, column, row, flags, false, now_ms),
        PaneId::Files => {
            if point_in(inner, column, row) {
                let index = app.files_scroll + (row - inner.y) as usize;
                let row_data =
                    app.filtered_file_indices()
                        .get(index)
                        .copied()
                        .and_then(|row_index| {
                            app.files
                                .as_ref()
                                .and_then(|tree| tree.rows().get(row_index))
                                .cloned()
                        });
                if let Some(row_data) = row_data {
                    app.files_selection = index;
                    app.focus_pane(PaneId::Files);
                    if row_data.kind == FileRowKind::Dir {
                        app.files_last_click = None;
                        let result = app.files.as_mut().map(|tree| tree.toggle(&row_data.rel));
                        app.invalidate_preview();
                        if let Some(Err(err)) = result {
                            app.set_status_error(sanitize_terminal_text(&err));
                        }
                        app.select_file_rel(&row_data.rel);
                        app.ensure_files_selection_visible();
                    } else {
                        let double_click = app
                            .files_last_click
                            .as_ref()
                            .map(|(rel, time)| {
                                rel == &row_data.rel
                                    && now_ms.saturating_sub(*time) <= FILE_DOUBLE_CLICK_MS
                            })
                            .unwrap_or(false);
                        if double_click {
                            app.files_last_click = None;
                            if row_data.kind == FileRowKind::File {
                                app.open_file_preview(&row_data.rel, flags, now_ms);
                            } else {
                                app.set_status_error("file is not a regular file");
                            }
                        } else {
                            app.files_last_click = Some((row_data.rel.clone(), now_ms));
                            app.cancel_drag();
                        }
                    }
                } else {
                    app.files_last_click = None;
                    app.focus_pane(PaneId::Files);
                }
            } else {
                app.focus_pane(PaneId::Files);
            }
        }
        PaneId::Main => {
            app.details_action_focus = None;
            app.focus_pane(PaneId::Main);
        }
        PaneId::Logs => {
            app.log_action_focus = None;
            app.focus_pane(PaneId::Logs);
        }
    }
}

fn files_lines(app: &App) -> Vec<Line<'static>> {
    let Some(tree) = &app.files else {
        let message = app
            .files_error
            .clone()
            .unwrap_or_else(|| "workspace files unavailable".to_string());
        return vec![Line::from(sanitize_terminal_text(&message))];
    };
    if tree.rows().is_empty() {
        if let Some(err) = tree.error() {
            return vec![Line::from(sanitize_terminal_text(err))];
        }
    }
    let indices = app.filtered_file_indices();
    let rows = tree.rows();
    let selected_style = Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD);
    let mut lines = Vec::new();
    for (position, row_index) in indices.into_iter().enumerate().skip(app.files_scroll) {
        let Some(row) = rows.get(row_index) else {
            continue;
        };
        let base = if position == app.files_selection {
            selected_style
        } else {
            Style::default()
        };
        let indent = "  ".repeat(row.depth);
        let guard = app.orca_file_link_guard;
        let glyph = match row.kind {
            FileRowKind::Dir => {
                if row.expanded {
                    if guard {
                        "▾"
                    } else {
                        "▾ "
                    }
                } else if guard {
                    "▸"
                } else {
                    "▸ "
                }
            }
            FileRowKind::File => {
                if guard {
                    " "
                } else {
                    "  "
                }
            }
            FileRowKind::Symlink => {
                if guard {
                    "↪"
                } else {
                    "↪ "
                }
            }
            FileRowKind::Other => {
                if guard {
                    "?"
                } else {
                    "? "
                }
            }
            FileRowKind::Truncated => "",
            FileRowKind::Error => {
                if guard {
                    "!"
                } else {
                    "! "
                }
            }
        };
        let label = guarded_host_label(&sanitize_terminal_text(&row.label), guard);
        let ro = if is_protected_path(&row.rel) || row.read_only {
            " [ro]"
        } else {
            ""
        };
        lines.push(Line::styled(format!("{indent}{glyph}{label}{ro}"), base));
    }
    if lines.is_empty() && !app.files_filter_query.is_empty() {
        lines.push(Line::from("no matching files"));
    }
    lines
}

fn tiny_overlay_line(app: &App, area: Rect) -> Option<String> {
    if popup_geometry(area).is_some() {
        return None;
    }
    let width = area.width as usize;
    if width == 0 {
        return None;
    }
    if app.help_open && !app.palette_open && app.confirm.is_none() && app.file_prompt.is_none() {
        let rows = help_wrapped_rows(area.width);
        if rows.is_empty() {
            return Some(String::new());
        }
        let index = app.help_scroll.min(rows.len() - 1);
        return Some(truncate_display_width(
            &sanitize_terminal_text(&rows[index]),
            width,
        ));
    }
    if app.palette_open && app.confirm.is_none() && app.file_prompt.is_none() {
        let filtered = palette_visible_indices(app, &app.palette_query);
        let actions = all_actions();
        let title = if filtered.is_empty() {
            String::new()
        } else {
            let selected = app.palette_selected.min(filtered.len() - 1);
            actions[filtered[selected]].title.to_string()
        };
        let query = sanitize_terminal_text(&app.palette_query);
        let line = if query.is_empty() {
            format!("Actions: > {title}")
        } else {
            format!("Actions: {query} > {title}")
        };
        return Some(truncate_display_width(&line, width));
    }
    None
}

fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    app.last_area = area;
    app.confirm_cancel_hit = None;
    app.confirm_ok_hit = None;
    app.confirm_save_hit = None;
    app.confirm_discard_hit = None;
    app.modal_popup = None;
    app.pane_hits.clear();
    app.detail_action_hits.clear();
    app.log_action_hits.clear();
    let Some(mut layout) = layout_areas(area, app.focus, app.panel) else {
        return;
    };
    let normalized = normalize_focus(app.focus, layout.mode, app.panel);
    if normalized != app.focus {
        app.focus = normalized;
        if matches!(app.focus, PaneId::Workspace | PaneId::Files) {
            app.panel.last_sidebar_focus = app.focus;
            app.last_navigator = app.focus;
        }
        if let Some(recomputed) = layout_areas(area, app.focus, app.panel) {
            layout = recomputed;
        }
    }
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

    if layout.pane(PaneId::Workspace).width > 0 && layout.pane(PaneId::Workspace).height > 0 {
        if layout.mode == LayoutMode::Ide
            && app.panel.is_collapsed(PaneId::Workspace)
            && layout.pane(PaneId::Workspace).height == 1
        {
            draw_pane_stub(
                frame,
                app,
                PaneId::Workspace,
                layout.pane(PaneId::Workspace),
            );
        } else {
            let rows = app.flatten_rows();
            let inner = layout.inner_pane(PaneId::Workspace);
            let inner_h = inner.height as usize;
            clamp_outline_scroll(app, &rows, inner_h);
            let geom = scrollbar_geom(inner, rows.len(), inner_h, app.outline_scroll);
            let lines = outline_lines(app);
            frame_pane(frame, app, &layout, PaneId::Workspace, lines);
            if let Some(geom) = geom {
                render_scrollbar(frame, &geom, app.color);
            }
        }
    }
    if layout.pane(PaneId::Files).width > 0 && layout.pane(PaneId::Files).height > 0 {
        if layout.mode == LayoutMode::Ide
            && app.panel.is_collapsed(PaneId::Files)
            && layout.pane(PaneId::Files).height == 1
        {
            draw_pane_stub(frame, app, PaneId::Files, layout.pane(PaneId::Files));
        } else {
            app.ensure_files_selection_visible();
            let inner = layout.inner_pane(PaneId::Files);
            let viewport = inner.height as usize;
            let total = app.filtered_file_indices().len();
            let geom = scrollbar_geom(inner, total, viewport, app.files_scroll);
            let lines = files_lines(app);
            frame_pane(frame, app, &layout, PaneId::Files, lines);
            if let Some(geom) = geom {
                render_scrollbar(frame, &geom, app.color);
            }
        }
    }
    if layout.pane(PaneId::Main).width > 0 && layout.pane(PaneId::Main).height > 0 {
        let inner = layout.inner_pane(PaneId::Main);
        let viewport = inner.height as usize;
        if app.edit.is_some() {
            app.ensure_edit_cursor_visible();
            let lines = {
                let edit = app.edit.as_ref().expect("edit session");
                edit_render_lines(edit, inner, app.main_scroll, app.color)
            };
            let geom = pane_scrollbar_geom(app, &layout, PaneId::Main);
            frame_pane(frame, app, &layout, PaneId::Main, lines);
            if let Some(geom) = geom {
                render_scrollbar(frame, &geom, app.color);
            }
        } else if matches!(app.main_view, MainView::File(_)) {
            let mut rows = main_preview_rows(app, inner.width as usize);
            if inner.width >= 2 && rows.len() > viewport {
                rows = main_preview_rows(app, (inner.width - 1) as usize);
            }
            let max_top = rows.len().saturating_sub(viewport);
            app.main_scroll = app.main_scroll.min(max_top);
            let geom = scrollbar_geom(inner, rows.len(), viewport, app.main_scroll);
            let lines: Vec<Line> = rows
                .into_iter()
                .skip(app.main_scroll)
                .take(viewport)
                .map(Line::from)
                .collect();
            frame_pane(frame, app, &layout, PaneId::Main, lines);
            if let Some(geom) = geom {
                render_scrollbar(frame, &geom, app.color);
            }
        } else {
            let action_count = details_action_ids(app).len();
            if app
                .details_action_focus
                .is_some_and(|index| index >= action_count)
            {
                app.details_action_focus = None;
            }
            let content_inner = details_content_inner(app, inner);
            let viewport = content_inner.height as usize;
            frame_pane(frame, app, &layout, PaneId::Main, Vec::new());
            let buttons = details_action_buttons(app, inner);
            let action_focus = app.details_action_focus.or_else(|| match &app.selection {
                Selection::TargetAction { action_id, .. } => buttons
                    .iter()
                    .find(|button| button.action.id == *action_id)
                    .map(|button| button.index),
                _ => None,
            });
            render_action_bar_buttons(frame, &buttons, action_focus, &mut app.detail_action_hits);
            if content_inner.width > 0 && content_inner.height > 0 {
                let mut rows;
                if content_inner.width >= 2
                    && details_rows_for_inner(app, content_inner).0.len() > viewport
                {
                    rows = details_wrapped_lines(app, content_inner.width - 1);
                } else {
                    rows = details_wrapped_lines(app, content_inner.width);
                }
                let max_top = rows.len().saturating_sub(viewport);
                app.detail_scroll = app.detail_scroll.min(max_top);
                let geom = scrollbar_geom(content_inner, rows.len(), viewport, app.detail_scroll);
                let lines: Vec<Line> = rows
                    .drain(..)
                    .skip(app.detail_scroll)
                    .take(viewport)
                    .map(Line::from)
                    .collect();
                frame.render_widget(Paragraph::new(lines), content_inner);
                if let Some(geom) = geom {
                    render_scrollbar(frame, &geom, app.color);
                }
            }
        }
    }
    if layout.pane(PaneId::Logs).width > 0 && layout.pane(PaneId::Logs).height > 0 {
        if layout.mode == LayoutMode::Ide
            && app.panel.is_collapsed(PaneId::Logs)
            && layout.pane(PaneId::Logs).height == 1
        {
            draw_pane_stub(frame, app, PaneId::Logs, layout.pane(PaneId::Logs));
        } else {
            if app
                .log_action_focus
                .is_some_and(|index| index >= logs_action_ids().len())
            {
                app.log_action_focus = None;
            }
            let inner = layout.inner_pane(PaneId::Logs);
            let content_inner = logs_content_inner(inner);
            frame_pane(frame, app, &layout, PaneId::Logs, Vec::new());
            let buttons = logs_action_buttons(app, inner);
            render_action_bar_buttons(
                frame,
                &buttons,
                app.log_action_focus,
                &mut app.log_action_hits,
            );
            if content_inner.width > 0 && content_inner.height > 0 {
                let (_width, viewport, top, geom) = prepare_log_view(app, content_inner);
                let rows = app.logs.visible_rows(top, viewport);
                let lines = event_lines(app, rows, viewport);
                frame.render_widget(Paragraph::new(lines), content_inner);
                if let Some(geom) = geom {
                    render_scrollbar(frame, &geom, app.color);
                }
            }
        }
    }
    if let Some(rail) = layout.rail {
        draw_sidebar_rail(frame, app, rail);
    }

    if let Some(status_area) = layout.footer_status {
        let width = status_area.width as usize;
        let modal = modal_prompt(app);
        let modal_error = app
            .modal_error
            .as_ref()
            .map(|error| format!("error: {}", sanitize_terminal_text(error)));
        let base = if let Some(error) = &modal_error {
            error.clone()
        } else if let Some(prompt) = &modal {
            prompt.clone()
        } else if !app.status.is_empty() {
            sanitize_terminal_text(&app.status)
        } else {
            format!("ready focus:{}", app.focus.name())
        };
        let kind = if modal_error.is_some() {
            StatusKind::Error
        } else if modal.is_some() {
            StatusKind::Info
        } else {
            app.status_kind
        };
        let suffix = state_suffix(app, width < 60);
        let text = compose_status_line(&base, &suffix, width);
        let style = status_style(kind, app.color);
        let paragraph = Paragraph::new(Line::styled(text, style));
        frame.render_widget(paragraph, status_area);
    }
    app.footer_hits.clear();
    if let Some(line) = tiny_overlay_line(app, area) {
        let target = layout.footer_hints.or_else(|| {
            if layout.header.height > 0 {
                Some(Rect::new(
                    area.x,
                    area.y + layout.header.height - 1,
                    area.width,
                    1,
                ))
            } else {
                None
            }
        });
        if let Some(rect) = target {
            if rect.width > 0 && rect.height > 0 {
                frame.render_widget(ratatui::widgets::Clear, rect);
                frame.render_widget(Paragraph::new(Line::from(line)), rect);
            }
        }
    } else if let Some(hints_area) = layout.footer_hints {
        let (required, optional, leading) = footer_token_plan(app, &layout);
        let label = if layout.mode != LayoutMode::Ide && hints_area.width < 24 {
            None
        } else {
            footer_mouse_label(hints_area.width, app.mouse_requested, app.mouse_failed)
        };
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
    if app.help_open && !app.palette_open && app.confirm.is_none() && app.file_prompt.is_none() {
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
    if app.palette_open && app.confirm.is_none() && app.file_prompt.is_none() {
        if let Some(geom) = popup_geometry(area) {
            app.palette_popup = Some(geom);
            let filtered = palette_visible_indices(app, &app.palette_query);
            if filtered.is_empty() {
                app.palette_selected = 0;
                app.palette_scroll = 0;
            }
            app.ensure_palette_selected_visible();
            let viewport = (geom.inner.height as usize).saturating_sub(1);
            let actions = all_actions();
            let title = if matches!(app.confirm, Some(ConfirmKind::Clean { .. })) {
                "Actions (confirm)".to_string()
            } else {
                format!("Actions ({}/{})", filtered.len(), actions.len())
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
                        let action = actions[registry_index];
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

    if app.confirm.is_some() || app.file_prompt.is_some() {
        let prompt = modal_prompt(app).unwrap_or_default();
        let error_line = app
            .modal_error
            .as_ref()
            .map(|error| format!("error: {}", sanitize_terminal_text(error)));
        if let Some(geom) = popup_geometry(area) {
            app.modal_popup = Some(geom);
            let inner_w = geom.inner.width as usize;
            let inner_h = geom.inner.height as usize;
            let unsaved = matches!(app.confirm, Some(ConfirmKind::Unsaved { .. }));
            let confirm_active = app.confirm.is_some();
            let title = if app.file_prompt.is_some() {
                "Input"
            } else {
                "Confirm"
            };
            let border_style = if app.color {
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().add_modifier(Modifier::BOLD)
            };
            frame.render_widget(ratatui::widgets::Clear, geom.outer);
            if inner_h == 1 {
                let line = error_line.clone().unwrap_or_else(|| {
                    truncate_display_width(&sanitize_terminal_text(&prompt), inner_w.max(1))
                });
                frame.render_widget(
                    Paragraph::new(Line::from(line)),
                    Rect::new(geom.inner.x, geom.inner.y, geom.inner.width, 1),
                );
            } else {
                let buttons = if confirm_active {
                    if unsaved {
                        if inner_w >= 33 {
                            Some("[ Save ]  [ Discard ]  [ Cancel ]")
                        } else if inner_w >= 25 {
                            Some("[Save] [Discard] [Cancel]")
                        } else {
                            None
                        }
                    } else if inner_w >= 23 {
                        Some("[ Cancel ]  [ Confirm ]")
                    } else {
                        None
                    }
                } else {
                    None
                };
                let button_rows = usize::from(buttons.is_some());
                let error_rows = usize::from(error_line.is_some());
                let prompt_rows = inner_h.saturating_sub(button_rows + error_rows);
                if prompt_rows > 0 {
                    let rows =
                        wrap_line_display(&sanitize_terminal_text(&prompt), inner_w.max(1), true);
                    let lines: Vec<Line> =
                        rows.into_iter().take(prompt_rows).map(Line::from).collect();
                    frame.render_widget(
                        Paragraph::new(lines),
                        Rect::new(
                            geom.inner.x,
                            geom.inner.y,
                            geom.inner.width,
                            prompt_rows as u16,
                        ),
                    );
                }
                let mut y = geom.inner.y + prompt_rows as u16;
                if let Some(error) = error_line {
                    let line = truncate_display_width(&error, inner_w.max(1));
                    frame.render_widget(
                        Paragraph::new(Line::from(line)),
                        Rect::new(geom.inner.x, y, geom.inner.width, 1),
                    );
                    y += 1;
                }
                if let Some(label) = buttons {
                    frame.render_widget(
                        Paragraph::new(Line::from(label)),
                        Rect::new(geom.inner.x, y, geom.inner.width, 1),
                    );
                    if unsaved {
                        if inner_w >= 33 {
                            app.confirm_save_hit = Some(Rect::new(geom.inner.x, y, 8, 1));
                            app.confirm_discard_hit = Some(Rect::new(geom.inner.x + 10, y, 11, 1));
                            app.confirm_cancel_hit = Some(Rect::new(geom.inner.x + 23, y, 10, 1));
                        } else {
                            app.confirm_save_hit = Some(Rect::new(geom.inner.x, y, 6, 1));
                            app.confirm_discard_hit = Some(Rect::new(geom.inner.x + 7, y, 9, 1));
                            app.confirm_cancel_hit = Some(Rect::new(geom.inner.x + 17, y, 8, 1));
                        }
                        app.confirm_ok_hit = None;
                    } else {
                        app.confirm_cancel_hit = Some(Rect::new(geom.inner.x, y, 10, 1));
                        app.confirm_ok_hit = Some(Rect::new(geom.inner.x + 12, y, 11, 1));
                        app.confirm_save_hit = None;
                        app.confirm_discard_hit = None;
                    }
                }
            }
            let block = Block::default()
                .borders(Borders::ALL)
                .border_style(border_style)
                .title(Line::styled(title, border_style));
            frame.render_widget(block, geom.outer);
        } else {
            let target_rect = layout.footer_hints.or_else(|| {
                if layout.header.height > 0 {
                    Some(Rect::new(
                        area.x,
                        area.y + layout.header.height - 1,
                        area.width,
                        1,
                    ))
                } else {
                    None
                }
            });
            if let Some(rect) = target_rect {
                if rect.width > 0 && rect.height > 0 {
                    let raw = error_line.unwrap_or_else(|| sanitize_terminal_text(&prompt));
                    let line = truncate_display_width(&raw, rect.width as usize);
                    frame.render_widget(ratatui::widgets::Clear, rect);
                    frame.render_widget(Paragraph::new(Line::from(line)), rect);
                }
            }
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
    if app.files_filter_active {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && matches!(key.code, KeyCode::Char('u') | KeyCode::Char('U')) {
            app.files_filter_query.clear();
            app.files_selection = 0;
            app.files_scroll = 0;
            app.clamp_files_selection();
            return;
        }
        match key.code {
            KeyCode::Char(ch) if !ctrl && !ch.is_control() => {
                app.files_filter_query.push(ch);
                app.files_selection = 0;
                app.files_scroll = 0;
                app.clamp_files_selection();
            }
            KeyCode::Backspace => {
                app.files_filter_query.pop();
                app.files_selection = 0;
                app.files_scroll = 0;
                app.clamp_files_selection();
            }
            KeyCode::Up => app.move_files_selection(-1),
            KeyCode::Down => app.move_files_selection(1),
            KeyCode::Enter => {
                app.files_filter_active = false;
            }
            KeyCode::Esc => {
                app.files_filter_query.clear();
                app.files_filter_active = false;
                app.files_selection = 0;
                app.files_scroll = 0;
                app.clamp_files_selection();
            }
            _ => {}
        }
        return;
    }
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

fn repeat_allowed(app: &App, key: &KeyEvent) -> bool {
    if key.kind != KeyEventKind::Repeat {
        return true;
    }
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match app.input_mode() {
        InputMode::Confirm | InputMode::Prompt => false,
        InputMode::Edit => match key.code {
            KeyCode::Backspace
            | KeyCode::Delete
            | KeyCode::Left
            | KeyCode::Right
            | KeyCode::Up
            | KeyCode::Down
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::PageUp
            | KeyCode::PageDown
            | KeyCode::Tab => true,
            KeyCode::Char(ch) if !ctrl && !ch.is_control() => true,
            _ => false,
        },
        InputMode::Normal => match key.code {
            KeyCode::Up
            | KeyCode::Down
            | KeyCode::PageUp
            | KeyCode::PageDown
            | KeyCode::Home
            | KeyCode::End => true,
            KeyCode::Char('j') | KeyCode::Char('k') if !ctrl => true,
            _ => false,
        },
        InputMode::Filter | InputMode::Help | InputMode::Palette => true,
    }
}

fn handle_confirm_key(app: &mut App, key: KeyEvent, flags: &Flags, now_ms: u64) -> KeyOutcome {
    if key.modifiers.contains(KeyModifiers::CONTROL) || key.modifiers.contains(KeyModifiers::ALT) {
        return KeyOutcome::Continue;
    }
    let unsaved = matches!(app.confirm, Some(ConfirmKind::Unsaved { .. }));
    match key.code {
        KeyCode::Char('y') | KeyCode::Char('Y') if !unsaved => app.confirm_accept(flags, now_ms),
        KeyCode::Enter if !unsaved => app.confirm_accept(flags, now_ms),
        KeyCode::Char('y') | KeyCode::Char('Y') if unsaved => KeyOutcome::Continue,
        KeyCode::Enter if unsaved => app.confirm_unsaved_save(flags, now_ms),
        KeyCode::Char('s') | KeyCode::Char('S') if unsaved => {
            app.confirm_unsaved_save(flags, now_ms)
        }
        KeyCode::Char('d') | KeyCode::Char('D') if unsaved => {
            app.confirm_unsaved_discard(flags, now_ms)
        }
        KeyCode::Char('n') | KeyCode::Char('N') if !unsaved => {
            app.confirm_cancel();
            KeyOutcome::Continue
        }
        KeyCode::Esc => {
            app.confirm_cancel();
            KeyOutcome::Continue
        }
        _ => KeyOutcome::Continue,
    }
}

fn handle_prompt_key(app: &mut App, key: KeyEvent) {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    if ctrl || alt {
        if ctrl && !alt && matches!(key.code, KeyCode::Char('u') | KeyCode::Char('U')) {
            app.prompt_input.clear();
            app.modal_error = None;
        }
        return;
    }
    match key.code {
        KeyCode::Char(ch) if !ch.is_control() => {
            app.prompt_input.push(ch);
            app.modal_error = None;
        }
        KeyCode::Backspace => {
            app.prompt_input.pop();
            app.modal_error = None;
        }
        KeyCode::Enter => app.submit_file_prompt(),
        KeyCode::Esc => {
            app.file_prompt = None;
            app.prompt_input.clear();
            app.modal_error = None;
            app.cancel_drag();
        }
        _ => {}
    }
}

fn handle_edit_key(app: &mut App, key: KeyEvent, flags: &Flags, now_ms: u64) -> KeyOutcome {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    if ctrl && matches!(key.code, KeyCode::Char('s') | KeyCode::Char('S')) {
        if let Err(error) = app.save_current_edit() {
            app.set_status_error(sanitize_terminal_text(&error));
        } else {
            app.ensure_files_selection_visible();
        }
        return KeyOutcome::Continue;
    }
    if ctrl && matches!(key.code, KeyCode::Char('z') | KeyCode::Char('Z')) {
        if let Some(edit) = app.edit.as_mut() {
            edit.undo();
        }
        return KeyOutcome::Continue;
    }
    if ctrl && matches!(key.code, KeyCode::Char('y') | KeyCode::Char('Y')) {
        if let Some(edit) = app.edit.as_mut() {
            edit.redo();
        }
        return KeyOutcome::Continue;
    }
    if ctrl {
        return KeyOutcome::Continue;
    }
    match key.code {
        KeyCode::Esc => {
            if app.edit_dirty() {
                app.open_unsaved(PendingAction::ExitEdit);
            } else {
                app.close_edit_session();
            }
        }
        KeyCode::Char(ch) if !alt && !ch.is_control() => {
            let result = app.edit.as_mut().map(|edit| edit.insert_char(ch));
            if let Some(Err(error)) = result {
                app.set_status_error(sanitize_terminal_text(error));
            }
            app.ensure_edit_cursor_visible();
        }
        KeyCode::Enter => {
            let result = app.edit.as_mut().map(|edit| edit.insert_newline());
            if let Some(Err(error)) = result {
                app.set_status_error(sanitize_terminal_text(error));
            }
            app.ensure_edit_cursor_visible();
        }
        KeyCode::Tab => {
            let result = app.edit.as_mut().map(|edit| edit.insert_tab());
            if let Some(Err(error)) = result {
                app.set_status_error(sanitize_terminal_text(error));
            }
            app.ensure_edit_cursor_visible();
        }
        KeyCode::Backspace => {
            if let Some(edit) = app.edit.as_mut() {
                edit.backspace();
            }
            app.ensure_edit_cursor_visible();
        }
        KeyCode::Delete => {
            if let Some(edit) = app.edit.as_mut() {
                edit.delete_forward();
            }
            app.ensure_edit_cursor_visible();
        }
        KeyCode::Left => {
            if let Some(edit) = app.edit.as_mut() {
                edit.move_left();
            }
            app.ensure_edit_cursor_visible();
        }
        KeyCode::Right => {
            if let Some(edit) = app.edit.as_mut() {
                edit.move_right();
            }
            app.ensure_edit_cursor_visible();
        }
        KeyCode::Up => {
            if let Some(edit) = app.edit.as_mut() {
                edit.move_up();
            }
            app.ensure_edit_cursor_visible();
        }
        KeyCode::Down => {
            if let Some(edit) = app.edit.as_mut() {
                edit.move_down();
            }
            app.ensure_edit_cursor_visible();
        }
        KeyCode::Home => {
            if let Some(edit) = app.edit.as_mut() {
                edit.home();
            }
            app.ensure_edit_cursor_visible();
        }
        KeyCode::End => {
            if let Some(edit) = app.edit.as_mut() {
                edit.end();
            }
            app.ensure_edit_cursor_visible();
        }
        KeyCode::PageUp => {
            let viewport = app.main_viewport().height as usize;
            if let Some(edit) = app.edit.as_mut() {
                edit.page_up(viewport);
            }
            app.ensure_edit_cursor_visible();
        }
        KeyCode::PageDown => {
            let viewport = app.main_viewport().height as usize;
            if let Some(edit) = app.edit.as_mut() {
                edit.page_down(viewport);
            }
            app.ensure_edit_cursor_visible();
        }
        _ => {
            let _ = (flags, now_ms);
        }
    }
    KeyOutcome::Continue
}

fn bare_key_allowed(key: &KeyEvent) -> bool {
    !key.modifiers.contains(KeyModifiers::CONTROL) && !key.modifiers.contains(KeyModifiers::ALT)
}

fn direct_action_id(app: &App, key: KeyEvent) -> Option<&'static str> {
    if !bare_key_allowed(&key) {
        return None;
    }
    match key.code {
        KeyCode::Char('b') => Some("target.build"),
        KeyCode::Char('t') => Some("target.test"),
        KeyCode::Char('p') => Some("target.pack"),
        KeyCode::Char('c') => Some("target.clean"),
        KeyCode::Char('r') => Some(match &app.selection {
            Selection::Node(key) if key.kind == NodeKind::Task => "task.run",
            _ => "target.run",
        }),
        KeyCode::Char('x') => Some("execution.cancel"),
        KeyCode::Char('?') => Some("help.show"),
        KeyCode::Char('z') => Some("view.toggle_zoom"),
        KeyCode::Char('h') => Some("view.toggle_pane_collapse"),
        KeyCode::F(5) => Some("view.refresh"),
        KeyCode::Char('/') => {
            if app.focus == PaneId::Files {
                Some("files.filter")
            } else {
                Some("view.filter")
            }
        }
        KeyCode::Char('e') => match app.focus {
            PaneId::Files => Some("files.edit"),
            PaneId::Main => Some("main.edit"),
            _ => None,
        },
        KeyCode::Char('n') if app.focus == PaneId::Files => Some("files.new"),
        KeyCode::Char('N') if app.focus == PaneId::Files => Some("files.new_folder"),
        KeyCode::F(2) if app.focus == PaneId::Files => Some("files.rename"),
        KeyCode::Delete if app.focus == PaneId::Files => Some("files.delete"),
        KeyCode::Char('a') if app.focus == PaneId::Files => Some("files.toggle_show_all"),
        KeyCode::Char('f') if app.focus == PaneId::Logs => Some("logs.toggle_follow"),
        KeyCode::Char('w') if app.focus == PaneId::Logs => Some("logs.toggle_wrap"),
        KeyCode::Char('w') if app.focus == PaneId::Main => Some("main.toggle_wrap"),
        KeyCode::Char('l') if app.focus == PaneId::Logs => Some("logs.clear"),
        KeyCode::Char('g') if app.focus == PaneId::Logs => Some("logs.top"),
        KeyCode::Char('G') if app.focus == PaneId::Logs => Some("logs.bottom"),
        _ => None,
    }
}

fn handle_key(app: &mut App, key: KeyEvent, flags: &Flags, now_ms: u64) -> KeyOutcome {
    if !repeat_allowed(app, &key) {
        return KeyOutcome::Continue;
    }
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let mode = app.input_mode();
    if ctrl && matches!(key.code, KeyCode::Char('z') | KeyCode::Char('Z')) {
        if mode == InputMode::Edit {
            return handle_edit_key(app, key, flags, now_ms);
        }
        if matches!(mode, InputMode::Confirm | InputMode::Prompt) {
            return KeyOutcome::Continue;
        }
        return KeyOutcome::Suspend;
    }
    if ctrl && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C')) {
        if app.running.is_some() {
            app.request_cancel(now_ms, false);
            return KeyOutcome::Continue;
        }
        match mode {
            InputMode::Normal => {
                if app.guard_edit(PendingAction::Quit) {
                    return KeyOutcome::Quit;
                }
                return KeyOutcome::Continue;
            }
            InputMode::Confirm => {
                app.confirm_cancel();
                return KeyOutcome::Continue;
            }
            InputMode::Prompt => {
                app.file_prompt = None;
                app.prompt_input.clear();
                app.modal_error = None;
                app.cancel_drag();
                return KeyOutcome::Continue;
            }
            InputMode::Edit => {
                if app.edit_dirty() {
                    app.open_unsaved(PendingAction::ExitEdit);
                } else {
                    app.close_edit_session();
                }
                return KeyOutcome::Continue;
            }
            InputMode::Filter => {
                if app.files_filter_active {
                    app.files_filter_query.clear();
                    app.files_filter_active = false;
                    app.files_selection = 0;
                    app.files_scroll = 0;
                    app.clamp_files_selection();
                } else {
                    app.filter_active = false;
                    app.apply_filter_query(String::new());
                    app.select_first_visible(flags);
                }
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
        InputMode::Confirm => return handle_confirm_key(app, key, flags, now_ms),
        InputMode::Prompt => {
            handle_prompt_key(app, key);
            return KeyOutcome::Continue;
        }
        InputMode::Edit => return handle_edit_key(app, key, flags, now_ms),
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
    if key.modifiers.contains(KeyModifiers::CONTROL) && !key.modifiers.contains(KeyModifiers::ALT) {
        match key.code {
            KeyCode::Char('p') | KeyCode::Char('P') => {
                app.open_palette();
                return KeyOutcome::Continue;
            }
            KeyCode::Char('e') | KeyCode::Char('E') => {
                let _ = app.dispatch_action("view.toggle_edit", flags, now_ms);
                return KeyOutcome::Continue;
            }
            KeyCode::Char('r') | KeyCode::Char('R') => {
                let _ = app.dispatch_action("view.refresh", flags, now_ms);
                return KeyOutcome::Continue;
            }
            _ => {}
        }
    }
    if !bare_key_allowed(&key) {
        return KeyOutcome::Continue;
    }
    if key.code == KeyCode::Char(':') {
        app.open_palette();
        return KeyOutcome::Continue;
    }
    if key.code == KeyCode::Char('q') {
        if app.running.is_some() {
            app.request_cancel(now_ms, true);
            return KeyOutcome::Continue;
        }
        if app.guard_edit(PendingAction::Quit) {
            return KeyOutcome::Quit;
        }
        return KeyOutcome::Continue;
    }
    if let Some(action_id) = direct_action_id(app, key) {
        return app.dispatch_action(action_id, flags, now_ms);
    }
    if key.code == KeyCode::Esc {
        if app.focus == PaneId::Logs && app.log_action_focus.is_some() {
            app.log_action_focus = None;
            return KeyOutcome::Continue;
        }
        if app.focus == PaneId::Main && app.details_action_focus.is_some() {
            app.details_action_focus = None;
            if matches!(app.main_view, MainView::Details) {
                return KeyOutcome::Continue;
            }
        }
        if app.focus == PaneId::Files {
            if !app.files_filter_query.is_empty() {
                app.files_filter_query.clear();
                app.files_selection = 0;
                app.files_scroll = 0;
                app.clamp_files_selection();
            } else {
                app.status.clear();
                app.status_kind = StatusKind::Info;
            }
        } else if !app.filter_query.is_empty() {
            app.apply_filter_query(String::new());
            app.select_first_visible(flags);
        } else if app.focus == PaneId::Main {
            let target = app.last_navigator;
            app.focus_pane(target);
        } else {
            app.status.clear();
            app.status_kind = StatusKind::Info;
        }
        return KeyOutcome::Continue;
    }
    if key.code == KeyCode::Tab {
        app.cycle_focus(true);
        return KeyOutcome::Continue;
    }
    if key.code == KeyCode::BackTab {
        app.cycle_focus(false);
        return KeyOutcome::Continue;
    }
    if matches!(key.code, KeyCode::Enter | KeyCode::Char(' '))
        && app.current_layout_mode() == LayoutMode::Ide
        && app.panel.is_collapsed(app.focus)
    {
        app.toggle_collapse_focused();
        return KeyOutcome::Continue;
    }
    match app.focus {
        PaneId::Workspace => match key.code {
            KeyCode::Up | KeyCode::Char('k') => app.move_selection(-1, flags),
            KeyCode::Down | KeyCode::Char('j') => app.move_selection(1, flags),
            KeyCode::PageUp => app.page_selection(-1, flags),
            KeyCode::PageDown => app.page_selection(1, flags),
            KeyCode::Home => app.select_edge(false, flags),
            KeyCode::End => app.select_edge(true, flags),
            KeyCode::Enter | KeyCode::Char(' ') => app.toggle_expand_selected(flags, now_ms),
            KeyCode::Right => app.set_selected_expansion(true),
            KeyCode::Left => app.set_selected_expansion(false),
            _ => {}
        },
        PaneId::Files => match key.code {
            KeyCode::Up | KeyCode::Char('k') => app.move_files_selection(-1),
            KeyCode::Down | KeyCode::Char('j') => app.move_files_selection(1),
            KeyCode::PageUp => app.files_page(-1),
            KeyCode::PageDown => app.files_page(1),
            KeyCode::Home => app.files_edge(false),
            KeyCode::End => app.files_edge(true),
            KeyCode::Enter | KeyCode::Char(' ') => {
                if let Some(row) = app.selected_file_row() {
                    app.activate_files_row(&row, flags, now_ms);
                }
            }
            KeyCode::Right => {
                if let Some(row) = app.selected_file_row() {
                    if row.kind == FileRowKind::Dir {
                        if let Some(tree) = app.files.as_mut() {
                            let _ = tree.set_expanded(&row.rel, true);
                        }
                        app.invalidate_preview();
                        let rel = row.rel.clone();
                        app.select_file_rel(&rel);
                        app.ensure_files_selection_visible();
                    }
                }
            }
            KeyCode::Left => {
                if let Some(row) = app.selected_file_row() {
                    if row.kind == FileRowKind::Dir {
                        if let Some(tree) = app.files.as_mut() {
                            let _ = tree.set_expanded(&row.rel, false);
                        }
                        app.invalidate_preview();
                        let rel = row.rel.clone();
                        app.select_file_rel(&rel);
                        app.ensure_files_selection_visible();
                    }
                }
            }
            _ => {}
        },
        PaneId::Main => match key.code {
            KeyCode::Up | KeyCode::Char('k') => app.scroll_main_by(-1),
            KeyCode::Down | KeyCode::Char('j') => app.scroll_main_by(1),
            KeyCode::PageUp => {
                let page = app.main_viewport().height.max(1) as isize;
                app.scroll_main_by(-page);
            }
            KeyCode::PageDown => {
                let page = app.main_viewport().height.max(1) as isize;
                app.scroll_main_by(page);
            }
            KeyCode::Home => app.main_home(),
            KeyCode::End => app.main_end(),
            KeyCode::Left => app.move_details_action_focus(-1),
            KeyCode::Right => app.move_details_action_focus(1),
            KeyCode::Enter => app.activate_focused_details_action(flags, now_ms),
            _ => {}
        },
        PaneId::Logs => match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                let viewport = app.log_viewport_h();
                app.scroll_logs_by(-1, viewport);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let viewport = app.log_viewport_h();
                app.scroll_logs_by(1, viewport);
            }
            KeyCode::PageUp => {
                let viewport = app.log_viewport_h();
                app.scroll_logs_by(-(viewport as isize), viewport);
            }
            KeyCode::PageDown => {
                let viewport = app.log_viewport_h();
                app.scroll_logs_by(viewport as isize, viewport);
            }
            KeyCode::Home => app.log_home(),
            KeyCode::End => app.log_end(),
            KeyCode::Left => app.move_log_action_focus(-1),
            KeyCode::Right => app.move_log_action_focus(1),
            KeyCode::Enter => app.activate_focused_log_action(flags, now_ms),
            _ => {}
        },
    }
    KeyOutcome::Continue
}

fn service_running(app: &mut App, now_ms: u64) -> Option<i32> {
    let mut job = app.running.take()?;
    let mut done: Option<(&'static str, String, i32)> = None;
    for _ in 0..MAX_DRAIN_PER_TICK {
        let Some(rx) = job.rx.as_ref() else {
            app.logs.push(format!(
                "error {}: execution channel disconnected",
                job.verb
            ));
            done = Some((job.verb, job.selector.clone(), 1));
            break;
        };
        match rx.try_recv() {
            Ok(UiEvent::Line(line)) => {
                let panic_line = line.starts_with("task ") && line.contains(" start ");
                app.logs.push(line);
                if panic_line
                    && debug_hook_enabled("POLYORCH_TUI_TEST_PANIC")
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
            let rx = job.rx.take();
            drop(rx);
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
    let mut child_started_ms: Option<u64> = None;
    let mut post_start_hook_fired = false;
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
        if app.running.is_some() && child_started_ms.is_none() {
            let started = app
                .logs
                .entries
                .iter()
                .any(|entry| entry.text.starts_with("task ") && entry.text.contains(" start "));
            if started {
                child_started_ms = Some(now_ms);
            }
        }
        let mut draw_error_after_start = false;
        if app.running.is_some() && !post_start_hook_fired {
            if let Some(started) = child_started_ms {
                if now_ms.saturating_sub(started) >= 150 {
                    if debug_hook_enabled("POLYORCH_TUI_TEST_POLL_ERROR_AFTER_START") {
                        return Err(io::Error::other("POLYORCH_TUI_TEST_POLL_ERROR_AFTER_START"));
                    }
                    if debug_hook_enabled("POLYORCH_TUI_TEST_DRAW_ERROR_AFTER_START") {
                        post_start_hook_fired = true;
                        draw_error_after_start = true;
                    }
                }
            }
        }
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
        if first_draw || dirty || draw_error_after_start {
            terminal.draw(|frame| draw(frame, app))?;
            dirty = false;
            if draw_error_after_start {
                return Err(io::Error::other("POLYORCH_TUI_TEST_DRAW_ERROR_AFTER_START"));
            }
            if first_draw {
                first_draw = false;
                if debug_hook_enabled("POLYORCH_TUI_TEST_PANIC")
                    && std::env::var("POLYORCH_TUI_TEST_PANIC").ok().as_deref() == Some("1")
                {
                    panic!("POLYORCH_TUI_TEST_PANIC");
                }
                if debug_hook_enabled("POLYORCH_TUI_TEST_DRAW_ERROR") {
                    return Err(io::Error::other("POLYORCH_TUI_TEST_DRAW_ERROR"));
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
    app.hydrate_capabilities(flags);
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
        Ok(Ok(code)) => {
            if code != 0 {
                let _ = abort_active_child();
            }
            code
        }
        Ok(Err(error)) => {
            let _ = abort_active_child();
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
            std::fs::write(
                dir.join(name),
                "[build]\ncommand = [\"/bin/true\"]\n[test]\ncommand = [\"/bin/true\"]\n[pack]\ncommand = [\"/bin/true\"]\n[run]\ncommand = [\"/bin/true\"]\n[clean]\ncommand = [\"/bin/true\"]\n",
            )
            .unwrap();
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
        assert_eq!(rows[node_index + 1], Row::ActionGroup { target: b.clone() });
        assert_eq!(
            rows[node_index + 2],
            Row::ReferenceGroup {
                from: b.clone(),
                group: RefGroup::Needs
            }
        );
        assert_eq!(
            rows[node_index + 3],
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
        assert_eq!(rows[a_index + 1], Row::ActionGroup { target: a.clone() });
        assert_eq!(
            rows[a_index + 2],
            Row::ReferenceGroup {
                from: a.clone(),
                group: RefGroup::UsedBy
            }
        );
        assert_eq!(
            rows[a_index + 3],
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
                verbs: None,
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

        // Draw never retries; explicit selection retries a cached error once.
        app.capabilities.insert(
            alpha.clone(),
            crate::tui_action::TargetCapability::Known(all_verbs()),
        );
        app.details.insert(alpha.clone(), Err("cached".into()));
        app.selection = Selection::Node(alpha.clone());
        app.logs.clear();
        let _ = draw_at(&mut app, 100, 30);
        let _ = draw_at(&mut app, 100, 30);
        assert!(matches!(app.details.get(&alpha), Some(Err(_))));
        assert_eq!(app.logs.len(), 0);
        app.set_selection(Selection::Node(alpha.clone()), &flags);
        assert!(matches!(app.details.get(&alpha), Some(Ok(_))));
        assert_eq!(
            app.capabilities.get(&alpha),
            Some(&crate::tui_action::TargetCapability::Known(all_verbs()))
        );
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
            verbs: None,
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
            verbs: None,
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
            rx: Some(rx),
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
            rx: Some(rx),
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
        assert!(layout_areas(
            Rect::new(0, 0, 0, 0),
            PaneId::Workspace,
            PanelState::default()
        )
        .is_none());
        assert!(layout_areas(
            Rect::new(0, 0, 1, 1),
            PaneId::Workspace,
            PanelState::default()
        )
        .is_some());
        let layout = layout_areas(
            Rect::new(0, 0, 40, 10),
            PaneId::Workspace,
            PanelState::default(),
        )
        .unwrap();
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
        assert_eq!(app.focus, PaneId::Workspace);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, PaneId::Files);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, PaneId::Main);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, PaneId::Logs);
        press(&mut app, KeyCode::BackTab);
        assert_eq!(app.focus, PaneId::Main);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, PaneId::Logs);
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
        assert_eq!(app.status, "action disabled: no target selected");
        press(&mut app, KeyCode::Char('r'));
        assert_eq!(app.status, "action disabled: no target selected");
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
        assert!(layout_areas(
            Rect::new(0, 0, 0, 0),
            PaneId::Workspace,
            PanelState::default()
        )
        .is_none());
        let one = layout_areas(
            Rect::new(0, 0, 1, 1),
            PaneId::Workspace,
            PanelState::default(),
        )
        .unwrap();
        assert_eq!(one.header, Rect::new(0, 0, 1, 1));
        assert_eq!(one.body.height, 0);
        assert!(one.footer_status.is_none());
        assert!(one.footer_hints.is_none());

        let wide = layout_areas(
            Rect::new(0, 0, 100, 30),
            PaneId::Workspace,
            PanelState::default(),
        )
        .unwrap();
        assert_eq!(wide.mode, LayoutMode::Ide);
        assert_eq!(wide.header.height, 3);
        assert_eq!(wide.body.height, 25);
        assert_eq!(wide.footer_status.unwrap().height, 1);
        assert_eq!(wide.footer_hints.unwrap().height, 1);
        assert_eq!(wide.pane(PaneId::Workspace), Rect::new(0, 3, 30, 13));
        assert_eq!(wide.pane(PaneId::Files), Rect::new(0, 16, 30, 12));
        assert_eq!(wide.pane(PaneId::Main), Rect::new(30, 3, 70, 15));
        assert_eq!(wide.pane(PaneId::Logs), Rect::new(30, 18, 70, 10));

        let compact = layout_areas(
            Rect::new(0, 0, 96, 10),
            PaneId::Workspace,
            PanelState::default(),
        )
        .unwrap();
        assert_eq!(compact.mode, LayoutMode::Compact);
        assert_eq!(compact.header.height, 2);
        assert_eq!(compact.body.height, 6);
        assert_eq!(compact.footer_status.unwrap().height, 1);
        assert_eq!(compact.footer_hints.unwrap().height, 1);
        assert_eq!(compact.pane(PaneId::Files), Rect::ZERO);

        let compact64 = layout_areas(
            Rect::new(0, 0, 64, 12),
            PaneId::Workspace,
            PanelState::default(),
        )
        .unwrap();
        assert_eq!(compact64.mode, LayoutMode::Compact);
        assert_eq!(compact64.header.height, 3);
        assert_eq!(compact64.body.height, 7);

        let stacked = layout_areas(
            Rect::new(0, 0, 63, 18),
            PaneId::Workspace,
            PanelState::default(),
        )
        .unwrap();
        assert_eq!(stacked.mode, LayoutMode::Stacked);
        assert_eq!(stacked.header.height, 3);
        assert_eq!(stacked.body.height, 13);
        assert_eq!(
            stacked.pane(PaneId::Workspace).height
                + stacked.pane(PaneId::Main).height
                + stacked.pane(PaneId::Logs).height,
            stacked.body.height
        );
        assert_eq!(stacked.pane(PaneId::Files), Rect::ZERO);

        let single =
            layout_areas(Rect::new(0, 0, 63, 12), PaneId::Main, PanelState::default()).unwrap();
        assert_eq!(single.mode, LayoutMode::Single);
        assert_eq!(single.pane(PaneId::Main), single.body);
        assert_eq!(single.pane(PaneId::Workspace), Rect::ZERO);
        assert_eq!(single.pane(PaneId::Logs), Rect::ZERO);
        assert_eq!(single.pane(PaneId::Files), Rect::ZERO);

        let small = layout_areas(
            Rect::new(0, 0, 40, 10),
            PaneId::Workspace,
            PanelState::default(),
        )
        .unwrap();
        assert_eq!(small.mode, LayoutMode::Single);
        assert_eq!(small.header.height, 2);
        assert_eq!(small.body.height, 6);

        let two = layout_areas(
            Rect::new(0, 0, 40, 2),
            PaneId::Workspace,
            PanelState::default(),
        )
        .unwrap();
        assert_eq!(two.header.height, 1);
        assert_eq!(two.body.height, 0);
        assert!(two.footer_status.is_none());
        assert_eq!(two.footer_hints.unwrap().height, 1);
    }

    #[test]
    fn focus_order_and_visible_fallback_all_modes() {
        let mut app = sample_app();
        assert_eq!(app.focus, PaneId::Workspace);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, PaneId::Files);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, PaneId::Main);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, PaneId::Logs);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, PaneId::Workspace);
        press(&mut app, KeyCode::BackTab);
        assert_eq!(app.focus, PaneId::Logs);
        for (width, height, mode) in [
            (100, 30, LayoutMode::Ide),
            (70, 20, LayoutMode::Compact),
            (50, 20, LayoutMode::Stacked),
            (40, 10, LayoutMode::Single),
        ] {
            for focus in [PaneId::Workspace, PaneId::Main, PaneId::Logs] {
                let layout =
                    layout_areas(Rect::new(0, 0, width, height), focus, PanelState::default())
                        .unwrap();
                assert_eq!(layout.mode, mode);
                let index = focus.index();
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
        app.focus = PaneId::Main;
        let terminal = draw_at(&mut app, 40, 10);
        let text = buffer_text(&terminal);
        assert!(text.contains("Details"), "{text}");
        assert!(text.contains("selector: target:alpha"), "{text}");
        assert!(!text.contains("Workspace"), "{text}");
    }

    #[test]
    fn focus_title_prefix_and_style_cells() {
        let mut app = sample_app();
        app.color = true;
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(text.contains("▸ Workspace"), "{text}");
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
            "▸ Workspace",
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
        let buffer = terminal.backend().buffer();
        let styles: Vec<(Color, Modifier)> = (0..buffer.area.width)
            .map(|x| {
                let cell = buffer.cell((x, 29)).unwrap();
                (cell.fg, cell.modifier)
            })
            .collect();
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
            compact_hints.contains("Acts"),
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
    fn ide_dispatch_disabled_errors_use_action_disabled_prefix() {
        let flags = workspace_flags("dispatch-prefix", "");
        let root = ide_root(&flags);
        std::fs::write(
            root.join("alpha.toml"),
            "[build]\ncommand = [\"/bin/true\"]\n",
        )
        .unwrap();
        let mut app = App::from_queries(
            &flags,
            &list_json(&["alpha", "beta"], &[]),
            Ok(sample_graph()),
        );
        app.ensure_selected_describe(&flags);
        let alpha = NodeKey::new(NodeKind::Target, "alpha");
        app.open_palette();
        type_text(&mut app, &flags, "test");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert_eq!(
            app.status,
            "action disabled: adapter does not support verb `test`"
        );
        app.close_palette();

        app.set_selection(Selection::Node(alpha.clone()), &flags);
        app.focus_pane(PaneId::Main);
        let _ = draw_at(&mut app, 100, 30);
        let test_hit = *app
            .detail_action_hits
            .iter()
            .find(|hit| hit.action_id == "target.test")
            .expect("test button");
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                test_hit.rect.x + 1,
                test_hit.rect.y,
            ),
            &flags,
            0,
        );
        assert_eq!(
            app.status,
            "action disabled: adapter does not support verb `test`"
        );

        app.activate_target_action(
            Selection::TargetAction {
                target: alpha,
                action_id: "target.test",
            },
            "target.test",
            &flags,
            0,
        );
        assert_eq!(
            app.status,
            "action disabled: adapter does not support verb `test`"
        );

        app.set_selection(Selection::Section(NodeKind::Target), &flags);
        assert_eq!(
            app.dispatch_action("target.build", &flags, 0),
            KeyOutcome::Continue
        );
        assert_eq!(app.status, "action disabled: no target selected");
        let _ = draw_at(&mut app, 100, 30);
        let build_hit = app
            .footer_hits
            .iter()
            .find(|hit| hit.action == FooterAction::Action("target.build"))
            .copied()
            .expect("build footer hit");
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
        assert_eq!(app.status, "action disabled: no target selected");
        assert!(app.running.is_none());
    }

    #[test]
    fn ide_clean_confirmation_covers_shared_surfaces_and_executes_after_confirm() {
        let flags = workspace_flags("clean-surfaces", "");
        let alpha = NodeKey::new(NodeKind::Target, "alpha");
        let expected = Selection::Node(alpha.clone());
        let make_app = || {
            App::from_queries(
                &flags,
                &list_json(&["alpha", "beta"], &[]),
                Ok(sample_graph()),
            )
        };

        let mut app = make_app();
        app.open_palette();
        type_text(&mut app, &flags, "clean");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert_eq!(
            app.confirm,
            Some(ConfirmKind::Clean {
                target: expected.clone()
            })
        );
        assert!(!app.palette_open);
        assert!(app.running.is_none());
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        let job = app.running.as_ref().expect("palette clean started");
        assert_eq!((job.verb, job.selector.as_str()), ("clean", "target:alpha"));
        drain_running(&mut app);

        let mut app = make_app();
        app.open_palette();
        type_text(&mut app, &flags, "clean");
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
        assert_eq!(
            app.confirm,
            Some(ConfirmKind::Clean {
                target: expected.clone()
            })
        );
        assert!(!app.palette_open);
        assert!(app.running.is_none());
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Esc, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(app.confirm.is_none());
        assert!(app.running.is_none());

        let mut app = make_app();
        app.focus_pane(PaneId::Main);
        let _ = draw_at(&mut app, 100, 30);
        let clean_hit = *app
            .detail_action_hits
            .iter()
            .find(|hit| hit.action_id == "target.clean")
            .expect("clean button");
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                clean_hit.rect.x + 1,
                clean_hit.rect.y,
            ),
            &flags,
            0,
        );
        assert_eq!(
            app.confirm,
            Some(ConfirmKind::Clean {
                target: expected.clone()
            })
        );
        assert!(app.running.is_none());
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        let job = app.running.as_ref().expect("details click clean started");
        assert_eq!(job.selector, "target:alpha");
        drain_running(&mut app);

        let mut app = make_app();
        app.focus_pane(PaneId::Main);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(&mut app, key(KeyCode::Left), &flags, 0);
        assert_eq!(app.details_action_focus, Some(4));
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert_eq!(
            app.confirm,
            Some(ConfirmKind::Clean {
                target: expected.clone()
            })
        );
        assert!(app.running.is_none());
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.running.is_some());
        drain_running(&mut app);

        let mut app = make_app();
        app.set_selection(
            Selection::TargetAction {
                target: alpha.clone(),
                action_id: "target.clean",
            },
            &flags,
        );
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert_eq!(
            app.confirm,
            Some(ConfirmKind::Clean {
                target: expected.clone()
            })
        );
        assert!(app.running.is_none());
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.running.is_some());
        drain_running(&mut app);

        let mut app = make_app();
        app.expanded.insert(alpha.clone(), true);
        app.actions_expanded.insert(alpha.clone(), true);
        let _ = draw_at(&mut app, 100, 30);
        let inner = app
            .last_layout
            .as_ref()
            .unwrap()
            .inner_pane(PaneId::Workspace);
        let row_index = app
            .flatten_rows()
            .iter()
            .position(|row| {
                matches!(row, Row::Action { target, action_id } if target == &alpha && *action_id == "target.clean")
            })
            .expect("clean row");
        let scroll = app.outline_scroll;
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                inner.x + 2,
                inner.y + (row_index - scroll) as u16,
            ),
            &flags,
            0,
        );
        assert_eq!(
            app.confirm,
            Some(ConfirmKind::Clean {
                target: expected.clone()
            })
        );
        assert!(app.running.is_none());
        assert_eq!(app.focus, PaneId::Workspace);
    }

    #[test]
    fn ide_tree_action_row_selection_precedes_dispatch() {
        let flags = workspace_flags("tree-row-select", "");
        let mut app = App::from_queries(
            &flags,
            &list_json(&["alpha", "beta"], &[]),
            Ok(sample_graph()),
        );
        let beta = NodeKey::new(NodeKind::Target, "beta");
        app.expanded.insert(beta.clone(), true);
        app.actions_expanded.insert(beta.clone(), true);
        let _ = draw_at(&mut app, 100, 30);
        let inner = app
            .last_layout
            .as_ref()
            .unwrap()
            .inner_pane(PaneId::Workspace);
        let row_index = app
            .flatten_rows()
            .iter()
            .position(|row| {
                matches!(row, Row::Action { target, action_id } if target == &beta && *action_id == "target.build")
            })
            .expect("beta build row");
        let scroll = app.outline_scroll;
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                inner.x + 2,
                inner.y + (row_index - scroll) as u16,
            ),
            &flags,
            0,
        );
        assert_eq!(
            app.selection,
            Selection::TargetAction {
                target: beta,
                action_id: "target.build",
            }
        );
        assert_eq!(app.focus, PaneId::Workspace);
        let job = app.running.as_ref().expect("beta build started");
        assert_eq!(job.verb, "build");
        assert_eq!(job.selector, "target:beta");
        drain_running(&mut app);
    }

    #[test]
    fn ide_palette_clean_confirmation_closes_palette() {
        let flags = workspace_flags("palette-clean-close", "");
        let mut app = App::from_queries(
            &flags,
            &list_json(&["alpha", "beta"], &[]),
            Ok(sample_graph()),
        );
        app.open_palette();
        type_text(&mut app, &flags, "clean");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(!app.palette_open);
        assert!(matches!(app.confirm, Some(ConfirmKind::Clean { .. })));
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Esc, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(!app.palette_open);
        assert!(app.confirm.is_none());
    }

    #[test]
    fn ide_view_focus_files_ide_expands_collapsed_files() {
        let (flags, mut app) = ide_flags_app("focus-files-expand", &[("a.txt", "x")]);
        let _ = draw_at(&mut app, 100, 30);
        app.panel.set_collapsed(PaneId::Files, true);
        app.focus_pane(PaneId::Workspace);
        app.open_palette();
        type_text(&mut app, &flags, "focus files");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(!app.panel.is_collapsed(PaneId::Files));
        assert_eq!(app.focus, PaneId::Files);
        app.focus_pane(PaneId::Workspace);
        app.dispatch_action("view.focus_files", &flags, 0);
        assert_eq!(app.focus, PaneId::Files);
        assert!(!app.panel.is_collapsed(PaneId::Files));
    }

    #[test]
    fn ide_normal_ctrl_and_alt_bare_keys_do_not_dispatch() {
        let flags = workspace_flags("normal-modifiers", "");
        let mut app = App::from_queries(
            &flags,
            &list_json(&["alpha", "beta"], &[]),
            Ok(sample_graph()),
        );
        app.logs.push("log line".to_string());
        let _ = draw_at(&mut app, 100, 30);
        let zoom_before = app.panel.zoomed;
        let collapsed_before = app.panel.collapsed;
        for ch in ['b', 't', 'l', 'h', 'q'] {
            for mods in [KeyModifiers::CONTROL, KeyModifiers::ALT] {
                let outcome = handle_key(&mut app, key_event(KeyCode::Char(ch), mods), &flags, 0);
                assert_eq!(outcome, KeyOutcome::Continue, "{ch} {mods:?}");
                assert!(app.running.is_none(), "{ch} {mods:?}");
                assert_eq!(app.logs.len(), 1, "{ch} {mods:?}");
                assert_eq!(app.panel.zoomed, zoom_before, "{ch} {mods:?}");
                assert_eq!(app.panel.collapsed, collapsed_before, "{ch} {mods:?}");
            }
        }
        app.focus_pane(PaneId::Logs);
        let _ = draw_at(&mut app, 100, 30);
        for mods in [KeyModifiers::CONTROL, KeyModifiers::ALT] {
            let outcome = handle_key(&mut app, key_event(KeyCode::Char('t'), mods), &flags, 0);
            assert_eq!(outcome, KeyOutcome::Continue);
            assert!(app.running.is_none());
            let outcome = handle_key(&mut app, key_event(KeyCode::Char('l'), mods), &flags, 0);
            assert_eq!(outcome, KeyOutcome::Continue);
            assert_eq!(app.logs.len(), 1);
        }
        let mut fresh = App::from_queries(
            &flags,
            &list_json(&["alpha", "beta"], &[]),
            Ok(sample_graph()),
        );
        let _ = handle_key(
            &mut fresh,
            key_event(KeyCode::Char('p'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(fresh.palette_open);
        assert!(fresh.running.is_none());
    }

    #[test]
    fn ide_direct_key_action_map_context_matrix() {
        let flags = workspace_flags("direct-map", "");
        let mut app = App::from_queries(
            &flags,
            &list_json(&["alpha", "beta"], &["build"]),
            Ok(graph_json(
                &[
                    ("target", "alpha", &[]),
                    ("target", "beta", &[]),
                    ("task", "build", &[]),
                ],
                &[],
            )),
        );
        let _ = draw_at(&mut app, 100, 30);
        for (ch, expected) in [
            ('b', "target.build"),
            ('t', "target.test"),
            ('p', "target.pack"),
            ('c', "target.clean"),
        ] {
            app.set_selection(
                Selection::Node(NodeKey::new(NodeKind::Target, "alpha")),
                &flags,
            );
            assert_eq!(
                direct_action_id(&app, key(KeyCode::Char(ch))),
                Some(expected)
            );
        }
        app.set_selection(
            Selection::Node(NodeKey::new(NodeKind::Task, "build")),
            &flags,
        );
        assert_eq!(
            direct_action_id(&app, key(KeyCode::Char('r'))),
            Some("task.run")
        );
        app.set_selection(
            Selection::Node(NodeKey::new(NodeKind::Target, "alpha")),
            &flags,
        );
        assert_eq!(
            direct_action_id(&app, key(KeyCode::Char('r'))),
            Some("target.run")
        );
        assert_eq!(
            direct_action_id(&app, key(KeyCode::Char('x'))),
            Some("execution.cancel")
        );
        let _ = handle_key(&mut app, key(KeyCode::Char('x')), &flags, 0);
        assert_eq!(app.status, "action disabled: no running execution");

        app.focus_pane(PaneId::Files);
        let _ = draw_at(&mut app, 100, 30);
        assert_eq!(
            direct_action_id(&app, key(KeyCode::Char('e'))),
            Some("files.edit")
        );
        assert_eq!(
            direct_action_id(&app, key(KeyCode::Char('/'))),
            Some("files.filter")
        );
        app.focus_pane(PaneId::Main);
        let _ = draw_at(&mut app, 100, 30);
        assert_eq!(
            direct_action_id(&app, key(KeyCode::Char('e'))),
            Some("main.edit")
        );
        assert_eq!(
            direct_action_id(&app, key(KeyCode::Char('w'))),
            Some("main.toggle_wrap")
        );
        assert_eq!(
            direct_action_id(&app, key(KeyCode::Char('/'))),
            Some("view.filter")
        );
        app.focus_pane(PaneId::Logs);
        let _ = draw_at(&mut app, 100, 30);
        assert_eq!(
            direct_action_id(&app, key(KeyCode::Char('w'))),
            Some("logs.toggle_wrap")
        );
        assert_eq!(
            direct_action_id(&app, key(KeyCode::Char('f'))),
            Some("logs.toggle_follow")
        );
        assert_eq!(
            direct_action_id(&app, key(KeyCode::Char('l'))),
            Some("logs.clear")
        );
        assert_eq!(
            direct_action_id(&app, key(KeyCode::Char('g'))),
            Some("logs.top")
        );
        assert_eq!(
            direct_action_id(&app, key(KeyCode::Char('G'))),
            Some("logs.bottom")
        );
        app.focus_pane(PaneId::Workspace);
        let _ = draw_at(&mut app, 100, 30);
        assert_eq!(
            direct_action_id(&app, key(KeyCode::Char('/'))),
            Some("view.filter")
        );
        assert_eq!(
            direct_action_id(&app, key(KeyCode::Char('z'))),
            Some("view.toggle_zoom")
        );
        assert_eq!(
            direct_action_id(&app, key(KeyCode::Char('h'))),
            Some("view.toggle_pane_collapse")
        );
        assert_eq!(
            direct_action_id(&app, key(KeyCode::Char('?'))),
            Some("help.show")
        );
        for ch in ['z', 'h', '?'] {
            assert_eq!(
                direct_action_id(&app, key_event(KeyCode::Char(ch), KeyModifiers::CONTROL)),
                None
            );
            assert_eq!(
                direct_action_id(&app, key_event(KeyCode::Char(ch), KeyModifiers::ALT)),
                None
            );
        }

        app.set_selection(
            Selection::Node(NodeKey::new(NodeKind::Task, "build")),
            &flags,
        );
        let _ = handle_key(&mut app, key(KeyCode::Char('r')), &flags, 0);
        let job = app.running.as_ref().expect("task run started");
        assert_eq!((job.verb, job.selector.as_str()), ("run", "task:build"));
        drain_running(&mut app);
        app.set_selection(
            Selection::Node(NodeKey::new(NodeKind::Target, "alpha")),
            &flags,
        );
        let _ = handle_key(&mut app, key(KeyCode::Char('r')), &flags, 0);
        let job = app.running.as_ref().expect("target run started");
        assert_eq!(job.selector, "target:alpha");
        drain_running(&mut app);
    }

    #[test]
    fn ide_direct_c_clean_requires_confirmation_and_cancel_invalidates() {
        let flags = workspace_flags("direct-c-clean", "");
        let alpha = NodeKey::new(NodeKind::Target, "alpha");
        let mut app = App::from_queries(
            &flags,
            &list_json(&["alpha", "beta"], &[]),
            Ok(sample_graph()),
        );
        let _ = handle_key(&mut app, key(KeyCode::Char('c')), &flags, 0);
        assert_eq!(
            app.confirm,
            Some(ConfirmKind::Clean {
                target: Selection::Node(alpha.clone())
            })
        );
        assert!(app.running.is_none());
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.confirm.is_none());
        assert!(app.running.is_none());

        let _ = handle_key(&mut app, key(KeyCode::Char('c')), &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Clean { .. })));
        app.selection = Selection::Node(NodeKey::new(NodeKind::Target, "beta"));
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.confirm.is_none());
        assert!(app.running.is_none());
        assert!(
            app.status.contains("invalidated") || app.status.contains("disabled"),
            "{}",
            app.status
        );

        app.set_selection(Selection::Node(alpha), &flags);
        let _ = handle_key(&mut app, key(KeyCode::Char('c')), &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Clean { .. })));
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        let job = app.running.as_ref().expect("clean started");
        assert_eq!((job.verb, job.selector.as_str()), ("clean", "target:alpha"));
        drain_running(&mut app);
    }

    #[test]
    fn ide_direct_shortcut_disabled_error_uses_action_disabled_prefix() {
        let flags = workspace_flags("direct-prefix", "");
        let root = ide_root(&flags);
        std::fs::write(
            root.join("alpha.toml"),
            "[build]\ncommand = [\"/bin/true\"]\n",
        )
        .unwrap();
        let mut app = App::from_queries(
            &flags,
            &list_json(&["alpha", "beta"], &[]),
            Ok(sample_graph()),
        );
        app.ensure_selected_describe(&flags);
        app.focus_pane(PaneId::Workspace);
        let _ = handle_key(&mut app, key(KeyCode::Char('t')), &flags, 0);
        assert_eq!(
            app.status,
            "action disabled: adapter does not support verb `test`"
        );
        assert!(app.running.is_none());
    }

    #[test]
    fn ide_normal_quit_guard_and_explicit_ctrl_keys_preserved() {
        let (flags, mut app) = ide_flags_app("normal-quit-ctrl", &[("a.txt", "hello\n")]);
        let _ = draw_at(&mut app, 100, 30);
        assert!(!app.edit_enabled);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(app.edit_enabled);
        assert_eq!(app.status, "edit on");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(!app.edit_enabled);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('r'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(app.last_layout.is_some());
        let _ = handle_key(&mut app, key(KeyCode::F(5)), &flags, 0);
        assert!(app.last_layout.is_some());
        for mods in [KeyModifiers::ALT, KeyModifiers::CONTROL] {
            assert_eq!(
                handle_key(&mut app, key_event(KeyCode::Char('q'), mods), &flags, 0),
                KeyOutcome::Continue
            );
        }
        assert_eq!(
            handle_key(&mut app, key(KeyCode::Char('q')), &flags, 0),
            KeyOutcome::Quit
        );

        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('!')), &flags, 0);
        assert!(app.edit_dirty());
        assert!(!app.guard_edit(PendingAction::Quit));
        assert!(matches!(
            app.confirm,
            Some(ConfirmKind::Unsaved {
                pending: PendingAction::Quit
            })
        ));
        app.confirm_cancel();
        assert_eq!(
            handle_key(
                &mut app,
                key_event(KeyCode::Char('c'), KeyModifiers::CONTROL),
                &flags,
                0
            ),
            KeyOutcome::Continue
        );
        assert!(matches!(
            app.confirm,
            Some(ConfirmKind::Unsaved {
                pending: PendingAction::ExitEdit
            })
        ));
    }

    fn all_verbs() -> Vec<String> {
        ["build", "test", "pack", "clean", "run"]
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn ide_capability_batch_error_clears_stale_known_entries() {
        let flags = workspace_flags("cap-batch-err", "");
        let mut app = App::from_queries(
            &flags,
            &list_json(&["alpha", "beta"], &[]),
            Ok(sample_graph()),
        );
        let alpha = NodeKey::new(NodeKind::Target, "alpha");
        let beta = NodeKey::new(NodeKind::Target, "beta");
        for key in [&alpha, &beta] {
            app.capabilities.insert(
                key.clone(),
                crate::tui_action::TargetCapability::Known(all_verbs()),
            );
        }
        app.apply_capability_result(Err("config failed \x1b[31m".to_string()));
        for key in [&alpha, &beta] {
            assert_eq!(
                app.capabilities.get(key),
                Some(&crate::tui_action::TargetCapability::Unknown)
            );
        }
        assert!(app.logs.len() >= 1);
        let last = app
            .logs
            .entries
            .back()
            .map(|entry| entry.text.clone())
            .unwrap_or_default();
        assert!(!last.contains('\x1b'), "{last:?}");
        assert!(last.contains("config failed"), "{last:?}");
        assert!(app.status.contains("config failed"), "{}", app.status);
        app.selection = Selection::Node(alpha.clone());
        app.focus_pane(PaneId::Workspace);
        assert_eq!(
            app.palette_action_enabled("target.build"),
            Err("target capability unknown (describe unavailable)".to_string())
        );
        let _ = app.dispatch_action("target.build", &flags, 0);
        assert_eq!(
            app.status,
            "action disabled: target capability unknown (describe unavailable)"
        );
        assert!(app.running.is_none());
    }

    #[test]
    fn ide_capability_unknown_fails_closed_on_all_surfaces() {
        let flags = workspace_flags("cap-unknown", "");
        let root = ide_root(&flags);
        std::fs::remove_file(root.join("alpha.toml")).unwrap();
        std::fs::remove_file(root.join("beta.toml")).unwrap();
        let mut app = App::from_queries(
            &flags,
            &list_json(&["alpha", "beta"], &[]),
            Ok(sample_graph()),
        );
        let alpha = NodeKey::new(NodeKind::Target, "alpha");
        let beta = NodeKey::new(NodeKind::Target, "beta");
        app.capabilities.clear();
        app.capabilities
            .insert(beta.clone(), crate::tui_action::TargetCapability::Unknown);
        app.details
            .insert(alpha.clone(), Err("cached describe error".into()));
        app.selection = Selection::Node(alpha.clone());
        app.focus_pane(PaneId::Workspace);
        let expected = "action disabled: target capability unknown (describe unavailable)";
        assert_eq!(
            app.palette_action_enabled("target.build"),
            Err("target capability unknown (describe unavailable)".to_string())
        );
        assert_eq!(
            app.exec_plan_for_selection("build").unwrap_err(),
            "target capability unknown (describe unavailable)"
        );

        app.expanded.insert(alpha.clone(), true);
        app.actions_expanded.insert(alpha.clone(), true);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("Build b (disabled)"), "{text}");

        app.open_palette();
        type_text(&mut app, &flags, "build");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert_eq!(app.status, expected);
        assert!(app.running.is_none());
        app.close_palette();

        app.selection = Selection::Node(alpha.clone());
        app.focus_pane(PaneId::Main);
        let _ = draw_at(&mut app, 100, 30);
        let build_hit = *app
            .detail_action_hits
            .iter()
            .find(|hit| hit.action_id == "target.build")
            .expect("build bar hit");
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
        assert_eq!(app.status, expected);
        assert!(app.running.is_none());

        app.focus_pane(PaneId::Workspace);
        let _ = draw_at(&mut app, 100, 30);
        let build_footer = app
            .footer_hits
            .iter()
            .find(|hit| hit.action == FooterAction::Action("target.build"))
            .copied()
            .expect("build footer hit");
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                build_footer.rect.x + 1,
                build_footer.rect.y,
            ),
            &flags,
            0,
        );
        assert_eq!(app.status, expected);

        let scroll = app.outline_scroll;
        let inner = app
            .last_layout
            .as_ref()
            .unwrap()
            .inner_pane(PaneId::Workspace);
        let row_index = app
            .flatten_rows()
            .iter()
            .position(|row| {
                matches!(row, Row::Action { target, action_id } if target == &alpha && *action_id == "target.build")
            })
            .expect("alpha build row");
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                inner.x + 2,
                inner.y + (row_index - scroll) as u16,
            ),
            &flags,
            0,
        );
        assert_eq!(app.status, expected);
        assert!(app.running.is_none());

        app.set_selection(
            Selection::TargetAction {
                target: alpha.clone(),
                action_id: "target.build",
            },
            &flags,
        );
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert_eq!(app.status, expected);
        let _ = handle_key(&mut app, key(KeyCode::Char('b')), &flags, 0);
        assert_eq!(app.status, expected);
        assert!(app.running.is_none());
    }

    #[test]
    fn ide_capability_retries_once_on_explicit_selection_and_refresh_not_draw() {
        let flags = workspace_flags("cap-retry", "");
        let root = ide_root(&flags);
        std::fs::remove_file(root.join("alpha.toml")).unwrap();
        let mut app = App::from_queries(
            &flags,
            &list_json(&["alpha", "beta"], &[]),
            Ok(sample_graph()),
        );
        let alpha = NodeKey::new(NodeKind::Target, "alpha");
        let beta = NodeKey::new(NodeKind::Target, "beta");
        app.capabilities
            .insert(alpha.clone(), crate::tui_action::TargetCapability::Unknown);
        app.details.insert(alpha.clone(), Err("cached".into()));
        app.selection = Selection::Node(alpha.clone());
        app.logs.clear();
        let logs_before = app.logs.len();
        app.status.clear();
        let _ = draw_at(&mut app, 100, 30);
        let _ = draw_at(&mut app, 100, 30);
        assert_eq!(
            app.capabilities.get(&alpha),
            Some(&crate::tui_action::TargetCapability::Unknown)
        );
        assert_eq!(app.logs.len(), logs_before);

        app.set_selection(Selection::Node(beta.clone()), &flags);
        app.capabilities
            .insert(alpha.clone(), crate::tui_action::TargetCapability::Unknown);
        app.details.insert(alpha.clone(), Err("cached".into()));
        app.set_selection(Selection::Node(alpha.clone()), &flags);
        assert_eq!(
            app.capabilities.get(&alpha),
            Some(&crate::tui_action::TargetCapability::Unknown)
        );

        std::fs::write(
            root.join("alpha.toml"),
            "[build]\ncommand = [\"/bin/true\"]\n[test]\ncommand = [\"/bin/true\"]\n[pack]\ncommand = [\"/bin/true\"]\n[run]\ncommand = [\"/bin/true\"]\n[clean]\ncommand = [\"/bin/true\"]\n",
        )
        .unwrap();
        app.set_selection(Selection::Node(beta.clone()), &flags);
        app.capabilities
            .insert(alpha.clone(), crate::tui_action::TargetCapability::Unknown);
        app.details.insert(alpha.clone(), Err("cached".into()));
        app.set_selection(Selection::Node(alpha.clone()), &flags);
        assert_eq!(
            app.capabilities.get(&alpha),
            Some(&crate::tui_action::TargetCapability::Known(all_verbs()))
        );

        app.capabilities
            .insert(alpha.clone(), crate::tui_action::TargetCapability::Unknown);
        app.details.insert(alpha.clone(), Err("cached".into()));
        app.refresh_from_queries(
            Ok(list_json(&["alpha", "beta"], &[])),
            Ok(sample_graph()),
            &flags,
        );
        assert_eq!(
            app.capabilities.get(&alpha),
            Some(&crate::tui_action::TargetCapability::Known(all_verbs()))
        );
    }

    #[test]
    fn ide_refresh_hydrates_expanded_targets_from_batch_map() {
        let flags = workspace_flags("cap-refresh", "");
        let root = ide_root(&flags);
        std::fs::write(
            root.join("alpha.toml"),
            "[build]\ncommand = [\"/bin/true\"]\n",
        )
        .unwrap();
        let mut app = App::from_queries(
            &flags,
            &list_json(&["alpha", "beta"], &[]),
            Ok(sample_graph()),
        );
        let alpha = NodeKey::new(NodeKind::Target, "alpha");
        let beta = NodeKey::new(NodeKind::Target, "beta");
        for key in [&alpha, &beta] {
            app.capabilities.insert(
                key.clone(),
                crate::tui_action::TargetCapability::Known(all_verbs()),
            );
            app.expanded.insert(key.clone(), true);
            app.actions_expanded.insert(key.clone(), true);
        }
        app.selection = Selection::Node(alpha.clone());
        crate::reset_load_config_count();
        app.refresh_from_queries(
            Ok(list_json(&["alpha", "beta"], &[])),
            Ok(sample_graph()),
            &flags,
        );
        let loads = crate::load_config_count();
        assert!((1..=2).contains(&loads), "load_config count {loads}");
        assert_eq!(
            app.capabilities.get(&alpha),
            Some(&crate::tui_action::TargetCapability::Known(vec![
                "build".to_string()
            ]))
        );
        assert_eq!(
            app.capabilities.get(&beta),
            Some(&crate::tui_action::TargetCapability::Known(all_verbs()))
        );
        assert_eq!(
            app.palette_action_enabled("target.test"),
            Err("adapter does not support verb `test`".to_string())
        );
        assert_eq!(app.target_verb_enabled(&beta, "test"), Ok(()));
        assert!(app.expanded.get(&alpha).copied().unwrap_or(false));
        assert!(app.actions_group_expanded(&alpha));
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("Test t (disabled)"), "{text}");
    }

    #[test]
    fn ide_expand_all_uses_batch_capabilities() {
        let flags = workspace_flags("cap-expand-all", "");
        let root = ide_root(&flags);
        std::fs::write(
            root.join("alpha.toml"),
            "[build]\ncommand = [\"/bin/true\"]\n",
        )
        .unwrap();
        let mut app = App::from_queries(
            &flags,
            &list_json(&["alpha", "beta"], &[]),
            Ok(sample_graph()),
        );
        let alpha = NodeKey::new(NodeKind::Target, "alpha");
        let beta = NodeKey::new(NodeKind::Target, "beta");
        app.capabilities.clear();
        crate::reset_load_config_count();
        let _ = app.dispatch_action("outline.expand_all", &flags, 0);
        assert_eq!(crate::load_config_count(), 1);
        assert_eq!(
            app.capabilities.get(&alpha),
            Some(&crate::tui_action::TargetCapability::Known(vec![
                "build".to_string()
            ]))
        );
        assert_eq!(
            app.capabilities.get(&beta),
            Some(&crate::tui_action::TargetCapability::Known(all_verbs()))
        );
        assert!(
            app.details.is_empty(),
            "expand_all must not describe per target"
        );
        app.actions_expanded.insert(alpha.clone(), true);
        app.actions_expanded.insert(beta.clone(), true);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("Test t (disabled)"), "{text}");
        assert!(!app.capabilities.is_empty());
    }

    fn pane_rects_disjoint(app: &App) -> bool {
        let layout = app.last_layout.as_ref().expect("layout");
        let rects: Vec<Rect> = [PaneId::Workspace, PaneId::Files, PaneId::Main, PaneId::Logs]
            .into_iter()
            .map(|pane| layout.pane(pane))
            .filter(|rect| rect.width > 0 && rect.height > 0)
            .collect();
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                let a = rects[i];
                let b = rects[j];
                let x1 = a.x.max(b.x);
                let y1 = a.y.max(b.y);
                let x2 = (a.x + a.width).min(b.x + b.width);
                let y2 = (a.y + a.height).min(b.y + b.height);
                if x1 < x2 && y1 < y2 {
                    return false;
                }
            }
        }
        true
    }

    fn footer_action_rect(app: &App, action: FooterAction) -> Option<Rect> {
        app.footer_hits
            .iter()
            .find(|hit| hit.action == action)
            .map(|hit| hit.rect)
    }

    #[test]
    fn ide_both_sidebar_collapsed_logs_and_main_zoom_rects_disjoint() {
        for zoomed in [PaneId::Logs, PaneId::Main, PaneId::Workspace, PaneId::Files] {
            let (flags, mut app) = ide_flags_app("ide-overlap", &[("a.txt", "a")]);
            let _ = draw_at(&mut app, 100, 30);
            app.panel.set_collapsed(PaneId::Workspace, true);
            app.panel.set_collapsed(PaneId::Files, true);
            app.panel.zoomed = Some(zoomed);
            app.focus_pane(zoomed);
            let _ = draw_at(&mut app, 100, 30);
            assert!(
                pane_rects_disjoint(&app),
                "overlapping panes for zoom {zoomed:?}: {:?}",
                app.last_layout
            );
            let layout = app.last_layout.as_ref().unwrap();
            assert!(layout.pane(zoomed).width > 0 && layout.pane(zoomed).height > 0);
            if zoomed == PaneId::Logs {
                assert_eq!(layout.pane(PaneId::Main), Rect::ZERO);
                let center_x = layout.pane(PaneId::Logs).x + layout.pane(PaneId::Logs).width / 2;
                let center_y = layout.pane(PaneId::Logs).y + 2;
                handle_mouse_at(
                    &mut app,
                    mouse_event(MouseEventKind::Down(MouseButton::Left), center_x, center_y),
                    &flags,
                    0,
                );
                assert_eq!(app.focus, PaneId::Logs);
                assert_eq!(app.panel.zoomed, Some(PaneId::Logs));
                let _ = draw_at(&mut app, 100, 30);
                let rail = app
                    .pane_hits
                    .iter()
                    .find(|hit| hit.pane == PaneId::Workspace && hit.control == PaneControl::Rail)
                    .copied()
                    .expect("rail workspace hit");
                handle_mouse_at(
                    &mut app,
                    mouse_event(
                        MouseEventKind::Down(MouseButton::Left),
                        rail.rect.x,
                        rail.rect.y,
                    ),
                    &flags,
                    0,
                );
                assert!(!app.panel.is_collapsed(PaneId::Workspace));
                assert_eq!(app.focus, PaneId::Workspace);
            }
        }
    }

    #[test]
    fn ide_fallback_files_focus_full_body_and_tab_cycle() {
        let (flags, mut app) = ide_flags_app("ide-files-fallback", &[("a.txt", "hello")]);
        let _ = draw_at(&mut app, 80, 24);
        app.focus_pane(PaneId::Workspace);
        for (w, h) in [(80, 24), (60, 14), (40, 10)] {
            let _ = draw_at(&mut app, w, h);
            app.focus_pane(PaneId::Workspace);
            let _ = draw_at(&mut app, w, h);
            let mut seen = Vec::new();
            for _ in 0..4 {
                seen.push(app.focus);
                let _ = handle_key(&mut app, key(KeyCode::Tab), &flags, 0);
            }
            assert_eq!(
                seen,
                vec![PaneId::Workspace, PaneId::Files, PaneId::Main, PaneId::Logs],
                "tab order at {w}x{h}"
            );
            assert_eq!(app.focus, PaneId::Workspace);
            app.focus_pane(PaneId::Files);
            let _ = draw_at(&mut app, w, h);
            let layout = app.last_layout.as_ref().unwrap();
            assert_eq!(layout.mode, LayoutMode::Single);
            let files_rect = layout.pane(PaneId::Files);
            assert_eq!(files_rect, layout.body);
            for pane in [PaneId::Workspace, PaneId::Main, PaneId::Logs] {
                assert_eq!(layout.pane(pane), Rect::ZERO);
            }
            let text = buffer_text(&draw_at(&mut app, w, h));
            assert!(text.contains("Files [2/4]"), "{text}");
            if w == 40 && h == 10 {
                let mut texts = Vec::new();
                for pane in [PaneId::Workspace, PaneId::Files, PaneId::Main, PaneId::Logs] {
                    app.focus_pane(pane);
                    texts.push(buffer_text(&draw_at(&mut app, w, h)));
                }
                assert!(texts[0].contains("Workspace [1/4]"), "{}", texts[0]);
                assert!(texts[1].contains("Files [2/4]"), "{}", texts[1]);
                assert!(texts[2].contains("Details [3/4]"), "{}", texts[2]);
                assert!(texts[3].contains("Logs [4/4] (0 lines)"), "{}", texts[3]);
            }
        }
        let _ = draw_at(&mut app, 80, 24);
        app.focus_pane(PaneId::Files);
        app.files.as_mut().unwrap().set_expanded("a.txt", true).ok();
        let indices = app.filtered_file_indices();
        let rows = app.files.as_ref().unwrap().rows();
        app.files_selection = indices
            .iter()
            .position(|idx| {
                rows.get(*idx)
                    .map(|row| row.rel == "a.txt")
                    .unwrap_or(false)
            })
            .expect("a.txt row");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert_eq!(app.focus, PaneId::Main);
        assert_eq!(app.main_view, MainView::File("a.txt".into()));
        app.set_status_info("boom");
        app.focus_pane(PaneId::Workspace);
        let _ = draw_at(&mut app, 80, 24);
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.status.is_empty());
    }

    #[test]
    fn ide_fallback_focus_files_footer_toggle_and_previous_pane() {
        for previous in [PaneId::Workspace, PaneId::Main] {
            for (w, h) in [(80, 24), (60, 14)] {
                let (flags, mut app) = ide_flags_app("ide-files-toggle", &[("a.txt", "hello")]);
                let _ = draw_at(&mut app, w, h);
                app.focus_pane(previous);
                let _ = draw_at(&mut app, w, h);
                assert!(
                    buffer_text(&draw_at(&mut app, w, h)).contains("Files"),
                    "footer files hint"
                );
                let files_hit = footer_action_rect(&app, FooterAction::Action("view.focus_files"))
                    .expect("files footer hit");
                handle_mouse_at(
                    &mut app,
                    mouse_event(
                        MouseEventKind::Down(MouseButton::Left),
                        files_hit.x + 1,
                        files_hit.y,
                    ),
                    &flags,
                    0,
                );
                assert_eq!(app.focus, PaneId::Files);
                let text = buffer_text(&draw_at(&mut app, w, h));
                let layout = app.last_layout.as_ref().unwrap();
                assert_eq!(layout.mode, LayoutMode::Single);
                assert_eq!(layout.pane(PaneId::Files), layout.body);
                assert!(text.contains("Back"), "{text}");
                let back_hit = footer_action_rect(&app, FooterAction::Action("view.focus_files"))
                    .expect("back footer hit");
                handle_mouse_at(
                    &mut app,
                    mouse_event(
                        MouseEventKind::Down(MouseButton::Left),
                        back_hit.x + 1,
                        back_hit.y,
                    ),
                    &flags,
                    0,
                );
                assert_eq!(app.focus, previous, "{w}x{h} previous {previous:?}");
                app.focus_pane(previous);
                let _ = draw_at(&mut app, w, h);
                app.open_palette();
                type_text(&mut app, &flags, "focus files");
                let _ = handle_key(
                    &mut app,
                    key_event(KeyCode::Enter, KeyModifiers::NONE),
                    &flags,
                    0,
                );
                assert_eq!(app.focus, PaneId::Files);
                let _ = draw_at(&mut app, w, h);
                app.open_help();
                let _ = draw_at(&mut app, w, h);
                let saved_hit = footer_action_rect(&app, FooterAction::Action("view.focus_files"));
                if let Some(hit) = saved_hit {
                    handle_mouse_at(
                        &mut app,
                        mouse_event(MouseEventKind::Down(MouseButton::Left), hit.x + 1, hit.y),
                        &flags,
                        0,
                    );
                }
                assert_eq!(app.focus, PaneId::Files);
            }
        }
    }

    #[test]
    fn ide_stacked_requires_body_height_twelve() {
        let state = PanelState::default();
        for (h, expected) in [
            (14, LayoutMode::Single),
            (16, LayoutMode::Single),
            (17, LayoutMode::Stacked),
            (18, LayoutMode::Stacked),
        ] {
            let layout = layout_areas(Rect::new(0, 0, 60, h), PaneId::Workspace, state).unwrap();
            assert_eq!(layout.mode, expected, "60x{h}");
        }
    }

    #[test]
    fn ide_fallback_ignores_retained_collapse_stub_buttons_and_preserves_zoom() {
        let (flags, mut app) = ide_flags_app("ide-fallback-retained", &[("a.txt", "a")]);
        let _ = draw_at(&mut app, 100, 30);
        app.panel.set_collapsed(PaneId::Workspace, true);
        app.panel.zoomed = Some(PaneId::Main);
        let _ = draw_at(&mut app, 70, 20);
        assert!(
            app.pane_hits.is_empty(),
            "fallback must not register pane controls: {:?}",
            app.pane_hits
        );
        let text = buffer_text(&draw_at(&mut app, 70, 20));
        assert!(!text.contains("collapsed"), "{text}");
        app.focus_pane(PaneId::Workspace);
        assert_eq!(
            app.selection,
            Selection::Node(NodeKey::new(NodeKind::Target, "alpha"))
        );
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.node_expanded(&NodeKey::new(NodeKind::Target, "alpha")));
        assert!(app.panel.is_collapsed(PaneId::Workspace));
        let _ = handle_key(&mut app, key(KeyCode::Tab), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Tab), &flags, 0);
        app.focus_pane(PaneId::Logs);
        assert_eq!(app.panel.zoomed, Some(PaneId::Main));
        assert!(app.panel.is_collapsed(PaneId::Workspace));
        let _ = draw_at(&mut app, 100, 30);
        assert_eq!(app.last_layout.as_ref().unwrap().mode, LayoutMode::Ide);
        assert_eq!(app.panel.zoomed, Some(PaneId::Main));
        assert!(app.panel.is_collapsed(PaneId::Workspace));
        assert!(app
            .pane_hits
            .iter()
            .any(|hit| hit.control == PaneControl::Collapse));
    }

    #[test]
    fn ide_tiny_help_palette_footer_fallback() {
        let (flags, mut app) = ide_flags_app("ide-tiny-help-palette", &[("a.txt", "a")]);
        let _ = draw_at(&mut app, 40, 10);
        app.open_palette();
        let _ = draw_at(&mut app, 40, 10);
        assert!(app.palette_popup.is_some());
        app.close_palette();
        app.open_help();
        let _ = draw_at(&mut app, 40, 10);
        assert!(app.help_popup.is_some());
        app.close_help();

        for (w, h) in [(20u16, 4u16), (10, 3)] {
            app.open_help();
            let _ = draw_at(&mut app, w, h);
            assert!(app.help_popup.is_none());
            let rows = help_wrapped_rows(w);
            let expected0 = truncate_display_width(&sanitize_terminal_text(&rows[0]), w as usize);
            let text = buffer_text(&draw_at(&mut app, w, h));
            assert!(
                text.contains(&expected0),
                "missing {expected0:?} in:
{text}"
            );
            let _ = handle_key(&mut app, key(KeyCode::Down), &flags, 0);
            assert_eq!(app.help_scroll, 1);
            if rows.len() > 1 {
                let expected1 =
                    truncate_display_width(&sanitize_terminal_text(&rows[1]), w as usize);
                let text = buffer_text(&draw_at(&mut app, w, h));
                assert!(
                    text.contains(&expected1),
                    "missing {expected1:?} in:
{text}"
                );
            }
            let _ = handle_key(&mut app, key(KeyCode::Up), &flags, 0);
            assert_eq!(app.help_scroll, 0);
            let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
            assert!(!app.help_open);
            assert!(app.footer_hits.is_empty());
        }

        app.open_palette();
        type_text(&mut app, &flags, "refresh");
        let _ = draw_at(&mut app, 20, 4);
        assert!(app.palette_popup.is_none());
        let text = buffer_text(&draw_at(&mut app, 20, 4));
        assert!(text.contains("Actions: refresh > R"), "{text}");
        assert!(app.footer_hits.is_empty());
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('u'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        let _ = draw_at(&mut app, 20, 4);
        let text = buffer_text(&draw_at(&mut app, 20, 4));
        assert!(text.contains("Actions: > "), "{text}");
        let second_before = app.palette_selected;
        let _ = handle_key(&mut app, key(KeyCode::Down), &flags, 0);
        let text = buffer_text(&draw_at(&mut app, 20, 4));
        assert_ne!(second_before, app.palette_selected);
        assert!(
            text.contains("Test"),
            "selected action title not shown:
{text}"
        );
        app.palette_query_changed("help".to_string());
        let _ = draw_at(&mut app, 20, 4);
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.help_open);
        assert!(!app.palette_open);
        app.close_help();
        app.open_palette();
        let _ = draw_at(&mut app, 20, 4);
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(!app.palette_open);
    }

    #[test]
    fn ide_fallback_footer_token_priority_keeps_files_back_hint() {
        let (flags, mut app) = ide_flags_app("ide-fallback-footer", &[("a.txt", "a")]);
        for (w, h) in [(80u16, 24u16), (60, 14)] {
            app.focus_pane(PaneId::Workspace);
            let _ = draw_at(&mut app, w, h);
            let hints = row_text(&draw_at(&mut app, w, h), h - 1);
            let positions: Vec<usize> = ["Tab", "Files", "Acts", "?", "q"]
                .iter()
                .map(|token| {
                    hints
                        .find(token)
                        .unwrap_or_else(|| panic!("missing {token} in {hints:?}"))
                })
                .collect();
            assert!(
                positions.windows(2).all(|pair| pair[0] < pair[1]),
                "{hints:?}"
            );
            app.focus_pane(PaneId::Files);
            let _ = draw_at(&mut app, w, h);
            let hints = row_text(&draw_at(&mut app, w, h), h - 1);
            assert!(hints.contains("Back"), "{hints:?}");
            assert!(
                !hints.contains("Files"),
                "Back replaces Files while focused: {hints:?}"
            );
        }
        app.focus_pane(PaneId::Workspace);
        let terminal = draw_at(&mut app, 20, 4);
        let hints = row_text(&terminal, 3);
        let tab = hints.find("Tab").expect("Tab");
        let files = hints.find("Files").expect("Files");
        let acts = hints.find("Acts").expect("Acts");
        assert!(tab < files && files < acts, "{hints:?}");
        assert!(!hints.contains("? help"), "{hints:?}");
        let _ = flags;
    }

    fn open_dirty_unsaved_for_test(app: &mut App, flags: &Flags, rel: &str) {
        let _ = handle_key(
            app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            flags,
            0,
        );
        ide_focus_file(app, rel);
        let _ = handle_key(app, key(KeyCode::Enter), flags, 0);
        let _ = handle_key(app, key(KeyCode::Char('e')), flags, 0);
        let _ = handle_key(app, key(KeyCode::Char('!')), flags, 0);
        assert!(app.edit_dirty());
        let _ = handle_key(app, key(KeyCode::Esc), flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Unsaved { .. })));
    }

    #[test]
    fn ide_new_file_prompt_duplicate_and_check_errors_stay_open_and_clear() {
        let (flags, mut app) = ide_flags_app(
            "modal-newfile-errors",
            &[("existing.txt", "x"), ("dir", "d")],
        );
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        app.focus_pane(PaneId::Files);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(&mut app, key(KeyCode::Char('n')), &flags, 0);
        assert!(matches!(app.file_prompt, Some(FilePrompt::NewFile { .. })));
        ide_type_prompt(&mut app, &flags, "bad/name");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert_eq!(app.modal_error.as_deref(), Some("invalid file name"));
        assert!(app.file_prompt.is_some());
        assert!(app.edit.is_none());
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("error:"), "{text}");
        assert!(text.contains("invalid file name"), "{text}");

        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('u'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(app.modal_error.is_none());
        app.prompt_input.clear();
        ide_type_prompt(&mut app, &flags, ".git");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert_eq!(
            app.modal_error.as_deref(),
            Some("protected state directory is read-only")
        );
        assert!(app.file_prompt.is_some());
        assert!(app.edit.is_none());
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('u'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        ide_type_prompt(&mut app, &flags, "existing.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert_eq!(app.modal_error.as_deref(), Some("file already exists"));
        assert!(matches!(app.file_prompt, Some(FilePrompt::NewFile { .. })));
        assert!(app.edit.is_none());
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("error: file already exists"), "{text}");

        for (w, h) in [(20u16, 4u16), (10, 3)] {
            let text = buffer_text(&draw_at(&mut app, w, h));
            assert!(text.contains("error:"), "missing error at {w}x{h}:\n{text}");
        }
        let _ = handle_key(&mut app, key(KeyCode::Char('x')), &flags, 0);
        assert!(app.modal_error.is_none());
        assert!(app.file_prompt.is_some());
        assert_eq!(app.prompt_input, "existing.txtx");
        let _ = handle_key(&mut app, key(KeyCode::Backspace), &flags, 0);
        assert!(app.modal_error.is_none());
        assert_eq!(app.prompt_input, "existing.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert_eq!(app.modal_error.as_deref(), Some("file already exists"));
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('u'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(app.modal_error.is_none());
        assert!(app.prompt_input.is_empty());
        assert!(app.file_prompt.is_some());
        ide_type_prompt(&mut app, &flags, "fresh.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.file_prompt.is_none());
        assert!(app.modal_error.is_none());
        assert!(app.edit.as_ref().is_some_and(|edit| edit.new_file));
        assert_eq!(
            app.edit.as_ref().unwrap().current_rel().as_deref(),
            Some("fresh.txt")
        );
        assert!(!root.join("fresh.txt").exists());

        app.edit = None;
        app.file_prompt = Some(FilePrompt::NewFile {
            parent: "existing.txt".into(),
        });
        app.prompt_input.clear();
        app.modal_error = None;
        let _ = handle_key(&mut app, key(KeyCode::Char('c')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('h')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('i')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('l')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('d')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(
            app.modal_error
                .as_deref()
                .is_some_and(|err| err.starts_with("cannot check file:")),
            "{:?}",
            app.modal_error
        );
        assert!(app.file_prompt.is_some());
        assert!(app.edit.is_none());

        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.file_prompt.is_none());
        assert!(app.modal_error.is_none());

        app.modal_error = Some("stale".into());
        app.open_delete_confirm("existing.txt");
        assert!(app.modal_error.is_none());
        assert!(matches!(app.confirm, Some(ConfirmKind::Delete { .. })));
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);

        ide_focus_file(&mut app, "existing.txt");
        let _ = handle_key(&mut app, key(KeyCode::Char('N')), &flags, 0);
        ide_type_prompt(&mut app, &flags, "dir");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.modal_error.is_some());
        assert!(matches!(
            app.file_prompt,
            Some(FilePrompt::NewFolder { .. })
        ));
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("error:"), "{text}");
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.modal_error.is_none());
        assert!(app.file_prompt.is_none());

        ide_focus_file(&mut app, "existing.txt");
        let _ = handle_key(&mut app, key(KeyCode::F(2)), &flags, 0);
        ide_type_prompt(&mut app, &flags, "dir");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.modal_error.is_some());
        assert!(matches!(app.file_prompt, Some(FilePrompt::Rename { .. })));
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("error:"), "{text}");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('c'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(app.file_prompt.is_none());
        assert!(app.modal_error.is_none());
    }

    #[test]
    fn ide_new_file_draft_exclusive_save_race_remains_guard() {
        let (flags, mut app) = ide_flags_app("modal-newfile-race", &[("a.txt", "a")]);
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        app.focus_pane(PaneId::Files);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(&mut app, key(KeyCode::Char('n')), &flags, 0);
        ide_type_prompt(&mut app, &flags, "race.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.edit.as_ref().is_some_and(|edit| edit.new_file));
        for ch in "mine".chars() {
            let _ = handle_key(&mut app, key(KeyCode::Char(ch)), &flags, 0);
        }
        std::fs::write(root.join("race.txt"), "external").unwrap();
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('s'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(app.edit.is_some());
        assert!(app.edit_dirty());
        assert_eq!(
            std::fs::read_to_string(root.join("race.txt")).unwrap(),
            "external"
        );
        assert!(!app.status.is_empty());
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('d')), &flags, 0);
        assert!(app.edit.is_none());

        app.focus_pane(PaneId::Files);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(&mut app, key(KeyCode::Char('n')), &flags, 0);
        ide_type_prompt(&mut app, &flags, "second.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        for ch in "hi".chars() {
            let _ = handle_key(&mut app, key(KeyCode::Char(ch)), &flags, 0);
        }
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('s'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(!app.edit.as_ref().unwrap().new_file);
        assert_eq!(
            std::fs::read_to_string(root.join("second.txt")).unwrap(),
            "hi"
        );
        let _ = handle_key(&mut app, key(KeyCode::End), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('!')), &flags, 0);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('s'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert_eq!(
            std::fs::read_to_string(root.join("second.txt")).unwrap(),
            "hi!"
        );
    }

    #[test]
    fn ide_unsaved_modal_adaptive_widths_buttons_and_hit_reset() {
        for (area_w, full, compact, rects) in [
            (39u16, true, false, true),
            (38, false, true, true),
            (31, false, true, true),
            (30, false, false, false),
        ] {
            let (flags, mut app) = ide_flags_app("modal-unsaved-widths", &[("a.txt", "a")]);
            let root = ide_root(&flags);
            open_dirty_unsaved_for_test(&mut app, &flags, "a.txt");
            let text = buffer_text(&draw_at(&mut app, area_w, 20));
            if full {
                assert!(
                    text.contains("[ Save ]  [ Discard ]  [ Cancel ]"),
                    "width {area_w}:\n{text}"
                );
            }
            if compact {
                assert!(
                    text.contains("[Save] [Discard] [Cancel]"),
                    "width {area_w}:\n{text}"
                );
            }
            if !full && !compact {
                assert!(!text.contains("[Save]"), "width {area_w}:\n{text}");
                assert!(!text.contains("[ Save ]"), "width {area_w}:\n{text}");
                assert!(text.contains("s/Enter save"), "width {area_w}:\n{text}");
            }
            assert_eq!(app.confirm_save_hit.is_some(), rects, "width {area_w}");
            assert_eq!(app.confirm_discard_hit.is_some(), rects, "width {area_w}");
            assert_eq!(app.confirm_cancel_hit.is_some(), rects, "width {area_w}");
            assert!(app.confirm_ok_hit.is_none(), "width {area_w}");
            if rects {
                let save = app.confirm_save_hit.unwrap();
                let discard = app.confirm_discard_hit.unwrap();
                let cancel = app.confirm_cancel_hit.unwrap();
                assert!(save.x + save.width < discard.x);
                assert!(discard.x + discard.width < cancel.x);
            }
            let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
            let _ = draw_at(&mut app, 100, 30);
            assert!(app.confirm_save_hit.is_none());
            assert!(app.confirm_discard_hit.is_none());
            assert!(app.confirm_cancel_hit.is_none());
            assert!(app.confirm_ok_hit.is_none());
            let _ = root;
        }

        let (flags, mut app) = ide_flags_app("modal-delete-buttons", &[("a.txt", "a")]);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Delete), &flags, 0);
        let text = buffer_text(&draw_at(&mut app, 29, 20));
        assert!(text.contains("[ Cancel ]  [ Confirm ]"), "{text}");
        assert!(app.confirm_cancel_hit.is_some());
        assert!(app.confirm_ok_hit.is_some());
        assert!(app.confirm_save_hit.is_none());
        assert!(app.confirm_discard_hit.is_none());
        let text = buffer_text(&draw_at(&mut app, 28, 20));
        assert!(!text.contains("[ Confirm ]"), "{text}");
        assert!(app.confirm_cancel_hit.is_none());
        assert!(app.confirm_ok_hit.is_none());
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);

        app.focus_pane(PaneId::Workspace);
        let _ = app.dispatch_action("target.clean", &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Clean { .. })));
        let text = buffer_text(&draw_at(&mut app, 29, 20));
        assert!(text.contains("[ Cancel ]  [ Confirm ]"), "{text}");
        assert!(app.confirm_save_hit.is_none());
        assert!(app.confirm_discard_hit.is_none());
        assert!(app.confirm_cancel_hit.is_some());
        assert!(app.confirm_ok_hit.is_some());
        let text = buffer_text(&draw_at(&mut app, 28, 20));
        assert!(!text.contains("[ Confirm ]"), "{text}");
        assert!(app.confirm_cancel_hit.is_none());
        assert!(app.confirm_ok_hit.is_none());
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);

        // Mouse save/discard/cancel actions on separate fresh modals.
        let (flags, mut app) = ide_flags_app("modal-mouse-save", &[("a.txt", "a")]);
        let root = ide_root(&flags);
        open_dirty_unsaved_for_test(&mut app, &flags, "a.txt");
        let _ = draw_at(&mut app, 100, 30);
        let save = app.confirm_save_hit.unwrap();
        handle_mouse_at(
            &mut app,
            mouse_event(MouseEventKind::Down(MouseButton::Left), save.x + 1, save.y),
            &flags,
            0,
        );
        assert!(app.confirm.is_none());
        assert!(app.edit.is_none());
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "!a");

        let (flags, mut app) = ide_flags_app("modal-mouse-discard", &[("a.txt", "a")]);
        let root = ide_root(&flags);
        open_dirty_unsaved_for_test(&mut app, &flags, "a.txt");
        let _ = draw_at(&mut app, 100, 30);
        let discard = app.confirm_discard_hit.unwrap();
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                discard.x + 1,
                discard.y,
            ),
            &flags,
            0,
        );
        assert!(app.confirm.is_none());
        assert!(app.edit.is_none());
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "a");

        let (flags, mut app) = ide_flags_app("modal-mouse-cancel", &[("a.txt", "a")]);
        open_dirty_unsaved_for_test(&mut app, &flags, "a.txt");
        let _ = draw_at(&mut app, 100, 30);
        let stale_save = app.confirm_save_hit.unwrap();
        let cancel = app.confirm_cancel_hit.unwrap();
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                cancel.x + 1,
                cancel.y,
            ),
            &flags,
            0,
        );
        assert!(app.confirm.is_none());
        assert!(app.edit.is_some());
        assert!(app.edit_dirty());
        let _ = draw_at(&mut app, 100, 30);
        assert!(app.confirm_save_hit.is_none());
        app.open_delete_confirm("a.txt");
        assert!(matches!(app.confirm, Some(ConfirmKind::Delete { .. })));
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                stale_save.x + 1,
                stale_save.y,
            ),
            &flags,
            0,
        );
        assert!(matches!(app.confirm, Some(ConfirmKind::Delete { .. })));
        assert!(app.edit.is_some());
    }

    #[test]
    fn ide_modal_error_rows_priority_and_clear_lifecycle() {
        let (flags, mut app) = ide_flags_app("modal-error-priority", &[("a.txt", "orig")]);
        let root = ide_root(&flags);
        open_dirty_unsaved_for_test(&mut app, &flags, "a.txt");
        std::fs::write(root.join("a.txt"), "external").unwrap();
        let _ = handle_key(&mut app, key(KeyCode::Char('s')), &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Unsaved { .. })));
        assert!(app.modal_error.is_some());
        assert!(app.edit_dirty());
        let _ = draw_at(&mut app, 100, 30);
        let text = buffer_text(&draw_at(&mut app, 60, 5));
        assert!(text.contains("error:"), "{text}");
        assert!(!text.contains("unsaved changes:"), "{text}");
        assert!(!text.contains("[ Save ]"), "{text}");
        let text = buffer_text(&draw_at(&mut app, 60, 6));
        assert!(text.contains("error:"), "{text}");
        assert!(text.contains("[ Save ]  [ Discard ]  [ Cancel ]"), "{text}");
        assert!(!text.contains("unsaved changes:"), "{text}");
        let text = buffer_text(&draw_at(&mut app, 60, 7));
        assert!(text.contains("error:"), "{text}");
        assert!(text.contains("[ Save ]  [ Discard ]  [ Cancel ]"), "{text}");
        assert!(
            text.contains("unsaved changes: s/Enter save, d discard, Esc cancel"),
            "{text}"
        );
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.confirm.is_none());
        assert!(app.modal_error.is_none());

        let (flags, mut app) = ide_flags_app("modal-error-clear", &[("a.txt", "a")]);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        app.focus_pane(PaneId::Files);
        let _ = draw_at(&mut app, 100, 30);
        app.modal_error = Some("stale".into());
        let _ = handle_key(&mut app, key(KeyCode::Char('n')), &flags, 0);
        assert!(app.modal_error.is_none());
        ide_type_prompt(&mut app, &flags, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert_eq!(app.modal_error.as_deref(), Some("file already exists"));
        let _ = handle_key(&mut app, key(KeyCode::Char('z')), &flags, 0);
        assert!(app.modal_error.is_none());
        assert_eq!(app.prompt_input, "a.txtz");
        let _ = handle_key(&mut app, key(KeyCode::Backspace), &flags, 0);
        assert!(app.modal_error.is_none());
        assert_eq!(app.prompt_input, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert_eq!(app.modal_error.as_deref(), Some("file already exists"));
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('u'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(app.modal_error.is_none());
        assert!(app.prompt_input.is_empty());
        ide_type_prompt(&mut app, &flags, "fresh.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.file_prompt.is_none());
        assert!(app.modal_error.is_none());
        app.edit = None;

        app.modal_error = Some("stale".into());
        app.open_delete_confirm("a.txt");
        assert!(app.modal_error.is_none());
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.modal_error.is_none());

        let (flags, mut app) = ide_flags_app("modal-error-running", &[("a.txt", "a")]);
        open_dirty_unsaved_for_test(&mut app, &flags, "a.txt");
        app.modal_error = Some("save failed".into());
        let (tx, rx) = mpsc::sync_channel::<UiEvent>(1);
        let _ = tx;
        app.running = Some(RunningJob {
            verb: "build",
            selector: "target:alpha".into(),
            node_key: Some(NodeKey::new(NodeKind::Target, "alpha")),
            rx: Some(rx),
            cancel: CancelState::default(),
            retry_signal: None,
            handle: None,
        });
        assert_eq!(
            handle_key(
                &mut app,
                key_event(KeyCode::Char('c'), KeyModifiers::CONTROL),
                &flags,
                0
            ),
            KeyOutcome::Continue
        );
        assert!(matches!(app.confirm, Some(ConfirmKind::Unsaved { .. })));
        assert_eq!(app.modal_error.as_deref(), Some("save failed"));
        assert!(app.status.starts_with("cancelling"));
        app.running = None;
    }

    #[test]
    fn ide_unsaved_modal_keys_visible_error_and_footer_hints() {
        let (flags, mut app) = ide_flags_app("modal-unsaved-keys", &[("a.txt", "a")]);
        let root = ide_root(&flags);
        open_dirty_unsaved_for_test(&mut app, &flags, "a.txt");
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(
            text.contains("unsaved changes: s/Enter save, d discard, Esc cancel"),
            "{text}"
        );
        assert!(text.contains("s/Enter save"), "{text}");
        assert!(text.contains("d discard"), "{text}");
        assert!(text.contains("Esc cancel"), "{text}");
        assert!(text.contains("[ Save ]  [ Discard ]  [ Cancel ]"), "{text}");
        let _ = handle_key(&mut app, key(KeyCode::Char('y')), &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Unsaved { .. })));
        let _ = handle_key(&mut app, key(KeyCode::Char('N')), &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Unsaved { .. })));
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "a");
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.confirm.is_none());
        assert!(app.modal_error.is_none());
        assert!(app.edit.is_some());
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Unsaved { .. })));
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('c'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(app.confirm.is_none());
        assert!(app.edit.is_some());
        assert!(app.modal_error.is_none());

        let (flags, mut app) = ide_flags_app("modal-unsaved-save-error", &[("a.txt", "orig")]);
        let root = ide_root(&flags);
        open_dirty_unsaved_for_test(&mut app, &flags, "a.txt");
        std::fs::write(root.join("a.txt"), "external").unwrap();
        let _ = handle_key(&mut app, key(KeyCode::Char('s')), &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Unsaved { .. })));
        assert!(app.edit_dirty());
        assert!(app.modal_error.is_some());
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("error:"), "{text}");
        assert_eq!(
            std::fs::read_to_string(root.join("a.txt")).unwrap(),
            "external"
        );
        let _ = handle_key(&mut app, key(KeyCode::Char('d')), &flags, 0);
        assert!(app.confirm.is_none());
        assert!(app.modal_error.is_none());
        assert!(app.edit.is_none());

        let (flags, mut app) = ide_flags_app("modal-unsaved-save-ok", &[("a.txt", "a")]);
        let root = ide_root(&flags);
        open_dirty_unsaved_for_test(&mut app, &flags, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Char('s')), &flags, 0);
        assert!(app.confirm.is_none());
        assert!(app.modal_error.is_none());
        assert!(app.edit.is_none());
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "!a");

        let (flags, mut app) = ide_flags_app("modal-unsaved-enter-ok", &[("a.txt", "a")]);
        let root = ide_root(&flags);
        open_dirty_unsaved_for_test(&mut app, &flags, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.confirm.is_none());
        assert!(app.edit.is_none());
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "!a");
    }

    #[test]
    fn ide_modal_modifier_discipline_and_clean_delete_prompt_wording() {
        let (flags, mut app) = ide_flags_app("modal-modifiers", &[("a.txt", "a")]);
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Delete), &flags, 0);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(
            text.contains("delete a.txt? Y/Enter confirm, N/Esc cancel"),
            "{text}"
        );
        for (code, mods) in [
            (KeyCode::Char('y'), KeyModifiers::CONTROL),
            (KeyCode::Enter, KeyModifiers::CONTROL),
            (KeyCode::Char('s'), KeyModifiers::CONTROL),
            (KeyCode::Char('d'), KeyModifiers::CONTROL),
            (KeyCode::Char('y'), KeyModifiers::ALT),
            (KeyCode::Char('n'), KeyModifiers::CONTROL),
        ] {
            assert_eq!(
                handle_key(&mut app, key_event(code, mods), &flags, 0),
                KeyOutcome::Continue
            );
            assert!(matches!(app.confirm, Some(ConfirmKind::Delete { .. })));
            assert!(root.join("a.txt").exists());
        }
        assert_eq!(
            handle_key(
                &mut app,
                key_event(KeyCode::Char('z'), KeyModifiers::CONTROL),
                &flags,
                0
            ),
            KeyOutcome::Continue
        );
        assert!(matches!(app.confirm, Some(ConfirmKind::Delete { .. })));
        let _ = handle_key(&mut app, key(KeyCode::Char('n')), &flags, 0);
        assert!(app.confirm.is_none());
        let _ = handle_key(&mut app, key(KeyCode::Delete), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('Y')), &flags, 0);
        assert!(app.confirm.is_none());
        assert!(!root.join("a.txt").exists());

        app.focus_pane(PaneId::Workspace);
        let _ = app.set_selection(
            Selection::Node(NodeKey::new(NodeKind::Target, "alpha")),
            &flags,
        );
        let _ = handle_key(&mut app, key(KeyCode::Char('c')), &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Clean { .. })));
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(
            text.contains("Clean target:alpha? Y/Enter confirm, N/Esc cancel"),
            "{text}"
        );
        for (code, mods) in [
            (KeyCode::Char('y'), KeyModifiers::CONTROL),
            (KeyCode::Enter, KeyModifiers::CONTROL),
            (KeyCode::Char('y'), KeyModifiers::ALT),
        ] {
            assert_eq!(
                handle_key(&mut app, key_event(code, mods), &flags, 0),
                KeyOutcome::Continue
            );
            assert!(matches!(app.confirm, Some(ConfirmKind::Clean { .. })));
            assert!(app.running.is_none());
        }
        assert_eq!(
            handle_key(
                &mut app,
                key_event(KeyCode::Char('z'), KeyModifiers::CONTROL),
                &flags,
                0
            ),
            KeyOutcome::Continue
        );
        assert!(matches!(app.confirm, Some(ConfirmKind::Clean { .. })));
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.running.is_some());
        drain_running(&mut app);

        app.focus_pane(PaneId::Files);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(&mut app, key(KeyCode::Char('n')), &flags, 0);
        assert!(matches!(app.file_prompt, Some(FilePrompt::NewFile { .. })));
        ide_type_prompt(&mut app, &flags, "abc");
        assert_eq!(app.prompt_input, "abc");
        for (code, mods) in [
            (KeyCode::Char('a'), KeyModifiers::CONTROL),
            (KeyCode::Char('x'), KeyModifiers::ALT),
            (KeyCode::Char('b'), KeyModifiers::ALT),
            (KeyCode::Char('z'), KeyModifiers::CONTROL),
        ] {
            assert_eq!(
                handle_key(&mut app, key_event(code, mods), &flags, 0),
                KeyOutcome::Continue
            );
            assert!(app.file_prompt.is_some());
            assert_eq!(app.prompt_input, "abc");
        }
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('u'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(app.prompt_input.is_empty());
        assert!(app.file_prompt.is_some());
        ide_type_prompt(&mut app, &flags, "abc");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('c'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(app.file_prompt.is_none());
        assert!(app.modal_error.is_none());
    }

    #[test]
    fn debug_env_hook_gate_is_disabled_when_not_debug() {
        assert!(!debug_hook_enabled_with(
            "POLYORCH_TUI_TEST_X",
            false,
            |_| true
        ));
        assert!(debug_hook_enabled_with("POLYORCH_TUI_TEST_X", true, |_| {
            true
        }));
        assert!(!debug_hook_enabled_with(
            "POLYORCH_TUI_TEST_X",
            true,
            |_| false
        ));
    }

    #[test]
    fn force_cancel_drops_receiver_before_join_without_deadlock() {
        let flags = workspace_flags("force-cancel-order", "");
        let mut app = App::from_queries(
            &flags,
            &list_json(&["alpha"], &[]),
            Ok(graph_json(&[("target", "alpha", &[])], &[])),
        );
        let (tx, rx) = mpsc::sync_channel::<UiEvent>(1);
        let receiver_dropped = std::sync::Arc::new(AtomicBool::new(false));
        let dropped_clone = std::sync::Arc::clone(&receiver_dropped);
        let handle = std::thread::spawn(move || {
            let mut index = 0usize;
            loop {
                match tx.send(UiEvent::Line(format!("line-{index}"))) {
                    Ok(()) => {
                        index += 1;
                        if index > 100_000 {
                            break;
                        }
                    }
                    Err(_) => {
                        dropped_clone.store(true, Ordering::SeqCst);
                        break;
                    }
                }
            }
        });
        let mut cancel = CancelState::default();
        cancel.request(0, false);
        app.running = Some(RunningJob {
            verb: "build",
            selector: "target:alpha".into(),
            node_key: Some(NodeKey::new(NodeKind::Target, "alpha")),
            rx: Some(rx),
            cancel,
            retry_signal: None,
            handle: Some(handle),
        });
        let started = Instant::now();
        let code = service_running(&mut app, 6000);
        assert_eq!(code, Some(1));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "force cancel hung: {:?}",
            started.elapsed()
        );
        assert!(receiver_dropped.load(Ordering::SeqCst));
        assert!(app.status.contains("force killing"), "{}", app.status);
        assert!(app.running.is_none());
    }

    #[test]
    fn ide_execution_disabled_gate_blocks_all_start_paths_and_cancel_rules() {
        let (flags, mut app) = ide_flags_app("exec-disabled", &[("a.txt", "a")]);
        app.disabled = Some("CI");
        app.focus_pane(PaneId::Workspace);
        let alpha = NodeKey::new(NodeKind::Target, "alpha");
        app.set_selection(Selection::Node(alpha.clone()), &flags);
        assert_eq!(
            app.palette_action_enabled("target.build"),
            Err("CI".to_string())
        );
        let expected = "action disabled: CI";

        app.open_palette();
        type_text(&mut app, &flags, "build");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert_eq!(app.status, expected);
        assert!(app.running.is_none());
        app.close_palette();

        app.status.clear();
        let _ = handle_key(&mut app, key(KeyCode::Char('b')), &flags, 0);
        assert_eq!(app.status, expected);
        assert!(app.running.is_none());

        app.status.clear();
        let _ = app.dispatch_action("task.run", &flags, 0);
        assert_eq!(app.status, expected);
        assert!(app.running.is_none());

        app.status.clear();
        let _ = app.execute_pending(PendingAction::ExecutionStart("build"), &flags, 0);
        assert_eq!(app.status, expected);
        assert!(app.running.is_none());

        app.status.clear();
        app.start_execution("build", &flags);
        assert_eq!(app.status, expected);
        assert!(app.running.is_none());

        app.status.clear();
        app.confirm = Some(ConfirmKind::Clean {
            target: Selection::Node(alpha.clone()),
        });
        let _ = app.confirm_accept(&flags, 0);
        assert_eq!(app.status, expected);
        assert!(app.confirm.is_none());
        assert!(app.running.is_none());

        app.status.clear();
        let _ = app.dispatch_action("target.clean", &flags, 0);
        assert_eq!(app.status, expected);
        assert!(app.confirm.is_none());
        assert!(app.running.is_none());

        let (edit_flags, mut dirty) = ide_flags_app("exec-disabled-dirty", &[("a.txt", "a")]);
        let _ = handle_key(
            &mut dirty,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &edit_flags,
            0,
        );
        ide_focus_file(&mut dirty, "a.txt");
        let _ = handle_key(&mut dirty, key(KeyCode::Enter), &edit_flags, 0);
        let _ = handle_key(&mut dirty, key(KeyCode::Char('e')), &edit_flags, 0);
        let _ = handle_key(&mut dirty, key(KeyCode::Char('!')), &edit_flags, 0);
        assert!(dirty.edit_dirty());
        dirty.disabled = Some("CI");
        dirty.confirm = None;
        dirty.status.clear();
        let _ = dirty.request_execution("build", &edit_flags, 0);
        assert_eq!(dirty.status, expected);
        assert!(dirty.confirm.is_none());
        assert!(dirty.running.is_none());

        let (tx, rx) = mpsc::sync_channel::<UiEvent>(1);
        let _ = tx;
        app.running = Some(RunningJob {
            verb: "build",
            selector: "target:alpha".into(),
            node_key: Some(alpha),
            rx: Some(rx),
            cancel: CancelState::default(),
            retry_signal: None,
            handle: None,
        });
        assert_eq!(app.palette_action_enabled("execution.cancel"), Ok(()));
        app.status.clear();
        let _ = handle_key(&mut app, key(KeyCode::Char('x')), &flags, 0);
        assert!(app.status.starts_with("cancelling"), "{}", app.status);
        assert!(app.running.as_ref().unwrap().cancel.pending());
        app.running = None;
    }

    #[test]
    fn ide_clean_save_skips_io_and_reports_no_changes() {
        let (flags, mut app) = ide_flags_app("ide-clean-save", &[("a.txt", "hello")]);
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        let edit = app.edit.as_ref().expect("edit session");
        assert!(!edit.new_file && !edit.is_dirty());
        std::fs::remove_file(root.join("a.txt")).unwrap();
        app.status.clear();
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('s'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert_eq!(app.status, "no changes");
        assert!(!root.join("a.txt").exists());
        assert!(app.edit.is_some());

        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        app.focus_pane(PaneId::Files);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(&mut app, key(KeyCode::Char('n')), &flags, 0);
        ide_type_prompt(&mut app, &flags, "fresh.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.edit.as_ref().is_some_and(|edit| edit.new_file));
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('s'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(root.join("fresh.txt").exists());
        assert!(!app.edit.as_ref().unwrap().new_file);
        assert_eq!(std::fs::read(root.join("fresh.txt")).unwrap(), b"");
    }

    #[test]
    fn ide_edit_exact_width_cursor_visible_and_scrollbar_reserved_wheel_only() {
        let (flags, mut app) = ide_flags_app("ide-exact-width", &[("a.txt", "x")]);
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        let inner = app.last_layout.as_ref().unwrap().inner_pane(PaneId::Main);
        let width = inner.width as usize;
        std::fs::write(root.join("a.txt"), "a".repeat(width)).unwrap();
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        assert!(app.edit.is_some());
        let _ = handle_key(&mut app, key(KeyCode::End), &flags, 0);
        let (cw, cursor, total) = {
            let edit = app.edit.as_ref().unwrap();
            (
                edit_content_width(edit, inner),
                edit_cursor_visual_for(edit, width),
                edit_total_rows(&app.edit, width),
            )
        };
        assert_eq!(cw, (width, false));
        assert_eq!(cursor, (1, 0, 2));
        assert_eq!(total, 2);
        let terminal = draw_at(&mut app, 100, 30);
        let cell = terminal
            .backend()
            .buffer()
            .cell((inner.x, inner.y + 1))
            .unwrap();
        assert!(
            cell.modifier.contains(Modifier::REVERSED),
            "exact-width cursor row not rendered: {cell:?}"
        );
        assert_eq!(main_geometry(&mut app, inner).0, 2);
        app.main_end();
        assert_eq!(app.main_scroll, 0);
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.edit.is_none());

        let long_line = "b".repeat(width);
        let content = vec![long_line.as_str(); 20].join("\n");
        std::fs::write(root.join("a.txt"), content).unwrap();
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        let _ = draw_at(&mut app, 100, 30);
        let (content_width, reserve) = {
            let edit = app.edit.as_ref().unwrap();
            edit_content_width(edit, inner)
        };
        assert_eq!((content_width, reserve), (width - 1, true));
        let total = {
            let edit = app.edit.as_ref().unwrap();
            edit_cursor_visual_for(edit, content_width).2
        };
        assert_eq!(main_geometry(&mut app, inner).0, total);
        let terminal = draw_at(&mut app, 100, 30);
        let last_cell = terminal
            .backend()
            .buffer()
            .cell((inner.x + inner.width - 1, inner.y))
            .unwrap();
        assert!(
            matches!(last_cell.symbol(), "█" | "│"),
            "missing reserved scrollbar column: {:?}",
            last_cell.symbol()
        );
        let before = app.main_scroll;
        handle_mouse_at(
            &mut app,
            mouse_event(MouseEventKind::ScrollDown, inner.x + 1, inner.y + 1),
            &flags,
            0,
        );
        assert!(app.main_scroll > before, "wheel did not scroll edit");
        let scrolled = app.main_scroll;
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                inner.x + inner.width - 1,
                inner.y + 1,
            ),
            &flags,
            0,
        );
        assert!(
            app.scroll_drag.is_none(),
            "edit scrollbar must be wheel-only"
        );
        assert_eq!(app.main_scroll, scrolled);
        app.main_end();
        assert_eq!(app.main_scroll, total.saturating_sub(inner.height as usize));
        let layout = app.last_layout.clone().unwrap();
        apply_scrollbar_top(&mut app, &layout, PaneId::Main, 0);
        assert_eq!(app.main_scroll, 0);
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
    }

    fn set_file_mode(path: &std::path::Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(path).unwrap().permissions();
        perms.set_mode(mode);
        std::fs::set_permissions(path, perms).unwrap();
    }

    #[test]
    fn ide_readonly_markers_precedence_and_early_disabled_errors() {
        let (flags, mut app) = ide_flags_app(
            "readonly-markers",
            &[
                ("a.txt", "a"),
                ("run.sh", "r"),
                ("ro.txt", "ro"),
                ("dir/x", "x"),
                (".git/HEAD", "ref"),
            ],
        );
        let root = ide_root(&flags);
        set_file_mode(&root.join("run.sh"), 0o755);
        set_file_mode(&root.join("ro.txt"), 0o444);
        std::os::unix::fs::symlink("a.txt", root.join("link")).unwrap();
        let fifo = root.join("pipe");
        let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        app.refresh_files();
        let _ = draw_at(&mut app, 100, 30);
        app.focus_pane(PaneId::Files);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("ro.txt [ro]"), "{text}");
        assert!(text.contains(".git [ro]"), "{text}");
        assert!(text.contains("a.txt"), "{text}");
        assert!(!text.contains("a.txt [ro]"), "{text}");

        ide_focus_file(&mut app, "a.txt");
        let _ = app.dispatch_action("files.edit", &flags, 0);
        assert_eq!(app.status, "action disabled: editing is off (Ctrl-E)");
        app.main_view = MainView::File("a.txt".into());
        let _ = app.dispatch_action("main.edit", &flags, 0);
        assert_eq!(app.status, "action disabled: editing is off (Ctrl-E)");

        app.edit_lock = Some("dry-run");
        app.edit_enabled = true;
        ide_focus_file(&mut app, "a.txt");
        let _ = app.dispatch_action("files.edit", &flags, 0);
        assert_eq!(app.status, "action disabled: editing disabled in this mode");
        app.main_view = MainView::File(".git/HEAD".into());
        let _ = app.dispatch_action("main.edit", &flags, 0);
        assert_eq!(app.status, "action disabled: editing disabled in this mode");
        app.edit_lock = None;
        app.edit_enabled = false;

        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(app.edit_enabled);
        app.files
            .as_mut()
            .unwrap()
            .set_expanded(".git", true)
            .unwrap();
        ide_focus_file(&mut app, ".git/HEAD");
        let _ = app.dispatch_action("files.edit", &flags, 0);
        assert_eq!(
            app.status,
            "action disabled: protected state directory is read-only"
        );
        app.main_view = MainView::File(".git/HEAD".into());
        let _ = app.dispatch_action("main.edit", &flags, 0);
        assert_eq!(
            app.status,
            "action disabled: protected state directory is read-only"
        );

        ide_focus_file(&mut app, "ro.txt");
        let _ = app.dispatch_action("files.edit", &flags, 0);
        assert_eq!(app.status, "action disabled: file is read-only");
        app.main_view = MainView::File("ro.txt".into());
        let _ = app.dispatch_action("main.edit", &flags, 0);
        assert_eq!(app.status, "action disabled: file is read-only");

        ide_focus_file(&mut app, "a.txt");
        assert_eq!(app.palette_action_enabled("files.edit"), Ok(()));
        app.main_view = MainView::File("a.txt".into());
        assert_eq!(app.palette_action_enabled("main.edit"), Ok(()));
        ide_focus_file(&mut app, "run.sh");
        assert_eq!(app.palette_action_enabled("files.edit"), Ok(()));
        app.main_view = MainView::File("run.sh".into());
        assert_eq!(app.palette_action_enabled("main.edit"), Ok(()));

        app.main_view = MainView::File("missing.txt".into());
        let _ = app.dispatch_action("main.edit", &flags, 0);
        assert!(
            app.status
                .starts_with("action disabled: cannot check file:"),
            "{}",
            app.status
        );
        app.main_view = MainView::File("link".into());
        let _ = app.dispatch_action("main.edit", &flags, 0);
        assert_eq!(app.status, "action disabled: file is not a regular file");
        app.main_view = MainView::File("dir".into());
        let _ = app.dispatch_action("main.edit", &flags, 0);
        assert_eq!(app.status, "action disabled: file is not a regular file");
        ide_focus_file(&mut app, "link");
        let _ = app.dispatch_action("files.edit", &flags, 0);
        assert_eq!(app.status, "action disabled: file is not a regular file");
        ide_focus_file(&mut app, "pipe");
        let _ = app.dispatch_action("files.edit", &flags, 0);
        assert_eq!(app.status, "action disabled: file is not a regular file");
        ide_focus_file(&mut app, "dir");
        let _ = app.dispatch_action("files.edit", &flags, 0);
        assert_eq!(app.status, "action disabled: cannot edit a directory");
    }

    #[test]
    fn ide_f2_delete_match_palette_gates_for_protected_and_readonly() {
        let (flags, mut app) = ide_flags_app(
            "f2-delete-gates",
            &[("a.txt", "a"), ("ro.txt", "ro"), (".git/HEAD", "ref")],
        );
        let root = ide_root(&flags);
        set_file_mode(&root.join("ro.txt"), 0o444);
        std::os::unix::fs::symlink("a.txt", root.join("link")).unwrap();
        let fifo = root.join("pipe");
        let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        app.refresh_files();
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        app.focus_pane(PaneId::Files);
        app.files
            .as_mut()
            .unwrap()
            .set_expanded(".git", true)
            .unwrap();
        let _ = draw_at(&mut app, 100, 30);

        for (rel, reason) in [
            (".git", "protected state directory is read-only"),
            (".git/HEAD", "protected state directory is read-only"),
            ("link", "file is not a regular file"),
            ("pipe", "file is not a regular file"),
        ] {
            ide_focus_file(&mut app, rel);
            assert_eq!(
                app.palette_action_enabled("files.rename").unwrap_err(),
                reason,
                "{rel}"
            );
            assert_eq!(
                app.palette_action_enabled("files.delete").unwrap_err(),
                reason,
                "{rel}"
            );
            app.file_prompt = None;
            app.confirm = None;
            app.status.clear();
            let _ = handle_key(&mut app, key(KeyCode::F(2)), &flags, 0);
            assert_eq!(app.status, format!("action disabled: {reason}"), "{rel}");
            assert!(app.file_prompt.is_none(), "{rel}");
            app.status.clear();
            let _ = handle_key(&mut app, key(KeyCode::Delete), &flags, 0);
            assert_eq!(app.status, format!("action disabled: {reason}"), "{rel}");
            assert!(app.confirm.is_none(), "{rel}");
        }

        ide_focus_file(&mut app, "ro.txt");
        assert_eq!(app.palette_action_enabled("files.rename"), Ok(()));
        assert_eq!(app.palette_action_enabled("files.delete"), Ok(()));
        let _ = handle_key(&mut app, key(KeyCode::F(2)), &flags, 0);
        assert!(matches!(app.file_prompt, Some(FilePrompt::Rename { .. })));
        ide_type_prompt(&mut app, &flags, "ro2.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(root.join("ro2.txt").exists());
        assert!(!root.join("ro.txt").exists());
        ide_focus_file(&mut app, "ro2.txt");
        let _ = handle_key(&mut app, key(KeyCode::Delete), &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Delete { .. })));
        let _ = handle_key(&mut app, key(KeyCode::Char('y')), &flags, 0);
        assert!(!root.join("ro2.txt").exists());
    }

    #[test]
    fn ide_outline_click_uses_focus_pane_bookkeeping() {
        let flags = workspace_flags("outline-click-bookkeeping", "");
        let mut app = App::from_queries(
            &flags,
            &list_json(&["alpha", "beta"], &[]),
            Ok(graph_json(
                &[
                    ("target", "alpha", &[]),
                    ("target", "beta", &["target:alpha"]),
                ],
                &[("target:beta", "target:alpha")],
            )),
        );
        app.expanded
            .insert(NodeKey::new(NodeKind::Target, "beta"), true);
        let _ = draw_at(&mut app, 100, 40);
        let layout = app.last_layout.clone().unwrap();
        let inner = layout.inner_pane(PaneId::Workspace);
        let workspace_pane = layout.pane(PaneId::Workspace);
        let reset = |app: &mut App| {
            app.focus = PaneId::Main;
            app.panel.last_sidebar_focus = PaneId::Files;
            app.last_navigator = PaneId::Files;
        };
        let assert_bookkeeping = |app: &App, label: &str| {
            assert_eq!(app.focus, PaneId::Workspace, "{label}");
            assert_eq!(app.panel.last_sidebar_focus, PaneId::Workspace, "{label}");
            assert_eq!(app.last_navigator, PaneId::Workspace, "{label}");
        };
        let row_y = |app: &App, row_index: usize| -> u16 {
            inner.y + (row_index - app.outline_scroll) as u16
        };

        // Background outside the inner area.
        reset(&mut app);
        outline_click(
            &mut app,
            &layout,
            workspace_pane.x,
            workspace_pane.y,
            &flags,
            true,
            0,
        );
        assert_bookkeeping(&app, "background");

        // Blank inner row.
        reset(&mut app);
        let blank_y = inner.y + inner.height - 1;
        outline_click(&mut app, &layout, inner.x + 2, blank_y, &flags, true, 0);
        assert_bookkeeping(&app, "blank row");

        // Section row.
        app.expanded
            .insert(NodeKey::new(NodeKind::Target, "beta"), true);
        let _ = draw_at(&mut app, 100, 40);
        reset(&mut app);
        let rows = app.flatten_rows();
        let section_index = rows
            .iter()
            .position(|row| {
                matches!(
                    row,
                    Row::Section {
                        kind: NodeKind::Target,
                        ..
                    }
                )
            })
            .unwrap();
        let y = row_y(&app, section_index);
        outline_click(&mut app, &layout, inner.x + 2, y, &flags, true, 0);
        assert_eq!(app.selection, Selection::Section(NodeKind::Target));
        assert_bookkeeping(&app, "section");

        // Expander hit on section.
        reset(&mut app);
        outline_click(&mut app, &layout, inner.x, y, &flags, true, 0);
        assert_bookkeeping(&app, "expander");

        // Action group row.
        app.set_section_expanded(NodeKind::Target, true);
        app.expanded
            .insert(NodeKey::new(NodeKind::Target, "beta"), true);
        app.actions_expanded
            .insert(NodeKey::new(NodeKind::Target, "beta"), false);
        let _ = draw_at(&mut app, 100, 40);
        reset(&mut app);
        let rows = app.flatten_rows();
        let group_index = rows
            .iter()
            .position(|row| matches!(row, Row::ActionGroup { target } if target.id == "beta"))
            .unwrap();
        let y = row_y(&app, group_index);
        outline_click(&mut app, &layout, inner.x + 2, y, &flags, true, 0);
        assert!(matches!(app.selection, Selection::ActionGroup { .. }));
        assert_bookkeeping(&app, "action group");

        // Action row.
        app.actions_expanded
            .insert(NodeKey::new(NodeKind::Target, "beta"), true);
        let _ = draw_at(&mut app, 100, 40);
        reset(&mut app);
        let rows = app.flatten_rows();
        let action_index = rows
            .iter()
            .position(|row| {
                matches!(row, Row::Action { target, action_id } if target.id == "beta" && *action_id == "target.build")
            })
            .unwrap();
        let y = row_y(&app, action_index);
        outline_click(&mut app, &layout, inner.x + 2, y, &flags, true, 0);
        assert!(matches!(app.selection, Selection::TargetAction { .. }));
        assert_bookkeeping(&app, "action row");
        drain_running(&mut app);

        // Reference row.
        app.expanded
            .insert(NodeKey::new(NodeKind::Target, "beta"), true);
        app.actions_expanded
            .insert(NodeKey::new(NodeKind::Target, "beta"), true);
        let _ = draw_at(&mut app, 100, 40);
        reset(&mut app);
        let rows = app.flatten_rows();
        let reference_index = rows
            .iter()
            .position(|row| {
                matches!(row, Row::Reference { from, group, .. } if from.id == "beta" && *group == RefGroup::Needs)
            })
            .unwrap();
        let y = row_y(&app, reference_index);
        outline_click(&mut app, &layout, inner.x + 2, y, &flags, true, 0);
        assert_eq!(
            app.selection,
            Selection::Node(NodeKey::new(NodeKind::Target, "alpha"))
        );
        assert_bookkeeping(&app, "reference");

        app.focus_pane(PaneId::Workspace);
        app.focus_pane(PaneId::Main);
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert_eq!(app.focus, PaneId::Workspace);
    }

    #[test]
    fn ide_esc_clears_focused_filter_first_all_panes() {
        let (flags, mut app) = ide_flags_app("esc-filters", &[("a.txt", "a")]);
        let _ = draw_at(&mut app, 100, 30);
        let set_both = |app: &mut App| {
            app.filter_query = "alpha".into();
            app.files_filter_query = "a".into();
            app.filter_active = false;
            app.files_filter_active = false;
        };

        set_both(&mut app);
        app.focus_pane(PaneId::Files);
        app.set_status_info("boom");
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.files_filter_query.is_empty());
        assert_eq!(app.filter_query, "alpha");
        assert_eq!(app.focus, PaneId::Files);
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.files_filter_query.is_empty());
        assert_eq!(app.filter_query, "alpha");
        assert!(app.status.is_empty());

        for pane in [PaneId::Workspace, PaneId::Logs] {
            set_both(&mut app);
            app.focus_pane(pane);
            app.set_status_info("boom");
            let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
            assert!(app.filter_query.is_empty(), "{pane:?}");
            assert_eq!(app.files_filter_query, "a", "{pane:?}");
            let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
            assert_eq!(app.files_filter_query, "a", "{pane:?}");
            assert!(app.status.is_empty(), "{pane:?}");
        }

        set_both(&mut app);
        app.focus_pane(PaneId::Workspace);
        app.focus_pane(PaneId::Main);
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.filter_query.is_empty());
        assert_eq!(app.files_filter_query, "a");
        assert_eq!(app.focus, PaneId::Main);
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert_eq!(app.focus, PaneId::Workspace);
        assert_eq!(app.files_filter_query, "a");
    }

    #[test]
    fn save_status_text_maps_three_outcomes() {
        assert_eq!(
            save_status_text("a.txt", WriteOutcome::Synced),
            "saved a.txt"
        );
        assert_eq!(
            save_status_text("a.txt", WriteOutcome::DurabilityUnsupported),
            "saved a.txt (durability best-effort)"
        );
        assert_eq!(
            save_status_text("a.txt", WriteOutcome::DurabilityUnconfirmed),
            "saved a.txt (durability unconfirmed)"
        );
        assert_eq!(
            save_status_text("a\nb", WriteOutcome::Synced),
            "saved a\\x0ab"
        );

        let (flags, mut app) = ide_flags_app("save-status-ui", &[("a.txt", "a")]);
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('!')), &flags, 0);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('s'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert_eq!(app.status, "saved a.txt");
        assert_eq!(std::fs::read(root.join("a.txt")).unwrap(), b"!a");

        let (flags, mut app) = ide_flags_app("save-status-unsaved", &[("a.txt", "a")]);
        let root = ide_root(&flags);
        open_dirty_unsaved_for_test(&mut app, &flags, "a.txt");
        let outcome = app.confirm_unsaved_save(&flags, 0);
        assert_eq!(outcome, KeyOutcome::Continue);
        assert!(app.confirm.is_none());
        assert!(app.edit.is_none());
        assert_eq!(app.status, "saved a.txt");
        assert_eq!(std::fs::read(root.join("a.txt")).unwrap(), b"!a");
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
            .map(|index| all_actions()[index].id)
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
            .map(|index| all_actions()[index].id)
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
            rx: Some(rx),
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
        app.focus = PaneId::Logs;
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
        app.focus = PaneId::Main;
        let _ = draw_at(&mut app, 100, 30);
        let inner = app.last_layout.as_ref().unwrap().inner_pane(PaneId::Main);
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
        assert_eq!(app.focus, PaneId::Workspace);
        press(&mut app, KeyCode::Char('j'));
        assert_eq!(
            app.detail_scroll, 0,
            "selection change resets details scroll"
        );

        app.focus = PaneId::Main;
        let _ = draw_at(&mut app, 40, 10);
        press(&mut app, KeyCode::End);
        let big_scroll = app.detail_scroll;
        let _ = draw_at(&mut app, 100, 30);
        assert!(app.detail_scroll <= big_scroll);
        let inner = app.last_layout.as_ref().unwrap().inner_pane(PaneId::Main);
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
        app.focus = PaneId::Logs;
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
                pane: PaneId::Workspace,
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
        app.focus = PaneId::Main;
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
                pane: PaneId::Workspace,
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
        expand.toggle_expand_selected(&Flags::default(), 0);
        assert!(expand.scroll_drag.is_none());
    }

    #[test]
    fn wheel_scrolls_hovered_pane_without_focus_change() {
        let mut app = many_needs_app();
        for i in 0..60 {
            app.logs.push(format!("line-{i}"));
        }
        let _ = draw_at(&mut app, 100, 30);
        assert_eq!(app.focus, PaneId::Workspace);
        let layout = app.last_layout.clone().unwrap();
        let events = layout.inner_pane(PaneId::Logs);
        handle_mouse(
            &mut app,
            mouse_event(MouseEventKind::ScrollUp, events.x + 2, events.y + 2),
            &Flags::default(),
        );
        assert!(!app.log_follow);
        assert!(app.log_anchor.is_some());
        assert_eq!(app.focus, PaneId::Workspace);
        let details = layout.inner_pane(PaneId::Main);
        handle_mouse(
            &mut app,
            mouse_event(MouseEventKind::ScrollDown, details.x + 2, details.y + 2),
            &Flags::default(),
        );
        assert!(app.detail_scroll > 0);
        assert_eq!(app.focus, PaneId::Workspace);
        let outline = layout.inner[0];
        let before_selection = app.selection.clone();
        handle_mouse(
            &mut app,
            mouse_event(MouseEventKind::ScrollDown, outline.x + 4, outline.y + 2),
            &Flags::default(),
        );
        assert_ne!(app.selection, before_selection);
        assert_eq!(app.focus, PaneId::Workspace);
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
        let inner = logs_content_inner(layout.inner_pane(PaneId::Logs));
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
            viewport,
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
        app.palette_query_changed("help".to_string());
        app.palette_activate(&Flags::default(), 0);
        assert!(!app.palette_open);
        assert!(app.help_open);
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
                InputMode::Confirm | InputMode::Prompt | InputMode::Edit => {}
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
                rx: Some(rx),
                cancel: CancelState::default(),
                retry_signal: None,
                handle: None,
            });
            match mode {
                InputMode::Normal => {}
                InputMode::Filter => app.open_filter(),
                InputMode::Help => app.open_help(),
                InputMode::Palette => app.open_palette(),
                InputMode::Confirm | InputMode::Prompt | InputMode::Edit => {}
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
        assert_eq!(app.focus, PaneId::Workspace);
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
        app.focus = PaneId::Main;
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
        assert_eq!(app.focus, PaneId::Main, "wheel changed focus");
        let details_inner = layout.inner_pane(PaneId::Main);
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
        assert_eq!(app.focus, PaneId::Main);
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
        assert_eq!(app.focus, PaneId::Workspace);
        assert_eq!(app.filter_query, "a");
        assert!(!app.filter_active);
        assert!(app.scroll_drag.is_none());
    }

    #[test]
    fn action_registry_covers_36_actions_and_derives_target_verbs() {
        let actions = crate::tui_action::all_actions();
        let target_ids = crate::tui_action::target_action_ids();
        assert_eq!(
            target_ids,
            &[
                "target.build",
                "target.test",
                "target.pack",
                "target.run",
                "target.clean",
            ]
        );
        for def in crate::tui_action::TARGET_VERBS {
            let action = crate::tui_action::action_def(def.action_id).expect("target action");
            assert_eq!(action.title, def.title);
            assert_eq!(action.shortcut, Some(def.shortcut));
            assert_eq!(action.footer_label, def.footer_label);
            assert_eq!(
                crate::tui_action::target_action_verb(def.action_id),
                Some(def.verb)
            );
            assert_eq!(
                crate::tui_action::target_unsupported_verb_reason(def.verb),
                def.unsupported_reason
            );
        }
        let focus = crate::tui_action::action_def("view.focus_files").expect("focus files");
        assert_eq!(focus.title, "Focus Files");
        assert_eq!(focus.shortcut, None);
        assert_eq!(focus.footer_label, "Files");
        assert_eq!(actions.len(), 36);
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
            "logs.clear",
            "logs.toggle_follow",
            "logs.toggle_wrap",
            "logs.top",
            "logs.bottom",
            "outline.expand_selected",
            "outline.collapse_selected",
            "outline.expand_all",
            "outline.collapse_all",
            "help.show",
            "files.open",
            "files.new",
            "files.new_folder",
            "files.rename",
            "files.delete",
            "files.edit",
            "files.toggle_show_all",
            "files.filter",
            "main.toggle_wrap",
            "main.edit",
            "main.back",
            "view.toggle_edit",
            "view.toggle_zoom",
            "view.toggle_pane_collapse",
            "view.toggle_sidebar",
            "view.toggle_logs",
            "view.focus_files",
        ];
        let ids: Vec<&str> = actions.iter().map(|action| action.id).collect();
        assert_eq!(ids, expected_ids);
        let mut unique = std::collections::HashSet::new();
        for action in &actions {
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
        assert_eq!(
            app.palette_action_enabled("task.run"),
            Err("select a task".to_string())
        );
        assert_eq!(
            app.palette_action_enabled("execution.cancel"),
            Err("no running execution".to_string())
        );
        assert_eq!(app.palette_action_enabled("view.refresh"), Ok(()));
        assert_eq!(app.palette_action_enabled("view.filter"), Ok(()));
        assert_eq!(
            app.palette_action_enabled("logs.clear"),
            Err("no logs to clear".to_string())
        );
        assert_eq!(
            app.palette_action_enabled("logs.top"),
            Err("no logs".to_string())
        );
        assert_eq!(
            app.palette_action_enabled("logs.bottom"),
            Err("no logs".to_string())
        );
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
        let mut leaf = app_for(
            list_json(&["leaf"], &["leaf-task"]),
            graph_json(&[("target", "leaf", &[]), ("task", "leaf-task", &[])], &[]),
        );
        assert_eq!(
            leaf.palette_action_enabled("outline.expand_selected"),
            Ok(())
        );
        leaf.selection = Selection::Node(NodeKey::new(NodeKind::Task, "leaf-task"));
        assert_eq!(
            leaf.palette_action_enabled("outline.expand_selected"),
            Err("selection has no expandable children".to_string())
        );
        assert_eq!(
            leaf.palette_action_enabled("outline.collapse_selected"),
            Err("selection has no expandable children".to_string())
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
                Err("task supports run only (r)".to_string())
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
            assert_eq!(
                app.palette_action_enabled(id),
                Err("no target selected".to_string())
            );
        }
        assert_eq!(
            app.palette_action_enabled("task.run"),
            Err("select a task".to_string())
        );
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
                Err("reference row not executable (Enter jumps)".to_string())
            );
        }
        assert_eq!(
            app.palette_action_enabled("task.run"),
            Err("select a task".to_string())
        );
        assert_eq!(
            app.palette_action_enabled("outline.expand_selected"),
            Err("selection has no expandable children".to_string())
        );

        // Running state.
        app.selection = Selection::Node(NodeKey::new(NodeKind::Target, "alpha"));
        let (tx, rx) = mpsc::sync_channel::<UiEvent>(4);
        let _ = tx;
        app.running = Some(RunningJob {
            verb: "build",
            selector: "target:alpha".into(),
            node_key: Some(NodeKey::new(NodeKind::Target, "alpha")),
            rx: Some(rx),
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
                Err("execution already running".to_string())
            );
        }
        assert_eq!(
            app.palette_action_enabled("task.run"),
            Err("execution already running".to_string())
        );
        assert_eq!(app.palette_action_enabled("execution.cancel"), Ok(()));
        assert_eq!(
            app.palette_action_enabled("view.refresh"),
            Err("execution already running".to_string())
        );
        assert_eq!(app.palette_action_enabled("view.filter"), Ok(()));

        // Empty workspace.
        let empty = app_for(
            serde_json::json!({"targets": [], "tasks": [], "envs": [], "deps": [], "exec": []}),
            graph_json(&[], &[]),
        );
        assert_eq!(
            empty.palette_action_enabled("outline.expand_all"),
            Err("no targets or tasks".to_string())
        );
        assert_eq!(
            empty.palette_action_enabled("outline.collapse_all"),
            Err("no targets or tasks".to_string())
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
        assert!(text.contains("Actions (36/36)"), "{text}");
        assert!(text.contains("Build target"), "{text}");
        assert!(text.contains("[b]"), "{text}");
        assert!(!text.contains("No matching actions"));
        type_text(&mut app, &flags, "refresh");
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(text.contains("Actions (1/36)"), "{text}");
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
        assert!(text.contains("Actions (1/36)"), "{text}");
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
        assert!(text.contains("Actions (0/36)"), "{text}");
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
        assert!(text.contains("Actions (1/36)"), "{text}");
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
        assert!(matches!(app.confirm, Some(ConfirmKind::Clean { .. })));
        assert!(app.running.is_none());
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(text.contains("Confirm"), "{text}");
        assert!(
            text.contains("Clean target:alpha? Y/Enter confirm, N/Esc cancel"),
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
        assert!(matches!(app.confirm, Some(ConfirmKind::Clean { .. })));
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Esc, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(!app.palette_open);
        assert!(!matches!(app.confirm, Some(ConfirmKind::Clean { .. })));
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
            assert!(matches!(app.confirm, Some(ConfirmKind::Clean { .. })));
            assert!(!app.palette_open);
            app
        };

        let mut app = open_clean_confirm(&flags);
        app.palette_query_changed("x".to_string());
        assert!(!matches!(app.confirm, Some(ConfirmKind::Clean { .. })));

        let mut app = open_clean_confirm(&flags);
        app.palette_move(-1);
        assert!(!matches!(app.confirm, Some(ConfirmKind::Clean { .. })));

        let mut app = open_clean_confirm(&flags);
        app.set_selection(
            Selection::Node(NodeKey::new(NodeKind::Target, "beta")),
            &flags,
        );
        assert!(!matches!(app.confirm, Some(ConfirmKind::Clean { .. })));

        let mut app = open_clean_confirm(&flags);
        app.on_resize();
        assert!(!matches!(app.confirm, Some(ConfirmKind::Clean { .. })));

        let mut app = open_clean_confirm(&flags);
        app.refresh_from_queries(
            Ok(list_json(&["alpha", "beta"], &[])),
            Ok(sample_graph()),
            &flags,
        );
        assert!(!matches!(app.confirm, Some(ConfirmKind::Clean { .. })));

        let mut app = open_clean_confirm(&flags);
        let _ = draw_at(&mut app, 100, 30);
        let cancel = app.confirm_cancel_hit.expect("confirm cancel button");
        handle_mouse(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                cancel.x + 1,
                cancel.y,
            ),
            &flags,
        );
        assert!(!matches!(app.confirm, Some(ConfirmKind::Clean { .. })));
        assert!(app.running.is_none());

        // Revalidation fails if selection changed out from under the confirmation.
        let mut app = open_clean_confirm(&flags);
        app.selection = Selection::Node(NodeKey::new(NodeKind::Target, "beta"));
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Enter, KeyModifiers::NONE),
            &flags,
            0,
        );
        assert!(!matches!(app.confirm, Some(ConfirmKind::Clean { .. })));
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
            .position(|index| all_actions()[*index].id == "view.filter")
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
            .position(|index| all_actions()[*index].id == "task.run")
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
        assert!(matches!(app.confirm, Some(ConfirmKind::Clean { .. })));
        assert!(app.running.is_none());
        assert!(!app.palette_open);
        let _ = draw_at(&mut app, 100, 30);
        let ok = app.confirm_ok_hit.expect("confirm ok button");
        handle_mouse(
            &mut app,
            mouse_event(MouseEventKind::Down(MouseButton::Left), ok.x + 1, ok.y),
            &flags,
        );
        let job = app
            .running
            .as_ref()
            .expect("clean executed on confirm click");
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
        let details_inner = layout.inner_pane(PaneId::Main);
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
            rx: Some(rx),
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
            rx: Some(rx),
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
        let mut app =
            App::from_queries_with_doctor(&Flags::default(), &list, Ok(graph), Ok(doctor));
        let targets: Vec<NodeKey> = app
            .model
            .nodes
            .keys()
            .filter(|key| key.kind == NodeKind::Target)
            .cloned()
            .collect();
        for key in targets {
            app.capabilities.insert(
                key,
                TargetCapability::Known(
                    ["build", "test", "pack", "clean", "run"]
                        .into_iter()
                        .map(str::to_string)
                        .collect(),
                ),
            );
        }
        app.disabled = None;
        app.orca_file_link_guard = false;
        app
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
                Err("read-only config node selected".to_string()),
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
        assert_eq!(
            app.status,
            "action disabled: read-only config node selected"
        );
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
                verbs: None,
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
                verbs: None,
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

    fn ide_flags_app(tag: &str, files: &[(&str, &str)]) -> (Flags, App) {
        let flags = workspace_flags(tag, "");
        let root = std::path::PathBuf::from(flags.manifest.clone().unwrap())
            .parent()
            .unwrap()
            .to_path_buf();
        for (rel, content) in files {
            let path = root.join(rel);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(path, content).unwrap();
        }
        let mut app = App::from_queries(
            &flags,
            &list_json(&["alpha", "beta"], &[]),
            Ok(sample_graph()),
        );
        app.ensure_selected_describe(&flags);
        (flags, app)
    }

    fn ide_root(flags: &Flags) -> std::path::PathBuf {
        std::path::PathBuf::from(flags.manifest.clone().unwrap())
            .parent()
            .unwrap()
            .to_path_buf()
    }

    fn ide_focus_file(app: &mut App, rel: &str) {
        let indices = app.filtered_file_indices();
        let rows = app.files.as_ref().unwrap().rows();
        let pos = indices
            .iter()
            .position(|idx| rows.get(*idx).map(|row| row.rel == rel).unwrap_or(false))
            .unwrap_or_else(|| panic!("missing file row {rel}"));
        app.files_selection = pos;
        app.focus_pane(PaneId::Files);
        app.ensure_files_selection_visible();
    }

    fn ide_type_prompt(app: &mut App, flags: &Flags, text: &str) {
        for ch in text.chars() {
            let _ = handle_key(app, key(KeyCode::Char(ch)), flags, 0);
        }
    }

    #[test]
    fn ide_render_four_panes_titles_and_state_indicators_100x30() {
        let (_flags, mut app) = ide_flags_app("ide-render", &[("a.txt", "hello\n")]);
        assert!(!app.edit_enabled);
        assert!(!app.show_all);
        assert!(app.edit.is_none());
        assert_eq!(app.panel, PanelState::default());
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        for token in [
            "Workspace",
            "Files",
            "Details",
            "Logs",
            "edit:off  all:off  zoom:none",
            "focus:Workspace",
        ] {
            assert!(text.contains(token), "missing {token:?} in:\n{text}");
        }
        let layout = app.last_layout.as_ref().unwrap();
        assert_eq!(layout.mode, LayoutMode::Ide);
        assert_eq!(layout.pane(PaneId::Workspace), Rect::new(0, 3, 30, 13));
        assert_eq!(layout.pane(PaneId::Files), Rect::new(0, 16, 30, 12));
        assert_eq!(layout.pane(PaneId::Main), Rect::new(30, 3, 70, 15));
        assert_eq!(layout.pane(PaneId::Logs), Rect::new(30, 18, 70, 10));
    }

    #[test]
    fn ide_workspace_details_and_file_preview_switch_main() {
        let (flags, mut app) = ide_flags_app("ide-switch", &[("a.txt", "hello preview\n")]);
        let _ = draw_at(&mut app, 100, 30);
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert_eq!(app.focus, PaneId::Main);
        assert_eq!(app.main_view, MainView::File("a.txt".into()));
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        let sep = host_link_separator(false);
        assert!(text.contains(&format!("Preview:{sep}a.txt")), "{text}");
        assert!(text.contains("hello preview"), "{text}");
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert_eq!(app.focus, PaneId::Files);
        app.focus_pane(PaneId::Workspace);
        let _ = handle_key(&mut app, key(KeyCode::Char('j')), &flags, 0);
        assert_eq!(app.main_view, MainView::Details);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("Details"), "{text}");
        assert!(text.contains("selector: target:beta"), "{text}");
    }

    #[test]
    fn ide_edit_gate_default_off_refuses_all_write_paths_and_palette_mouse_footer() {
        let (flags, mut app) = ide_flags_app("ide-gate-off", &[("a.txt", "x")]);
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        ide_focus_file(&mut app, "a.txt");
        let _ = draw_at(&mut app, 100, 30);
        for code in [
            KeyCode::Char('n'),
            KeyCode::Char('N'),
            KeyCode::F(2),
            KeyCode::Delete,
            KeyCode::Char('e'),
        ] {
            let _ = handle_key(&mut app, key(code), &flags, 0);
            assert_eq!(
                app.status, "action disabled: editing is off (Ctrl-E)",
                "{code:?}"
            );
            assert!(app.edit.is_none());
            assert!(app.file_prompt.is_none());
            assert!(app.confirm.is_none());
        }
        for id in [
            "files.new",
            "files.new_folder",
            "files.rename",
            "files.delete",
            "files.edit",
        ] {
            assert_eq!(
                app.palette_action_enabled(id),
                Err("editing is off (Ctrl-E)".to_string()),
                "{id}"
            );
        }
        app.focus_pane(PaneId::Main);
        app.main_view = MainView::File("a.txt".into());
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        assert_eq!(app.status, "action disabled: editing is off (Ctrl-E)");
        assert_eq!(
            app.palette_action_enabled("main.edit"),
            Err("editing is off (Ctrl-E)".to_string())
        );
        app.focus_pane(PaneId::Files);
        let _ = draw_at(&mut app, 100, 30);
        if let Some(hit) = app
            .footer_hits
            .iter()
            .find(|hit| hit.action == FooterAction::Action("files.new"))
            .copied()
        {
            handle_mouse_at(
                &mut app,
                mouse_event(
                    MouseEventKind::Down(MouseButton::Left),
                    hit.rect.x,
                    hit.rect.y,
                ),
                &flags,
                0,
            );
            assert!(
                app.status.contains("editing is off (Ctrl-E)"),
                "{}",
                app.status
            );
            assert!(app.edit.is_none());
        }
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(app.edit_enabled);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("edit:on"), "{text}");
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        assert!(app.edit.is_some());
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "x");
    }

    #[test]
    fn ide_edit_gate_ctrl_e_and_dry_run_frozen_locks() {
        let (mut flags, mut app) = ide_flags_app("ide-lock-dry", &[("a.txt", "x")]);
        flags.dry_run = true;
        let mut locked = App::from_queries(
            &flags,
            &list_json(&["alpha", "beta"], &[]),
            Ok(sample_graph()),
        );
        assert_eq!(locked.edit_lock, Some("dry-run"));
        let _ = handle_key(
            &mut locked,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(!locked.edit_enabled);
        assert_eq!(
            locked.status,
            "action disabled: editing disabled in this mode"
        );
        assert_eq!(
            locked.palette_action_enabled("view.toggle_edit"),
            Err("editing disabled in this mode".to_string())
        );
        ide_focus_file(&mut locked, "a.txt");
        let _ = handle_key(&mut locked, key(KeyCode::Char('e')), &flags, 0);
        assert_eq!(
            locked.status,
            "action disabled: editing disabled in this mode"
        );
        assert!(locked.edit.is_none());

        let mut frozen_flags = flags.clone();
        frozen_flags.dry_run = false;
        frozen_flags.frozen = true;
        let frozen = App::from_queries(
            &frozen_flags,
            &list_json(&["alpha", "beta"], &[]),
            Ok(sample_graph()),
        );
        assert_eq!(frozen.edit_lock, Some("frozen"));

        let mut locked_flags = flags.clone();
        locked_flags.dry_run = false;
        locked_flags.locked = true;
        let mut unlocked = App::from_queries(
            &locked_flags,
            &list_json(&["alpha", "beta"], &[]),
            Ok(sample_graph()),
        );
        assert_eq!(unlocked.edit_lock, None);
        let _ = handle_key(
            &mut unlocked,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &locked_flags,
            0,
        );
        assert!(unlocked.edit_enabled);

        // Normal (default/locked) app from fixture can toggle edit.
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &Flags {
                dry_run: false,
                ..flags.clone()
            },
            0,
        );
        assert!(app.edit_enabled);
    }

    #[test]
    fn ide_show_all_dotfiles_preview_only_protected_dirs_read_only() {
        let (flags, mut app) = ide_flags_app(
            "ide-showall",
            &[
                ("visible.txt", "v"),
                (".env", "SECRET=1"),
                (".git/HEAD", "ref: refs/heads/main\n"),
                (".polyorch/state", "s"),
                (".pixi/env", "p"),
            ],
        );
        let root = ide_root(&flags);
        app.focus_pane(PaneId::Files);
        let _ = draw_at(&mut app, 100, 30);
        let rows: Vec<String> = app
            .files
            .as_ref()
            .unwrap()
            .rows()
            .iter()
            .map(|row| row.rel.clone())
            .collect();
        assert!(rows.iter().any(|r| r == "visible.txt"));
        for expected in [".git", ".polyorch", ".pixi"] {
            assert!(
                rows.iter().any(|r| r == expected),
                "hidden directory {expected} must be visible by default: {rows:?}"
            );
        }
        assert!(!rows.iter().any(|r| r.contains(".env")));
        let _ = handle_key(&mut app, key(KeyCode::Char('a')), &flags, 0);
        assert!(app.show_all);
        let rows: Vec<String> = app
            .files
            .as_ref()
            .unwrap()
            .rows()
            .iter()
            .map(|row| row.rel.clone())
            .collect();
        for expected in [".env", ".git", ".polyorch", ".pixi"] {
            assert!(
                rows.iter().any(|r| r == expected),
                "missing {expected}: {rows:?}"
            );
        }
        // Protected file preview is readable when Show all is on.
        if let Some(tree) = app.files.as_mut() {
            tree.set_expanded(".git", true).unwrap();
        }
        ide_focus_file(&mut app, ".git/HEAD");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert_eq!(app.main_view, MainView::File(".git/HEAD".into()));
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert_eq!(app.focus, PaneId::Files);
        // Writes are refused even with edit gate on.
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(app.edit_enabled);
        ide_focus_file(&mut app, ".git/HEAD");
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        assert_eq!(
            app.status,
            "action disabled: protected state directory is read-only"
        );
        assert!(app.edit.is_none());
        assert_eq!(
            app.palette_action_enabled("files.edit"),
            Err("protected state directory is read-only".to_string())
        );
        let _ = handle_key(&mut app, key(KeyCode::Delete), &flags, 0);
        assert_eq!(
            app.status,
            "action disabled: protected state directory is read-only"
        );
        assert!(app.confirm.is_none());
        let _ = handle_key(&mut app, key(KeyCode::F(2)), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert_eq!(
            std::fs::read_to_string(root.join(".git/HEAD")).unwrap(),
            "ref: refs/heads/main\n"
        );
        // New file under protected directory is refused at draft/prompt commit.
        app.file_prompt = Some(FilePrompt::NewFile {
            parent: ".git".into(),
        });
        app.prompt_input = "new.txt".into();
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.edit.is_none());
        assert!(!root.join(".git/new.txt").exists());
        assert_eq!(
            std::fs::read_to_string(root.join(".polyorch/state")).unwrap(),
            "s"
        );
    }

    #[test]
    fn ide_new_file_draft_discard_no_file_and_first_save_transition() {
        let (flags, mut app) = ide_flags_app("ide-new-file", &[("dir/a.txt", "a")]);
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        app.focus_pane(PaneId::Files);
        app.files
            .as_mut()
            .unwrap()
            .set_expanded("dir", true)
            .unwrap();
        ide_focus_file(&mut app, "dir/a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Char('n')), &flags, 0);
        assert!(matches!(app.file_prompt, Some(FilePrompt::NewFile { .. })));
        ide_type_prompt(&mut app, &flags, "new.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.edit.is_some());
        assert!(app.edit.as_ref().unwrap().new_file);
        assert_eq!(app.main_view, MainView::File("dir/new.txt".into()));
        assert!(!root.join("dir/new.txt").exists());
        for ch in "hello".chars() {
            let _ = handle_key(&mut app, key(KeyCode::Char(ch)), &flags, 0);
        }
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Unsaved { .. })));
        let _ = handle_key(&mut app, key(KeyCode::Char('d')), &flags, 0);
        assert!(app.edit.is_none());
        assert!(!root.join("dir/new.txt").exists());

        ide_focus_file(&mut app, "dir/a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Char('n')), &flags, 0);
        ide_type_prompt(&mut app, &flags, "new.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        for ch in "hi".chars() {
            let _ = handle_key(&mut app, key(KeyCode::Char(ch)), &flags, 0);
        }
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('s'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(!app.edit.as_ref().unwrap().new_file);
        assert_eq!(
            app.edit.as_ref().unwrap().current_rel().as_deref(),
            Some("dir/new.txt")
        );
        assert_eq!(
            std::fs::read_to_string(root.join("dir/new.txt")).unwrap(),
            "hi"
        );
        let _ = handle_key(&mut app, key(KeyCode::End), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('!')), &flags, 0);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('s'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert_eq!(
            std::fs::read_to_string(root.join("dir/new.txt")).unwrap(),
            "hi!"
        );
    }

    #[test]
    fn ide_preview_edit_content_privacy_canary_not_in_logs_status_events_provenance() {
        let canary = "POLYORCH_PRIVACY_CANARY_9f8e7d";
        let (flags, mut app) = ide_flags_app("ide-privacy", &[("secret.txt", canary)]);
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        ide_focus_file(&mut app, "secret.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        assert!(app.edit.is_some());
        let _ = handle_key(&mut app, key(KeyCode::End), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('!')), &flags, 0);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('s'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        let logged: String = app.logs.entries.iter().map(|l| l.text.clone()).collect();
        assert!(!logged.contains(canary), "canary leaked into logs");
        assert!(!app.status.contains(canary), "canary leaked into status");
        if root.join(".polyorch").exists() {
            for entry in walk_files(&root.join(".polyorch")) {
                let data = std::fs::read(&entry).unwrap_or_default();
                assert!(
                    !String::from_utf8_lossy(&data).contains(canary),
                    "canary leaked into {}",
                    entry.display()
                );
            }
        }
        assert_eq!(
            std::fs::read_to_string(root.join("secret.txt")).unwrap(),
            format!("{canary}!")
        );
    }

    fn walk_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut out = Vec::new();
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    out.extend(walk_files(&path));
                } else {
                    out.push(path);
                }
            }
        }
        out
    }

    #[test]
    fn ide_edit_cursor_wrap_auto_scroll_after_sanitized_cjk_emoji_combining_tab_bidi_controls() {
        let content =
            "\t\u{4e16}🙂e\u{0301}\x1b[31m\u{202e}tail\nshort\n".to_string() + &"line\n".repeat(40);
        let (flags, mut app) = ide_flags_app("ide-cursor", &[("long.txt", &content)]);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        ide_focus_file(&mut app, "long.txt");
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        assert!(app.edit.is_some());
        let edit = app.edit.as_ref().unwrap();
        let (row0, col0, _) = edit_cursor_visual_for(edit, 6);
        assert_eq!((row0, col0), (0, 0));
        let _ = handle_key(&mut app, key(KeyCode::End), &flags, 0);
        let edit = app.edit.as_ref().unwrap();
        let (row_end, col_end, total_rows) = edit_cursor_visual_for(edit, 6);
        assert!(row_end > 0, "wrapped cursor row {row_end}");
        assert!(col_end <= 6);
        assert!(total_rows >= row_end);
        let raw_width: usize = edit.lines[0].chars().map(char_display_width).sum();
        let end_col_full = {
            let (_, col, _) = edit_cursor_visual_for(edit, 80);
            col
        };
        assert!(
            end_col_full > raw_width,
            "sanitized expansion not reflected: {end_col_full} vs {raw_width}"
        );
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(!text.contains('\x1b'), "raw ESC in edit view");
        assert!(!text.contains('\u{202e}'), "raw bidi in edit view");
        for _ in 0..20 {
            let _ = handle_key(&mut app, key(KeyCode::Down), &flags, 0);
        }
        assert!(app.main_scroll > 0, "edit cursor did not auto-scroll");
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(!text.contains('\x1b'), "raw ESC in edit view");
        assert!(!text.contains('\u{202e}'), "raw bidi in edit view");
    }

    #[test]
    fn sanitize_preview_edit_and_filename_render_controls() {
        let name = "bad\x1b[31m.txt";
        let content = "x\x1b[31m\u{202e}y";
        let (flags, mut app) = ide_flags_app("ide-sanitize", &[(name, content)]);
        app.focus_pane(PaneId::Files);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(!text.contains('\x1b'), "raw ESC in files view");
        assert!(!text.contains('\u{202e}'), "raw bidi in files view");
        ide_focus_file(&mut app, name);
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(!text.contains('\x1b'), "raw ESC in preview");
        assert!(!text.contains('\u{202e}'), "raw bidi in preview");
        assert!(text.contains("\\x1b[31m"), "{text}");
        assert!(text.contains("\\u{202E}"), "{text}");
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        assert!(app.edit.is_some());
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(!text.contains('\x1b'), "raw ESC in edit");
        assert!(!text.contains('\u{202e}'), "raw bidi in edit");
    }

    #[test]
    fn ide_unsaved_guard_covers_q_ctrl_c_esc_selection_refresh_ancestor_rename_delete_run_palette_mouse_footer_gate_toggle(
    ) {
        let (flags, mut app) = ide_flags_app("ide-guard", &[("d/f.txt", "orig")]);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        app.files.as_mut().unwrap().set_expanded("d", true).unwrap();
        ide_focus_file(&mut app, "d/f.txt");
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::End), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('x')), &flags, 0);
        assert!(app.edit_dirty());

        // Esc and Ctrl-C guard exit edit.
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(matches!(
            app.confirm,
            Some(ConfirmKind::Unsaved {
                pending: PendingAction::ExitEdit
            })
        ));
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.confirm.is_none());
        assert!(app.edit.is_some());
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('c'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(matches!(
            app.confirm,
            Some(ConfirmKind::Unsaved {
                pending: PendingAction::ExitEdit
            })
        ));
        app.confirm_cancel();

        // Refresh, execution, selection, quit and gate toggle guards.
        app.refresh(&flags);
        assert!(matches!(
            app.confirm,
            Some(ConfirmKind::Unsaved {
                pending: PendingAction::Refresh
            })
        ));
        app.confirm_cancel();
        let _ = app.request_execution("build", &flags, 0);
        assert!(matches!(
            app.confirm,
            Some(ConfirmKind::Unsaved {
                pending: PendingAction::ExecutionStart("build")
            })
        ));
        app.confirm_cancel();
        assert!(!app.guard_edit(PendingAction::Quit));
        assert!(matches!(
            app.confirm,
            Some(ConfirmKind::Unsaved {
                pending: PendingAction::Quit
            })
        ));
        app.confirm_cancel();
        assert!(
            !app.guard_edit(PendingAction::SelectWorkspaceNode(Selection::Section(
                NodeKind::Target
            )))
        );
        assert!(matches!(app.confirm, Some(ConfirmKind::Unsaved { .. })));
        app.confirm_cancel();
        app.toggle_edit_gate(&flags, 0);
        assert!(matches!(
            app.confirm,
            Some(ConfirmKind::Unsaved {
                pending: PendingAction::CloseEditByToggleOff
            })
        ));
        app.confirm_cancel();

        // New file request guards the dirty edit.
        app.request_file_op(FileOpKind::NewFilePrompt(String::new()), &flags, 0);
        assert!(matches!(
            app.confirm,
            Some(ConfirmKind::Unsaved {
                pending: PendingAction::FileOp(FileOpKind::NewFilePrompt(_))
            })
        ));
        app.confirm_cancel();

        // Rename prompt appears before unsaved guard; submit raises the guard.
        app.focus_pane(PaneId::Files);
        app.request_file_op(FileOpKind::RenamePrompt("d/f.txt".into()), &flags, 0);
        assert!(matches!(app.file_prompt, Some(FilePrompt::Rename { .. })));
        ide_type_prompt(&mut app, &flags, "g.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.file_prompt.is_none());
        assert!(matches!(
            app.confirm,
            Some(ConfirmKind::Unsaved {
                pending: PendingAction::FileOp(FileOpKind::RenameApply { .. })
            })
        ));
        app.confirm_cancel();

        // Palette, footer and mouse are swallowed/blocked while editing.
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('p'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert!(!app.palette_open);
        let _ = draw_at(&mut app, 100, 30);
        let click_at = app.footer_hits.first().map(|hit| (hit.rect.x, hit.rect.y));
        if let Some((x, y)) = click_at {
            handle_mouse_at(
                &mut app,
                mouse_event(MouseEventKind::Down(MouseButton::Left), x, y),
                &flags,
                0,
            );
        }
        assert!(app.edit.is_some());
        assert!(app.edit_dirty());
    }

    #[test]
    fn ide_guard_save_conflict_retains_buffer_and_modal() {
        let (flags, mut app) = ide_flags_app("ide-conflict", &[("a.txt", "orig")]);
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::End), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('x')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(matches!(
            app.confirm,
            Some(ConfirmKind::Unsaved {
                pending: PendingAction::ExitEdit
            })
        ));
        std::fs::write(root.join("a.txt"), "external").unwrap();
        let _ = handle_key(&mut app, key(KeyCode::Char('s')), &flags, 0);
        assert!(matches!(
            app.confirm,
            Some(ConfirmKind::Unsaved {
                pending: PendingAction::ExitEdit
            })
        ));
        assert!(app.edit_dirty());
        assert_eq!(app.edit.as_ref().unwrap().lines[0], "origx");
        assert_eq!(
            std::fs::read_to_string(root.join("a.txt")).unwrap(),
            "external"
        );
        assert!(app.status.contains("conflict"), "{}", app.status);
        assert!(
            app.modal_error
                .as_deref()
                .is_some_and(|error| error.contains("conflict")),
            "{:?}",
            app.modal_error
        );
    }

    #[test]
    fn ide_delete_confirm_before_unsaved_order_and_discard_then_rename_delete() {
        let (flags, mut app) = ide_flags_app(
            "ide-delete-order",
            &[("tree/sub/f", "f"), ("rename_me.txt", "r")],
        );
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        app.files
            .as_mut()
            .unwrap()
            .set_expanded("tree", true)
            .unwrap();
        app.files
            .as_mut()
            .unwrap()
            .set_expanded("tree/sub", true)
            .unwrap();
        ide_focus_file(&mut app, "tree/sub/f");
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('x')), &flags, 0);
        app.confirm_cancel();
        // Trigger delete of the ancestor directory: confirm first, then guard.
        app.focus_pane(PaneId::Files);
        app.request_file_op(FileOpKind::DeletePrompt("tree".into()), &flags, 0);
        assert!(matches!(
            app.confirm,
            Some(ConfirmKind::Delete {
                recursive: true,
                ..
            })
        ));
        assert!(app.edit.is_some());
        let _ = handle_key(&mut app, key(KeyCode::Char('y')), &flags, 0);
        assert!(matches!(
            app.confirm,
            Some(ConfirmKind::Unsaved {
                pending: PendingAction::FileOp(FileOpKind::DeleteConfirmed(_))
            })
        ));
        assert!(root.join("tree/sub/f").exists());
        let _ = handle_key(&mut app, key(KeyCode::Char('d')), &flags, 0);
        assert!(app.edit.is_none());
        assert!(!root.join("tree").exists());

        // Rename the dirty file: prompt then guard, discard executes rename.
        ide_focus_file(&mut app, "rename_me.txt");
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('!')), &flags, 0);
        app.confirm_cancel();
        app.request_file_op(FileOpKind::RenamePrompt("rename_me.txt".into()), &flags, 0);
        assert!(matches!(app.file_prompt, Some(FilePrompt::Rename { .. })));
        ide_type_prompt(&mut app, &flags, "renamed.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(matches!(
            app.confirm,
            Some(ConfirmKind::Unsaved {
                pending: PendingAction::FileOp(FileOpKind::RenameApply { .. })
            })
        ));
        let _ = handle_key(&mut app, key(KeyCode::Char('d')), &flags, 0);
        assert!(app.edit.is_none());
        assert!(root.join("renamed.txt").exists());
        assert!(!root.join("rename_me.txt").exists());
        ide_focus_file(&mut app, "renamed.txt");
        let _ = handle_key(&mut app, key(KeyCode::Delete), &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Delete { .. })));
        let _ = handle_key(&mut app, key(KeyCode::Char('y')), &flags, 0);
        assert!(!root.join("renamed.txt").exists());
    }

    #[test]
    fn ide_rename_edited_file_and_ancestor_updates_rel_parent_mainview() {
        let (flags, mut app) = ide_flags_app("ide-rename-edit", &[("d/f.txt", "data")]);
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        app.files.as_mut().unwrap().set_expanded("d", true).unwrap();
        ide_focus_file(&mut app, "d/f.txt");
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::End), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('!')), &flags, 0);
        let new_rel = app.perform_rename("d/f.txt", "g.txt").unwrap();
        assert_eq!(new_rel, "d/g.txt");
        assert_eq!(
            app.edit.as_ref().unwrap().current_rel().as_deref(),
            Some("d/g.txt")
        );
        assert_eq!(app.main_view, MainView::File("d/g.txt".into()));
        assert!(root.join("d/g.txt").exists());
        let new_dir = app.perform_rename("d", "e2").unwrap();
        assert_eq!(new_dir, "e2");
        assert_eq!(
            app.edit.as_ref().unwrap().current_rel().as_deref(),
            Some("e2/g.txt")
        );
        assert_eq!(app.main_view, MainView::File("e2/g.txt".into()));
        assert!(root.join("e2/g.txt").exists());
        assert!(!root.join("d").exists());
        // Renamed edit still saves to the new path.
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('s'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert_eq!(
            std::fs::read_to_string(root.join("e2/g.txt")).unwrap(),
            "data!"
        );
    }

    #[test]
    fn ide_refresh_preserves_expansion_selection_cache_and_unchanged_edit() {
        let (flags, mut app) = ide_flags_app("ide-refresh", &[("d/f.txt", "one")]);
        let _ = draw_at(&mut app, 100, 30);
        app.files.as_mut().unwrap().set_expanded("d", true).unwrap();
        ide_focus_file(&mut app, "d/f.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        app.cached_preview("d/f.txt").unwrap();
        assert!(app.preview_cache.is_some());
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        assert!(app.edit.is_some());
        let lines_before = app.edit.as_ref().unwrap().lines.clone();
        app.refresh_from_queries(
            Ok(list_json(&["alpha", "beta"], &[])),
            Ok(sample_graph()),
            &flags,
        );
        assert!(app.files.as_ref().unwrap().is_expanded("d"));
        assert_eq!(app.selected_file_rel().as_deref(), Some("d/f.txt"));
        assert!(app.preview_cache.is_none());
        assert!(app.edit.is_some());
        assert_eq!(app.edit.as_ref().unwrap().lines, lines_before);
    }

    #[test]
    fn ide_preview_cache_avoids_reread_and_invalidates_on_selection_showall_edit_refresh() {
        let (flags, mut app) =
            ide_flags_app("ide-cache", &[("a.txt", "first"), ("b.txt", "second")]);
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("first"), "{text}");
        std::fs::write(root.join("a.txt"), "changed").unwrap();
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(
            text.contains("first"),
            "cached preview reread file:\n{text}"
        );
        assert!(!text.contains("changed"), "{text}");
        // Show all invalidates cache (Files focus owns `a`).
        app.focus_pane(PaneId::Files);
        let _ = handle_key(&mut app, key(KeyCode::Char('a')), &flags, 0);
        assert!(app.preview_cache.is_none());
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("changed"), "{text}");
        // Selection change invalidates and caches the new file.
        ide_focus_file(&mut app, "b.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(matches!(
            app.preview_cache.as_ref().map(|(key, _)| key.as_str()),
            Some("b.txt")
        ));
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("second"), "{text}");
        // Edit start invalidates.
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        assert!(app.edit.is_some());
        assert!(app.preview_cache.is_none());
        app.refresh_from_queries(
            Ok(list_json(&["alpha", "beta"], &[])),
            Ok(sample_graph()),
            &flags,
        );
        assert!(app.preview_cache.is_none());
    }

    #[test]
    fn ide_workspace_root_matches_relative_positional_and_symlinked_manifest() {
        let dir = std::env::temp_dir().join(format!(
            "polyorch-root-helper-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = dir.join("polyorch.toml");
        std::fs::write(&manifest, "x").unwrap();
        let canonical = dir.canonicalize().unwrap();
        let link = dir.join("link.toml");
        std::os::unix::fs::symlink(&manifest, &link).unwrap();
        let linked_flags = Flags {
            manifest: Some(link.to_string_lossy().into_owned()),
            ..Flags::default()
        };
        assert_eq!(crate::workspace_root(&linked_flags).unwrap(), canonical);

        let original = std::env::current_dir().unwrap();
        std::env::set_current_dir(&dir).unwrap();
        let relative_flags = Flags {
            manifest: Some("polyorch.toml".into()),
            ..Flags::default()
        };
        let relative = crate::workspace_root(&relative_flags);
        let discovered = crate::workspace_root(&Flags::default());
        std::env::set_current_dir(&original).unwrap();
        assert_eq!(relative.unwrap(), canonical);
        assert_eq!(discovered.unwrap(), canonical);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn ide_collapse_maximize_rects_focus_restore_and_sibling_rule() {
        let (_flags, mut app) = ide_flags_app("ide-max", &[("a.txt", "a")]);
        let _ = draw_at(&mut app, 100, 30);
        // Collapse Logs: one-line stub remains, Main fills the right region.
        app.focus_pane(PaneId::Logs);
        app.toggle_pane_collapse(PaneId::Logs);
        assert!(app.panel.is_collapsed(PaneId::Logs));
        assert_eq!(app.focus, PaneId::Main);
        let _ = draw_at(&mut app, 100, 30);
        let layout = app.last_layout.as_ref().unwrap();
        assert_eq!(layout.pane(PaneId::Logs), Rect::new(30, 27, 70, 1));
        assert_eq!(layout.pane(PaneId::Main), Rect::new(30, 3, 70, 24));
        // Focusing the stub and pressing h/Enter expands it again.
        app.focus_pane(PaneId::Logs);
        app.toggle_collapse_focused();
        assert!(!app.panel.is_collapsed(PaneId::Logs));
        assert_eq!(app.focus, PaneId::Logs);
        let _ = draw_at(&mut app, 100, 30);
        let layout = app.last_layout.as_ref().unwrap();
        assert_eq!(layout.pane(PaneId::Logs), Rect::new(30, 18, 70, 10));

        // Zoom Logs fills the right region and hides Main; sibling focus restores.
        app.toggle_zoom();
        assert_eq!(app.panel.zoomed, Some(PaneId::Logs));
        let _ = draw_at(&mut app, 100, 30);
        let layout = app.last_layout.as_ref().unwrap();
        assert_eq!(layout.pane(PaneId::Logs), Rect::new(30, 3, 70, 25));
        assert_eq!(layout.pane(PaneId::Main), Rect::ZERO);
        assert_eq!(layout.pane(PaneId::Workspace).width, 30);
        app.focus_pane(PaneId::Main);
        assert_eq!(app.panel.zoomed, None);
        assert_eq!(app.focus, PaneId::Main);
        let _ = draw_at(&mut app, 100, 30);
        let layout = app.last_layout.as_ref().unwrap();
        assert!(layout.pane(PaneId::Main).width > 0);
        assert!(layout.pane(PaneId::Logs).width > 0);

        // Collapse sidebar panes individually; both collapsed yield a 1-col rail.
        app.focus_pane(PaneId::Workspace);
        app.toggle_pane_collapse(PaneId::Workspace);
        assert!(app.panel.is_collapsed(PaneId::Workspace));
        assert_eq!(app.focus, PaneId::Files);
        let _ = draw_at(&mut app, 100, 30);
        let layout = app.last_layout.as_ref().unwrap();
        assert_eq!(layout.pane(PaneId::Workspace), Rect::new(0, 3, 30, 1));
        assert_eq!(layout.pane(PaneId::Files), Rect::new(0, 4, 30, 24));
        app.toggle_pane_collapse(PaneId::Files);
        assert!(app.panel.sidebar_both_collapsed());
        assert_eq!(app.focus, PaneId::Main);
        let _ = draw_at(&mut app, 100, 30);
        let layout = app.last_layout.as_ref().unwrap();
        assert_eq!(layout.rail, Some(Rect::new(0, 3, 1, 25)));
        assert_eq!(layout.pane(PaneId::Workspace), Rect::ZERO);
        assert_eq!(layout.pane(PaneId::Files), Rect::ZERO);
        assert_eq!(layout.pane(PaneId::Main), Rect::new(1, 3, 99, 15));

        // Expanding one rail pane leaves the other as its bottom stub.
        app.focus_pane(PaneId::Workspace);
        app.toggle_collapse_focused();
        assert!(!app.panel.is_collapsed(PaneId::Workspace));
        assert!(app.panel.is_collapsed(PaneId::Files));
        let _ = draw_at(&mut app, 100, 30);
        let layout = app.last_layout.as_ref().unwrap();
        assert_eq!(layout.pane(PaneId::Files), Rect::new(0, 27, 30, 1));
        // Sidebar toggle hides both, then restores both panes.
        app.toggle_sidebar();
        assert!(app.panel.sidebar_both_collapsed());
        app.toggle_sidebar();
        assert!(!app.panel.is_collapsed(PaneId::Workspace));
        assert!(!app.panel.is_collapsed(PaneId::Files));
        assert_eq!(app.focus, PaneId::Workspace);

        // Zoom Workspace hides Files; focusing the sibling clears zoom.
        app.toggle_zoom();
        assert_eq!(app.panel.zoomed, Some(PaneId::Workspace));
        app.focus_pane(PaneId::Files);
        assert_eq!(app.panel.zoomed, None);
        assert_eq!(app.focus, PaneId::Files);
    }

    fn pane_hit(app: &App, pane: PaneId, control: PaneControl) -> PaneHit {
        app.pane_hits
            .iter()
            .find(|hit| hit.pane == pane && hit.control == control)
            .copied()
            .unwrap_or_else(|| panic!("missing hit {pane:?}/{control:?}: {:?}", app.pane_hits))
    }

    fn click_hit(app: &mut App, flags: &Flags, hit: PaneHit) {
        handle_mouse_at(
            app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                hit.rect.x + hit.rect.width.saturating_sub(1) / 2,
                hit.rect.y,
            ),
            flags,
            0,
        );
    }

    #[test]
    fn ide_title_buttons_stubs_rail_and_zoom_mouse_controls() {
        let (flags, mut app) = ide_flags_app("ide-pane-controls", &[("a.txt", "a")]);
        let _ = draw_at(&mut app, 100, 30);
        for pane in [PaneId::Workspace, PaneId::Files, PaneId::Logs] {
            let _ = pane_hit(&app, pane, PaneControl::Collapse);
            let _ = pane_hit(&app, pane, PaneControl::Zoom);
        }
        let _ = pane_hit(&app, PaneId::Main, PaneControl::Zoom);
        assert!(
            !app.pane_hits
                .iter()
                .any(|hit| hit.pane == PaneId::Main && hit.control == PaneControl::Collapse),
            "Main must not expose a collapse button"
        );

        // Click Workspace collapse button -> stub appears and focus moves to Files.
        let hit = pane_hit(&app, PaneId::Workspace, PaneControl::Collapse);
        click_hit(&mut app, &flags, hit);
        assert!(app.panel.is_collapsed(PaneId::Workspace));
        assert_eq!(app.focus, PaneId::Files);
        let _ = draw_at(&mut app, 100, 30);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("Workspace [collapsed]"), "{text}");
        let stub = pane_hit(&app, PaneId::Workspace, PaneControl::ExpandStub);
        assert_eq!(stub.rect, Rect::new(0, 3, 30, 1));
        click_hit(&mut app, &flags, stub);
        assert!(!app.panel.is_collapsed(PaneId::Workspace));
        assert_eq!(app.focus, PaneId::Workspace);

        // Click Files collapse button -> bottom stub; click stub expands.
        let _ = draw_at(&mut app, 100, 30);
        let hit = pane_hit(&app, PaneId::Files, PaneControl::Collapse);
        click_hit(&mut app, &flags, hit);
        assert!(app.panel.is_collapsed(PaneId::Files));
        assert_eq!(app.focus, PaneId::Workspace);
        let _ = draw_at(&mut app, 100, 30);
        let stub = pane_hit(&app, PaneId::Files, PaneControl::ExpandStub);
        assert_eq!(stub.rect, Rect::new(0, 27, 30, 1));
        click_hit(&mut app, &flags, stub);
        assert!(!app.panel.is_collapsed(PaneId::Files));

        // Click Main zoom button -> zoomed Main hides Logs; click again restores.
        let _ = draw_at(&mut app, 100, 30);
        let hit = pane_hit(&app, PaneId::Main, PaneControl::Zoom);
        click_hit(&mut app, &flags, hit);
        assert_eq!(app.focus, PaneId::Main);
        assert_eq!(app.panel.zoomed, Some(PaneId::Main));
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("zoom:Main"), "{text}");
        let hit = pane_hit(&app, PaneId::Main, PaneControl::Zoom);
        click_hit(&mut app, &flags, hit);
        assert_eq!(app.panel.zoomed, None);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("zoom:none"), "{text}");

        // Collapse Logs via title button, then click its stub to expand.
        let hit = pane_hit(&app, PaneId::Logs, PaneControl::Collapse);
        click_hit(&mut app, &flags, hit);
        assert!(app.panel.is_collapsed(PaneId::Logs));
        let _ = draw_at(&mut app, 100, 30);
        let stub = pane_hit(&app, PaneId::Logs, PaneControl::ExpandStub);
        assert_eq!(stub.rect, Rect::new(30, 27, 70, 1));
        click_hit(&mut app, &flags, stub);
        assert!(!app.panel.is_collapsed(PaneId::Logs));

        // Collapse both sidebar panes via buttons -> 1-col rail with W/F hits.
        let _ = draw_at(&mut app, 100, 30);
        let hit = pane_hit(&app, PaneId::Workspace, PaneControl::Collapse);
        click_hit(&mut app, &flags, hit);
        let _ = draw_at(&mut app, 100, 30);
        let hit = pane_hit(&app, PaneId::Files, PaneControl::Collapse);
        click_hit(&mut app, &flags, hit);
        assert!(app.panel.sidebar_both_collapsed());
        assert_eq!(app.focus, PaneId::Main);
        let _ = draw_at(&mut app, 100, 30);
        assert_eq!(
            app.last_layout.as_ref().unwrap().rail,
            Some(Rect::new(0, 3, 1, 25))
        );
        let rail_f = pane_hit(&app, PaneId::Files, PaneControl::Rail);
        click_hit(&mut app, &flags, rail_f);
        assert!(!app.panel.is_collapsed(PaneId::Files));
        assert!(app.panel.is_collapsed(PaneId::Workspace));
        assert_eq!(app.focus, PaneId::Files);
        let _ = draw_at(&mut app, 100, 30);
        let stub = pane_hit(&app, PaneId::Workspace, PaneControl::ExpandStub);
        click_hit(&mut app, &flags, stub);
        assert!(!app.panel.is_collapsed(PaneId::Workspace));

        // Palette enablement reasons for Main collapse and fallback layout.
        app.focus_pane(PaneId::Main);
        assert_eq!(
            app.palette_action_enabled("view.toggle_pane_collapse"),
            Err("Main pane cannot be collapsed".to_string())
        );
        app.focus_pane(PaneId::Workspace);
        assert_eq!(
            app.palette_action_enabled("view.toggle_pane_collapse"),
            Ok(())
        );
        assert_eq!(app.palette_action_enabled("view.toggle_zoom"), Ok(()));
    }

    #[test]
    fn ide_tiny_modal_fallback_rows_40x10_20x4_10x3_1x1_and_repeat_ignored() {
        let (flags, mut app) = ide_flags_app("ide-tiny-modal", &[("a.txt", "a")]);
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Delete), &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Delete { .. })));
        let text = buffer_text(&draw_at(&mut app, 40, 10));
        assert!(text.contains("Confirm"), "{text}");
        assert!(text.contains("delete a.txt?"), "{text}");
        assert!(app.confirm_ok_hit.is_some() && app.confirm_cancel_hit.is_some());
        for (w, h) in [(20, 4), (10, 3), (1, 1)] {
            let terminal = draw_at(&mut app, w, h);
            let text = buffer_text(&terminal);
            assert!(
                !text.contains("Confirm"),
                "popup unexpectedly fit at {w}x{h}:\n{text}"
            );
            if w >= 2 {
                let row = if w >= 10 {
                    row_text(&terminal, h - 1)
                } else {
                    row_text(&terminal, 0)
                };
                assert!(
                    row.trim().chars().any(|c| !c.is_whitespace()),
                    "no fallback modal row at {w}x{h}: {row:?}"
                );
            }
        }
        // Repeat Enter is ignored for Confirm; Press Enter confirms.
        let mut repeat_enter = key(KeyCode::Enter);
        repeat_enter.kind = KeyEventKind::Repeat;
        let _ = handle_key(&mut app, repeat_enter, &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Delete { .. })));
        assert!(root.join("a.txt").exists());
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.confirm.is_none());
        assert!(!root.join("a.txt").exists());
    }

    #[test]
    fn ide_delete_confirm_recursive_cancel_and_protected_ancestor_refused() {
        let (flags, mut app) = ide_flags_app(
            "ide-delete-protected",
            &[("tree/sub/f", "f"), ("proj/.git/HEAD", "ref")],
        );
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        app.files
            .as_mut()
            .unwrap()
            .set_expanded("tree", true)
            .unwrap();
        ide_focus_file(&mut app, "tree");
        let _ = handle_key(&mut app, key(KeyCode::Delete), &flags, 0);
        assert!(matches!(
            app.confirm,
            Some(ConfirmKind::Delete {
                recursive: true,
                ..
            })
        ));
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("recursive delete"), "{text}");
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.confirm.is_none());
        assert!(root.join("tree/sub/f").exists());
        let _ = handle_key(&mut app, key(KeyCode::Delete), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('y')), &flags, 0);
        assert!(!root.join("tree").exists());

        // Ancestor containing nested protected state cannot be deleted.
        let _ = handle_key(&mut app, key(KeyCode::Char('a')), &flags, 0);
        ide_focus_file(&mut app, "proj");
        let _ = handle_key(&mut app, key(KeyCode::Delete), &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Delete { .. })));
        let _ = handle_key(&mut app, key(KeyCode::Char('y')), &flags, 0);
        assert!(root.join("proj/.git/HEAD").exists());
        assert!(
            app.status.contains("protected"),
            "expected protected refusal, got {:?}",
            app.status
        );
    }

    type DragAction = (&'static str, Box<dyn Fn(&mut App)>);

    fn repeat_key(code: KeyCode) -> KeyEvent {
        let mut event = key(code);
        event.kind = KeyEventKind::Repeat;
        event
    }

    #[test]
    fn ide_complete_normal_workspace_files_main_logs_edit_keymaps() {
        let (flags, mut app) = ide_flags_app(
            "ide-keymaps",
            &[("a.txt", "alpha"), ("b.txt", "beta"), ("d/f.txt", "deep")],
        );
        let _ = draw_at(&mut app, 100, 30);
        // Workspace keys.
        let before = app.selection.clone();
        let _ = handle_key(&mut app, key(KeyCode::Char('j')), &flags, 0);
        assert_ne!(app.selection, before);
        let _ = handle_key(&mut app, key(KeyCode::Char('k')), &flags, 0);
        assert_eq!(app.selection, before);
        let _ = handle_key(&mut app, key(KeyCode::Char('/')), &flags, 0);
        assert!(app.filter_active);
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(!app.filter_active);
        // Files keys.
        app.focus_pane(PaneId::Files);
        let _ = draw_at(&mut app, 100, 30);
        app.files.as_mut().unwrap().set_expanded("d", true).unwrap();
        ide_focus_file(&mut app, "d/f.txt");
        let _ = handle_key(&mut app, key(KeyCode::Char('k')), &flags, 0);
        assert_eq!(app.selected_file_rel().as_deref(), Some("d"));
        let _ = handle_key(&mut app, key(KeyCode::Char('j')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('/')), &flags, 0);
        assert!(app.files_filter_active);
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(!app.files_filter_active);
        let _ = handle_key(&mut app, key(KeyCode::Char('a')), &flags, 0);
        assert!(app.show_all);
        let _ = handle_key(&mut app, key(KeyCode::Char('a')), &flags, 0);
        assert!(!app.show_all);
        // Main keys.
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert_eq!(app.focus, PaneId::Main);
        let wrap = app.main_wrap;
        let _ = handle_key(&mut app, key(KeyCode::Char('w')), &flags, 0);
        assert_eq!(app.main_wrap, !wrap);
        let _ = handle_key(&mut app, key(KeyCode::Char('j')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::PageDown), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::End), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Home), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert_eq!(app.focus, PaneId::Files);
        // Logs keys.
        app.focus_pane(PaneId::Logs);
        for i in 0..30 {
            app.logs.push(format!("line-{i}"));
        }
        app.logs.ensure_layout(60, true);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(&mut app, key(KeyCode::Char('k')), &flags, 0);
        assert!(!app.log_follow);
        let _ = handle_key(&mut app, key(KeyCode::Char('j')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('f')), &flags, 0);
        let wrap = app.log_wrap;
        let _ = handle_key(&mut app, key(KeyCode::Char('w')), &flags, 0);
        assert_eq!(app.log_wrap, !wrap);
        let _ = handle_key(&mut app, key(KeyCode::Char('x')), &flags, 0);
        assert_eq!(app.status, "action disabled: no running execution");
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.status.is_empty());
        let _ = handle_key(&mut app, key(KeyCode::PageUp), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::PageDown), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Home), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::End), &flags, 0);
        // Execution key from Workspace starts target build.
        app.focus_pane(PaneId::Workspace);
        app.set_selection(
            Selection::Node(NodeKey::new(NodeKind::Target, "alpha")),
            &flags,
        );
        let _ = handle_key(&mut app, key(KeyCode::Char('b')), &flags, 0);
        let job = app.running.as_ref().expect("build started");
        assert_eq!(job.verb, "build");
        drain_running(&mut app);
    }

    #[test]
    fn ide_ctrl_e_z_h_collapse_zoom_and_fallback_layout_status() {
        let (flags, mut app) = ide_flags_app("ide-controls", &[("a.txt", "a")]);
        let _ = draw_at(&mut app, 100, 30);
        let ctrl = |ch: char| key_event(KeyCode::Char(ch), KeyModifiers::CONTROL);
        let _ = handle_key(&mut app, ctrl('e'), &flags, 0);
        assert!(app.edit_enabled);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("edit:on"), "{text}");
        let _ = handle_key(&mut app, key(KeyCode::Char('h')), &flags, 0);
        assert!(app.panel.is_collapsed(PaneId::Workspace));
        assert_eq!(app.focus, PaneId::Files);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("Workspace [collapsed]"), "{text}");
        // z zooms the focused pane and restores on the next z.
        let _ = handle_key(&mut app, key(KeyCode::Char('z')), &flags, 0);
        assert_eq!(app.panel.zoomed, Some(PaneId::Files));
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("zoom:Files"), "{text}");
        let _ = handle_key(&mut app, key(KeyCode::Char('z')), &flags, 0);
        assert_eq!(app.panel.zoomed, None);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("zoom:none"), "{text}");
        assert!(text.contains("Workspace [collapsed]"), "{text}");
        // h collapses Files too -> sidebar rail, focus Main.
        let _ = handle_key(&mut app, key(KeyCode::Char('h')), &flags, 0);
        assert!(app.panel.sidebar_both_collapsed());
        assert_eq!(app.focus, PaneId::Main);
        let _ = draw_at(&mut app, 100, 30);
        assert_eq!(
            app.last_layout.as_ref().unwrap().rail,
            Some(Rect::new(0, 3, 1, 25))
        );
        // Focus a rail pane via Tab cycle and expand with Enter.
        app.focus_pane(PaneId::Workspace);
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(!app.panel.is_collapsed(PaneId::Workspace));
        assert_eq!(app.focus, PaneId::Workspace);
        // h on Main refuses with a status reason and palette reason.
        app.focus_pane(PaneId::Main);
        let _ = handle_key(&mut app, key(KeyCode::Char('h')), &flags, 0);
        assert_eq!(app.status, "action disabled: Main pane cannot be collapsed");
        assert_eq!(
            app.palette_action_enabled("view.toggle_pane_collapse"),
            Err("Main pane cannot be collapsed".to_string())
        );
        // Logs collapse/expand round-trip.
        app.focus_pane(PaneId::Logs);
        let _ = handle_key(&mut app, key(KeyCode::Char('h')), &flags, 0);
        assert!(app.panel.is_collapsed(PaneId::Logs));
        assert_eq!(app.focus, PaneId::Main);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("Logs (0 lines) [collapsed]"), "{text}");
        app.focus_pane(PaneId::Logs);
        let _ = handle_key(&mut app, key(KeyCode::Char(' ')), &flags, 0);
        assert!(!app.panel.is_collapsed(PaneId::Logs));
        assert_eq!(app.focus, PaneId::Logs);

        // Fallback modes reject layout controls with status reason but keep Ctrl-E.
        let _ = draw_at(&mut app, 70, 20);
        assert_eq!(app.current_layout_mode(), LayoutMode::Compact);
        app.focus_pane(PaneId::Workspace);
        for code in [key(KeyCode::Char('z')), key(KeyCode::Char('h'))] {
            app.status.clear();
            let _ = handle_key(&mut app, code, &flags, 0);
            assert_eq!(
                app.status,
                "action disabled: layout controls require wide layout"
            );
        }
        assert_eq!(
            app.palette_action_enabled("view.toggle_zoom"),
            Err("layout controls require wide layout".to_string())
        );
        assert_eq!(
            app.palette_action_enabled("view.toggle_pane_collapse"),
            Err("layout controls require wide layout".to_string())
        );
        let _ = handle_key(&mut app, ctrl('e'), &flags, 0);
        assert!(!app.edit_enabled);
    }

    #[test]
    fn files_keys_expand_open_new_folder_rename_delete_showall_edit_semantics() {
        let (flags, mut app) = ide_flags_app(
            "ide-files-keys",
            &[("d/f.txt", "f"), ("root.txt", "r"), (".hidden", "h")],
        );
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        app.focus_pane(PaneId::Files);
        ide_focus_file(&mut app, "d");
        let _ = handle_key(&mut app, key(KeyCode::Right), &flags, 0);
        assert!(app.files.as_ref().unwrap().is_expanded("d"));
        assert!(app
            .files
            .as_ref()
            .unwrap()
            .rows()
            .iter()
            .any(|r| r.rel == "d/f.txt"));
        let _ = handle_key(&mut app, key(KeyCode::Left), &flags, 0);
        assert!(!app.files.as_ref().unwrap().is_expanded("d"));
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.files.as_ref().unwrap().is_expanded("d"));
        ide_focus_file(&mut app, "d/f.txt");
        let _ = handle_key(&mut app, key(KeyCode::Char(' ')), &flags, 0);
        assert_eq!(app.focus, PaneId::Main);
        assert_eq!(app.main_view, MainView::File("d/f.txt".into()));
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert_eq!(app.focus, PaneId::Files);
        // New folder.
        ide_focus_file(&mut app, "d/f.txt");
        let _ = handle_key(&mut app, key(KeyCode::Char('N')), &flags, 0);
        assert!(matches!(
            app.file_prompt,
            Some(FilePrompt::NewFolder { .. })
        ));
        ide_type_prompt(&mut app, &flags, "sub");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(root.join("d/sub").is_dir());
        assert_eq!(app.selected_file_rel().as_deref(), Some("d/sub"));
        // New file draft then save.
        let _ = handle_key(&mut app, key(KeyCode::Char('n')), &flags, 0);
        ide_type_prompt(&mut app, &flags, "x.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('z')), &flags, 0);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('s'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert_eq!(
            std::fs::read_to_string(root.join("d/sub/x.txt")).unwrap(),
            "z"
        );
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.edit.is_none());
        // Rename and delete selected file.
        app.focus_pane(PaneId::Files);
        ide_focus_file(&mut app, "d/f.txt");
        let _ = handle_key(&mut app, key(KeyCode::F(2)), &flags, 0);
        ide_type_prompt(&mut app, &flags, "g.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(root.join("d/g.txt").exists());
        ide_focus_file(&mut app, "d/g.txt");
        let _ = handle_key(&mut app, key(KeyCode::Delete), &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Delete { .. })));
        let _ = handle_key(&mut app, key(KeyCode::Char('y')), &flags, 0);
        assert!(!root.join("d/g.txt").exists());
        // Show all and edit.
        let _ = handle_key(&mut app, key(KeyCode::Char('a')), &flags, 0);
        assert!(app.show_all);
        ide_focus_file(&mut app, ".hidden");
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        assert!(app.edit.is_some());
    }

    #[test]
    fn main_escape_precedence_and_edit_enter() {
        let (flags, mut app) = ide_flags_app("ide-esc-enter", &[("a.txt", "line")]);
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert_eq!(app.focus, PaneId::Main);
        app.set_status_info("stored");
        app.apply_filter_query("alpha".into());
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.filter_query.is_empty());
        assert_eq!(app.focus, PaneId::Main);
        assert_eq!(app.status, "stored");
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert_eq!(app.focus, PaneId::Files);
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.status.is_empty());
        // Edit Enter inserts a newline.
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::End), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        for ch in "next".chars() {
            let _ = handle_key(&mut app, key(KeyCode::Char(ch)), &flags, 0);
        }
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('s'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert_eq!(
            std::fs::read_to_string(root.join("a.txt")).unwrap(),
            "line\nnext"
        );
    }

    #[test]
    fn edit_mode_owns_text_blocks_help_palette_filter_layout_execution_and_control_keys() {
        let (flags, mut app) = ide_flags_app("ide-edit-owns", &[("a.txt", "start")]);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::End), &flags, 0);
        let typed = "?:/btprcnNajkhlwqxe";
        for ch in typed.chars() {
            let _ = handle_key(&mut app, key(KeyCode::Char(ch)), &flags, 0);
        }
        let edit_text = app.edit.as_ref().unwrap().text();
        assert_eq!(edit_text, format!("start{typed}"));
        assert!(
            !app.help_open && !app.palette_open && !app.filter_active && !app.files_filter_active
        );
        assert!(app.edit.is_some());
        assert_eq!(app.focus, PaneId::Main);
        assert!(app.running.is_none());
        let panel = app.panel;
        let enabled = app.edit_enabled;
        let logs = app.logs.len();
        for code in [
            key_event(KeyCode::Char('b'), KeyModifiers::CONTROL),
            key_event(KeyCode::Char('j'), KeyModifiers::CONTROL),
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            key_event(KeyCode::Char('p'), KeyModifiers::CONTROL),
            key_event(KeyCode::Char('r'), KeyModifiers::CONTROL),
            key(KeyCode::F(5)),
            key(KeyCode::F(2)),
        ] {
            let _ = handle_key(&mut app, code, &flags, 0);
        }
        assert_eq!(app.panel, panel);
        assert_eq!(app.edit_enabled, enabled);
        assert_eq!(app.logs.len(), logs);
        assert_eq!(app.edit.as_ref().unwrap().text(), format!("start{typed}"));
        assert_eq!(app.input_mode(), InputMode::Edit);
        // Tab inserts two spaces.
        let _ = handle_key(&mut app, key(KeyCode::Tab), &flags, 0);
        assert!(app.edit.as_ref().unwrap().text().ends_with("  "));
    }

    #[test]
    fn edit_ctrl_s_ctrl_z_ctrl_y_escape_and_normal_ctrl_z_help_palette_filter_suspend() {
        let (flags, mut app) = ide_flags_app("ide-edit-save-undo", &[("a.txt", "one")]);
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::End), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('X')), &flags, 0);
        assert_eq!(app.edit.as_ref().unwrap().text(), "oneX");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('z'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert_eq!(app.edit.as_ref().unwrap().text(), "one");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('y'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert_eq!(app.edit.as_ref().unwrap().text(), "oneX");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('s'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "oneX");
        assert!(!app.edit.as_ref().unwrap().is_dirty());
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.edit.is_none());
        // Normal Ctrl-Z suspends; Help/Palette/Filter retain suspend.
        for mode in ["normal", "help", "palette", "filter"] {
            let mut app = sample_app();
            match mode {
                "help" => app.open_help(),
                "palette" => app.open_palette(),
                "filter" => app.open_filter(),
                _ => {}
            }
            assert_eq!(
                handle_key(
                    &mut app,
                    key_event(KeyCode::Char('z'), KeyModifiers::CONTROL),
                    &flags,
                    0
                ),
                KeyOutcome::Suspend,
                "mode {mode}"
            );
        }
    }

    #[test]
    fn repeat_normal_commands_ignored_nav_repeat_allowed_modals_ignore_repeat_edit_text_repeat() {
        let (flags, mut app) = ide_flags_app("ide-repeat", &[("a.txt", "abc")]);
        let _ = draw_at(&mut app, 100, 30);
        let before = app.selection.clone();
        let _ = handle_key(&mut app, repeat_key(KeyCode::Char('j')), &flags, 0);
        assert_ne!(app.selection, before);
        let _ = handle_key(&mut app, repeat_key(KeyCode::Char('k')), &flags, 0);
        assert_eq!(app.selection, before);
        for code in [KeyCode::Char('q'), KeyCode::Char('b'), KeyCode::Char('?')] {
            let _ = handle_key(&mut app, repeat_key(code), &flags, 0);
        }
        assert!(app.running.is_none());
        assert!(!app.help_open);
        app.focus_pane(PaneId::Files);
        let _ = handle_key(&mut app, repeat_key(KeyCode::F(2)), &flags, 0);
        assert!(app.file_prompt.is_none());
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        // Prompt ignores repeat keys.
        app.request_file_op(FileOpKind::RenamePrompt("a.txt".into()), &flags, 0);
        assert!(app.file_prompt.is_some());
        ide_type_prompt(&mut app, &flags, "b.txt");
        let _ = handle_key(&mut app, repeat_key(KeyCode::Enter), &flags, 0);
        assert!(app.file_prompt.is_some());
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.file_prompt.is_none());
        // Edit repeat: text/backspace allowed; Ctrl-S/Z/Y/Esc/Ctrl-C ignored.
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::End), &flags, 0);
        let _ = handle_key(&mut app, repeat_key(KeyCode::Char('a')), &flags, 0);
        assert_eq!(app.edit.as_ref().unwrap().text(), "abca");
        let _ = handle_key(&mut app, repeat_key(KeyCode::Backspace), &flags, 0);
        assert_eq!(app.edit.as_ref().unwrap().text(), "abc");
        let _ = handle_key(&mut app, key(KeyCode::Char('b')), &flags, 0);
        let before_save = app.edit.as_ref().unwrap().text();
        for code in [
            key_event(KeyCode::Char('s'), KeyModifiers::CONTROL),
            key_event(KeyCode::Char('z'), KeyModifiers::CONTROL),
            key_event(KeyCode::Char('y'), KeyModifiers::CONTROL),
            key_event(KeyCode::Char('c'), KeyModifiers::CONTROL),
        ] {
            let mut ev = code;
            ev.kind = KeyEventKind::Repeat;
            let _ = handle_key(&mut app, ev, &flags, 0);
        }
        assert_eq!(app.edit.as_ref().unwrap().text(), before_save);
        assert!(app.edit.as_ref().unwrap().is_dirty());
        assert!(app.confirm.is_none());
        let _ = handle_key(&mut app, repeat_key(KeyCode::Esc), &flags, 0);
        assert!(app.edit.is_some());
        assert!(app.confirm.is_none());
    }

    #[test]
    fn execution_context_focus_and_selection_verb_reasons_shared_by_keys_palette_footer() {
        let (flags, mut app) = ide_flags_app("ide-exec-ctx", &[("a.txt", "a")]);
        let _ = draw_at(&mut app, 100, 30);
        app.set_selection(
            Selection::Node(NodeKey::new(NodeKind::Target, "alpha")),
            &flags,
        );
        assert!(execution_context(&app).is_ok());
        assert_eq!(app.palette_action_enabled("target.build"), Ok(()));
        for pane in [PaneId::Files, PaneId::Logs] {
            app.focus_pane(pane);
            assert_eq!(
                execution_context(&app),
                Err("execution needs a Workspace target")
            );
            assert_eq!(
                app.palette_action_enabled("target.build"),
                Err("execution needs a Workspace target".to_string())
            );
            app.status.clear();
            let _ = handle_key(&mut app, key(KeyCode::Char('b')), &flags, 0);
            assert_eq!(
                app.status,
                "action disabled: execution needs a Workspace target"
            );
            assert!(app.running.is_none());
            app.status.clear();
            app.activate_footer_action(FooterAction::Action("target.build"), &flags, 0);
            assert_eq!(
                app.status,
                "action disabled: execution needs a Workspace target"
            );
            assert!(app.running.is_none());
        }
        app.focus_pane(PaneId::Main);
        app.main_view = MainView::File("a.txt".into());
        assert_eq!(
            execution_context(&app),
            Err("execution needs a Workspace target")
        );
        app.main_view = MainView::Details;
        assert!(execution_context(&app).is_ok());
        assert_eq!(app.palette_action_enabled("target.build"), Ok(()));

        // Task selection: only run is allowed.
        app.focus_pane(PaneId::Workspace);
        app.set_selection(
            Selection::Node(NodeKey::new(NodeKind::Task, "build")),
            &flags,
        );
        assert_eq!(
            app.palette_action_enabled("target.build"),
            Err("task supports run only (r)".to_string())
        );
        app.status.clear();
        let _ = handle_key(&mut app, key(KeyCode::Char('b')), &flags, 0);
        assert_eq!(app.status, "action disabled: task supports run only (r)");
        assert!(app.running.is_none());
        app.status.clear();
        app.activate_footer_action(FooterAction::Action("target.build"), &flags, 0);
        assert_eq!(app.status, "action disabled: task supports run only (r)");
        assert_eq!(app.palette_action_enabled("task.run"), Ok(()));

        // Config node read-only, section no target, reference reason.
        let mut config = config_app();
        config.set_selection(Selection::Node(NodeKey::new(NodeKind::Env, "dev")), &flags);
        assert_eq!(
            config.palette_action_enabled("target.build"),
            Err("read-only config node selected".to_string())
        );
        config.status.clear();
        let _ = handle_key(&mut config, key(KeyCode::Char('b')), &flags, 0);
        assert_eq!(
            config.status,
            "action disabled: read-only config node selected"
        );
        config.status.clear();
        config.activate_footer_action(FooterAction::Action("target.build"), &flags, 0);
        assert_eq!(
            config.status,
            "action disabled: read-only config node selected"
        );

        app.set_selection(Selection::Section(NodeKind::Target), &flags);
        assert_eq!(
            app.palette_action_enabled("target.build"),
            Err("no target selected".to_string())
        );
        app.status.clear();
        let _ = handle_key(&mut app, key(KeyCode::Char('b')), &flags, 0);
        assert_eq!(app.status, "action disabled: no target selected");
        app.set_selection(
            Selection::Reference {
                from: NodeKey::new(NodeKind::Target, "alpha"),
                group: RefGroup::Needs,
                raw: "target:beta".into(),
            },
            &flags,
        );
        assert_eq!(
            app.palette_action_enabled("target.build"),
            Err("reference row not executable (Enter jumps)".to_string())
        );
        app.status.clear();
        let _ = handle_key(&mut app, key(KeyCode::Char('b')), &flags, 0);
        assert_eq!(
            app.status,
            "action disabled: reference row not executable (Enter jumps)"
        );
    }

    #[test]
    fn ide_mouse_edit_swallow_confirm_prompt_buttons_swallow_hidden_rect_wheel_scrollbar_cancel() {
        let long: String = (0..80).map(|i| format!("line-{i}\n")).collect();
        let (flags, mut app) = ide_flags_app("ide-mouse", &[("a.txt", &long), ("b.txt", "b")]);
        let root = ide_root(&flags);
        let _ = draw_at(&mut app, 100, 30);
        let palette_hit = app
            .footer_hits
            .iter()
            .find(|hit| hit.action == FooterAction::Palette)
            .copied()
            .expect("palette footer hit");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        assert_eq!(app.focus, PaneId::Main);
        let selection_before = app.selection.clone();
        handle_mouse_at(
            &mut app,
            mouse_event(MouseEventKind::Down(MouseButton::Left), 2, 5),
            &flags,
            0,
        );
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
        assert!(!app.palette_open);
        assert_eq!(app.focus, PaneId::Main);
        assert_eq!(app.selection, selection_before);
        assert!(app.edit.is_some());
        let _ = draw_at(&mut app, 100, 30);
        let layout = app.last_layout.clone().unwrap();
        let main_inner = layout.inner_pane(PaneId::Main);
        let log_inner = layout.inner_pane(PaneId::Logs);
        let before_scroll = app.main_scroll;
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::ScrollDown,
                main_inner.x + 2,
                main_inner.y + 2,
            ),
            &flags,
            0,
        );
        assert!(app.main_scroll > before_scroll);
        let scrolled = app.main_scroll;
        handle_mouse_at(
            &mut app,
            mouse_event(MouseEventKind::ScrollDown, log_inner.x + 2, log_inner.y + 2),
            &flags,
            0,
        );
        assert_eq!(app.main_scroll, scrolled);
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.edit.is_none());

        // Confirm popup buttons and outside-click swallow.
        ide_focus_file(&mut app, "b.txt");
        let _ = handle_key(&mut app, key(KeyCode::Delete), &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Delete { .. })));
        let _ = draw_at(&mut app, 100, 30);
        handle_mouse_at(
            &mut app,
            mouse_event(MouseEventKind::Down(MouseButton::Left), 40, 4),
            &flags,
            0,
        );
        handle_mouse_at(
            &mut app,
            mouse_event(MouseEventKind::ScrollDown, 40, 4),
            &flags,
            0,
        );
        assert!(matches!(app.confirm, Some(ConfirmKind::Delete { .. })));
        let cancel = app.confirm_cancel_hit.expect("cancel button");
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                cancel.x + 1,
                cancel.y,
            ),
            &flags,
            0,
        );
        assert!(app.confirm.is_none());
        assert!(root.join("b.txt").exists());
        let _ = handle_key(&mut app, key(KeyCode::Delete), &flags, 0);
        let _ = draw_at(&mut app, 100, 30);
        let ok = app.confirm_ok_hit.expect("confirm button");
        handle_mouse_at(
            &mut app,
            mouse_event(MouseEventKind::Down(MouseButton::Left), ok.x + 1, ok.y),
            &flags,
            0,
        );
        assert!(app.confirm.is_none());
        assert!(!root.join("b.txt").exists());

        // Prompt swallows outside and inside clicks but keeps keyboard input.
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::F(2)), &flags, 0);
        assert!(app.file_prompt.is_some());
        let _ = draw_at(&mut app, 100, 30);
        let geom = app.modal_popup.expect("prompt popup");
        handle_mouse_at(
            &mut app,
            mouse_event(MouseEventKind::Down(MouseButton::Left), 2, 4),
            &flags,
            0,
        );
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                geom.inner.x + 1,
                geom.inner.y,
            ),
            &flags,
            0,
        );
        assert!(app.file_prompt.is_some());
        ide_type_prompt(&mut app, &flags, "c.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(root.join("c.txt").exists());

        // Hidden zoom sibling rects: clicking the old Main area hits Logs when Logs is zoomed.
        app.focus_pane(PaneId::Logs);
        app.toggle_zoom();
        let _ = draw_at(&mut app, 100, 30);
        app.focus_pane(PaneId::Workspace);
        handle_mouse_at(
            &mut app,
            mouse_event(MouseEventKind::Down(MouseButton::Left), 40, 6),
            &flags,
            0,
        );
        assert_eq!(app.focus, PaneId::Logs);

        // Scrollbar drag cancellation matrix.
        let mut many = many_targets_app(31);
        let _ = draw_at(&mut many, 100, 30);
        let seed = |app: &mut App| {
            app.scroll_drag = Some(ScrollDrag {
                pane: PaneId::Workspace,
                grab_offset: 1,
            });
        };
        let actions: Vec<DragAction> = vec![
            ("show-all", Box::new(|a| a.toggle_show_all())),
            (
                "edit-gate",
                Box::new(|a| a.toggle_edit_gate(&Flags::default(), 0)),
            ),
            ("logs", Box::new(|a| a.toggle_logs())),
            ("zoom", Box::new(|a| a.toggle_zoom())),
            (
                "collapse",
                Box::new(|a| a.toggle_pane_collapse(PaneId::Logs)),
            ),
            ("main-wrap", Box::new(|a| a.toggle_main_wrap())),
            ("palette", Box::new(|a| a.open_palette())),
            ("resize", Box::new(|a| a.on_resize())),
            (
                "selection",
                Box::new(|a| {
                    a.set_selection(
                        Selection::Node(NodeKey::new(NodeKind::Target, "target-0")),
                        &Flags::default(),
                    )
                }),
            ),
            ("confirm", Box::new(|a| a.open_delete_confirm("x"))),
            ("log-follow", Box::new(|a| a.toggle_log_follow())),
            ("refresh", Box::new(|a| a.refresh_files())),
        ];
        for (label, action) in actions {
            seed(&mut many);
            action(&mut many);
            assert!(
                many.scroll_drag.is_none(),
                "scrollbar drag survived {label}"
            );
            many.confirm = None;
            many.palette_open = false;
            many.help_open = false;
            many = many_targets_app(31);
            let _ = draw_at(&mut many, 100, 30);
        }
    }

    #[test]
    fn ide_mouse_files_click_expands_and_collapses_directories() {
        let (_flags, mut app) = ide_flags_app(
            "ide-mouse-files",
            &[("d/sub/f.txt", "f"), ("root.txt", "r")],
        );
        let _ = draw_at(&mut app, 100, 30);
        app.focus_pane(PaneId::Files);
        let _ = draw_at(&mut app, 100, 30);
        let layout = app.last_layout.clone().unwrap();
        let inner = layout.inner_pane(PaneId::Files);

        // Row 0 is directory `d` (directories sort before files).
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                inner.x + 1,
                inner.y,
            ),
            &Flags::default(),
            0,
        );
        assert!(app.files.as_ref().unwrap().is_expanded("d"));
        assert_eq!(app.selected_file_rel().as_deref(), Some("d"));
        assert!(app
            .filtered_file_indices()
            .iter()
            .any(|idx| app.files.as_ref().unwrap().rows()[*idx].rel == "d/sub"));
        let _ = draw_at(&mut app, 100, 30);
        let layout = app.last_layout.clone().unwrap();
        let inner = layout.inner_pane(PaneId::Files);

        // Row 1 is directory `d/sub`; clicking expands it.
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                inner.x + 3,
                inner.y + 1,
            ),
            &Flags::default(),
            0,
        );
        assert!(app.files.as_ref().unwrap().is_expanded("d/sub"));
        assert!(app
            .filtered_file_indices()
            .iter()
            .any(|idx| app.files.as_ref().unwrap().rows()[*idx].rel == "d/sub/f.txt"));
        let _ = draw_at(&mut app, 100, 30);
        let layout = app.last_layout.clone().unwrap();
        let inner = layout.inner_pane(PaneId::Files);

        // Clicking `d/sub` again collapses it; clicking `d` collapses root.
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                inner.x + 3,
                inner.y + 1,
            ),
            &Flags::default(),
            0,
        );
        assert!(!app.files.as_ref().unwrap().is_expanded("d/sub"));
        assert!(!app
            .filtered_file_indices()
            .iter()
            .any(|idx| app.files.as_ref().unwrap().rows()[*idx].rel == "d/sub/f.txt"));
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                inner.x + 1,
                inner.y,
            ),
            &Flags::default(),
            0,
        );
        assert!(!app.files.as_ref().unwrap().is_expanded("d"));
        assert!(!app
            .filtered_file_indices()
            .iter()
            .any(|idx| app.files.as_ref().unwrap().rows()[*idx].rel == "d/sub"));

        // Clicking a regular file selects it but does not toggle any directory.
        let row = app
            .filtered_file_indices()
            .iter()
            .position(|idx| app.files.as_ref().unwrap().rows()[*idx].rel == "root.txt")
            .unwrap();
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                inner.x + 1,
                inner.y + row as u16,
            ),
            &Flags::default(),
            0,
        );
        assert_eq!(app.selected_file_rel().as_deref(), Some("root.txt"));
        assert!(!app.files.as_ref().unwrap().is_expanded("d"));
    }

    #[test]
    fn ide_files_double_click_opens_preview_in_main() {
        let (flags, mut app) = ide_flags_app("ide-files-dblclick", &[("a.txt", "hello")]);
        let _ = draw_at(&mut app, 100, 30);
        app.focus_pane(PaneId::Files);
        let _ = draw_at(&mut app, 100, 30);
        let layout = app.last_layout.clone().unwrap();
        let inner = layout.inner_pane(PaneId::Files);
        let row = app
            .filtered_file_indices()
            .iter()
            .position(|idx| app.files.as_ref().unwrap().rows()[*idx].rel == "a.txt")
            .unwrap() as u16;
        let x = inner.x + 2;
        let y = inner.y + row;
        handle_mouse_at(
            &mut app,
            mouse_event(MouseEventKind::Down(MouseButton::Left), x, y),
            &flags,
            100,
        );
        assert_eq!(app.focus, PaneId::Files);
        assert_eq!(app.main_view, MainView::Details);
        assert!(app.files_last_click.is_some());
        handle_mouse_at(
            &mut app,
            mouse_event(MouseEventKind::Down(MouseButton::Left), x, y),
            &flags,
            260,
        );
        assert_eq!(app.focus, PaneId::Main);
        assert_eq!(app.main_view, MainView::File("a.txt".into()));
        assert!(app.files_last_click.is_none());
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        let sep = host_link_separator(false);
        assert!(text.contains(&format!("▸ Preview:{sep}a.txt")), "{text}");
        assert!(text.contains("hello"), "{text}");

        // A slow second click is not a double-click and does not open Main.
        let (flags, mut app) = ide_flags_app("ide-files-slow-click", &[("a.txt", "hello")]);
        let _ = draw_at(&mut app, 100, 30);
        app.focus_pane(PaneId::Files);
        let _ = draw_at(&mut app, 100, 30);
        let layout = app.last_layout.clone().unwrap();
        let inner = layout.inner_pane(PaneId::Files);
        let row = app
            .filtered_file_indices()
            .iter()
            .position(|idx| app.files.as_ref().unwrap().rows()[*idx].rel == "a.txt")
            .unwrap() as u16;
        for now in [100u64, 700u64] {
            handle_mouse_at(
                &mut app,
                mouse_event(
                    MouseEventKind::Down(MouseButton::Left),
                    inner.x + 2,
                    inner.y + row,
                ),
                &flags,
                now,
            );
        }
        assert_eq!(app.focus, PaneId::Files);
        assert_eq!(app.main_view, MainView::Details);
    }

    #[test]
    fn ide_details_action_bar_mouse_keyboard_clean_and_compact() {
        let (flags, mut app) = ide_flags_app("ide-details-actions", &[("a.txt", "hello")]);
        app.focus_pane(PaneId::Main);
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        for token in ["[Build b]", "[Test t]", "[Pack p]", "[Run r]", "[Clean c]"] {
            assert!(text.contains(token), "missing {token:?} in:\n{text}");
        }
        assert_eq!(
            app.detail_action_hits
                .iter()
                .map(|hit| hit.action_id)
                .collect::<Vec<_>>(),
            vec![
                "target.build",
                "target.test",
                "target.pack",
                "target.run",
                "target.clean",
            ]
        );
        let main_inner = app.last_layout.as_ref().unwrap().inner_pane(PaneId::Main);
        assert!(app
            .detail_action_hits
            .iter()
            .all(|hit| hit.rect.y == main_inner.y && hit.rect.height == 1));
        assert_eq!(app.details_action_focus, None);
        let _ = handle_key(&mut app, key(KeyCode::Right), &flags, 0);
        assert_eq!(app.details_action_focus, Some(0));
        let _ = handle_key(&mut app, key(KeyCode::Right), &flags, 0);
        assert_eq!(app.details_action_focus, Some(1));
        let _ = handle_key(&mut app, key(KeyCode::Left), &flags, 0);
        assert_eq!(app.details_action_focus, Some(0));
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert_eq!(app.details_action_focus, None);
        assert_eq!(app.focus, PaneId::Main);
        let _ = handle_key(&mut app, key(KeyCode::Left), &flags, 0);
        assert_eq!(app.details_action_focus, Some(4));
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Clean { .. })));
        assert!(app.running.is_none());
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.confirm.is_none());
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert_eq!(app.details_action_focus, None);
        assert_eq!(app.focus, PaneId::Main);
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert_eq!(app.focus, PaneId::Workspace);

        app.focus_pane(PaneId::Main);
        let _ = draw_at(&mut app, 100, 30);
        let build = *app
            .detail_action_hits
            .iter()
            .find(|hit| hit.action_id == "target.build")
            .expect("build button");
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                build.rect.x + 1,
                build.rect.y,
            ),
            &flags,
            0,
        );
        assert_eq!(app.focus, PaneId::Main);
        assert_eq!(app.details_action_focus, Some(0));
        let job = app
            .running
            .as_ref()
            .expect("build started from mouse button");
        assert_eq!(job.verb, "build");
        assert_eq!(job.selector, "target:alpha");
        drain_running(&mut app);

        // Narrow layouts fall back to compact shortcut buttons and keep hit rects.
        let (_flags, mut compact) = ide_flags_app("ide-details-actions-compact", &[("a.txt", "x")]);
        compact.focus_pane(PaneId::Main);
        let text = buffer_text(&draw_at(&mut compact, 70, 20));
        for token in ["[b]", "[t]", "[p]", "[r]", "[c]"] {
            assert!(
                text.contains(token),
                "missing compact {token:?} in:\n{text}"
            );
        }
        assert!(!text.contains("[Build b]"), "{text}");
        assert_eq!(compact.detail_action_hits.len(), 5);
    }

    #[test]
    fn ide_details_action_bar_selection_matrix_running_disabled_and_cancel() {
        let flags = Flags::default();
        let mut app = config_app();
        app.set_selection(
            Selection::Node(NodeKey::new(NodeKind::Task, "build")),
            &flags,
        );
        app.focus_pane(PaneId::Main);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("[Run r]"), "{text}");
        assert!(!text.contains("[Build b]"), "{text}");
        assert_eq!(app.detail_action_hits.len(), 1);
        assert_eq!(app.detail_action_hits[0].action_id, "task.run");

        app.set_selection(Selection::Section(NodeKind::Target), &flags);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(!text.contains("[Build b]"), "{text}");
        assert!(app.detail_action_hits.is_empty());

        app.set_selection(Selection::Node(NodeKey::new(NodeKind::Env, "dev")), &flags);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("selector: env:dev"), "{text}");
        assert!(!text.contains("[Build b]"), "{text}");
        assert!(app.detail_action_hits.is_empty());

        let (_flags2, mut running) =
            ide_flags_app("ide-details-actions-running", &[("a.txt", "x")]);
        running.set_selection(
            Selection::Node(NodeKey::new(NodeKind::Target, "alpha")),
            &flags,
        );
        running.focus_pane(PaneId::Main);
        let (tx, rx) = mpsc::sync_channel::<UiEvent>(4);
        let _ = tx;
        running.running = Some(RunningJob {
            verb: "build",
            selector: "target:alpha".into(),
            node_key: Some(NodeKey::new(NodeKind::Target, "alpha")),
            rx: Some(rx),
            cancel: CancelState::default(),
            retry_signal: None,
            handle: None,
        });
        let text = buffer_text(&draw_at(&mut running, 100, 30));
        assert!(text.contains("[Cancel x]"), "{text}");
        for token in ["[Build b]", "[Test t]", "[Pack p]", "[Run r]", "[Clean c]"] {
            assert!(text.contains(token), "missing {token:?} in:\n{text}");
        }
        assert_eq!(running.detail_action_hits.len(), 6);
        let _ = handle_key(&mut running, key(KeyCode::Right), &flags, 0);
        assert_eq!(running.details_action_focus, Some(0));
        assert_eq!(running.status, "action disabled: execution already running");
        let _ = handle_key(&mut running, key(KeyCode::Enter), &flags, 0);
        assert!(running.running.is_some());
        for _ in 0..5 {
            let _ = handle_key(&mut running, key(KeyCode::Right), &flags, 0);
        }
        assert_eq!(running.details_action_focus, Some(5));
        let _ = handle_key(&mut running, key(KeyCode::Enter), &flags, 0);
        assert_eq!(running.status, "cancelling build target:alpha");
        running.running = None;
    }

    #[test]
    fn ide_target_actions_group_tree_selection_capability_and_mouse() {
        let flags = workspace_flags("ide-target-actions", "");
        let root = std::path::PathBuf::from(flags.manifest.clone().unwrap())
            .parent()
            .unwrap()
            .to_path_buf();
        std::fs::write(
            root.join("alpha.toml"),
            "[build]\ncommand = [\"/bin/true\"]\n",
        )
        .unwrap();
        let mut app = App::from_queries(
            &flags,
            &list_json(&["alpha", "beta"], &[]),
            Ok(sample_graph()),
        );
        app.ensure_selected_describe(&flags);
        let alpha = NodeKey::new(NodeKind::Target, "alpha");
        let beta = NodeKey::new(NodeKind::Target, "beta");
        assert_eq!(
            app.details
                .get(&alpha)
                .and_then(|result| result.as_ref().ok())
                .and_then(|info| info.verbs.clone()),
            Some(vec!["build".to_string()])
        );
        assert_eq!(app.palette_action_enabled("target.build"), Ok(()));
        assert_eq!(
            app.palette_action_enabled("target.test"),
            Err("adapter does not support verb `test`".to_string())
        );

        // Target rows are expandable; Actions starts collapsed.
        assert!(app
            .flatten_rows()
            .iter()
            .any(|row| row == &Row::Node(alpha.clone())));
        assert!(!app
            .flatten_rows()
            .iter()
            .any(|row| matches!(row, Row::ActionGroup { .. })));
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.node_expanded(&alpha));
        let rows = app.flatten_rows();
        assert!(rows.contains(&Row::ActionGroup {
            target: alpha.clone()
        }));
        assert!(!rows.iter().any(|row| matches!(row, Row::Action { .. })));
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("Actions"), "{text}");

        // Expand Actions: all five verbs show, unsupported ones marked disabled.
        let _ = handle_key(&mut app, key(KeyCode::Char('j')), &flags, 0);
        assert_eq!(
            app.selection,
            Selection::ActionGroup {
                target: alpha.clone()
            }
        );
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.actions_group_expanded(&alpha));
        let rows = app.flatten_rows();
        let action_ids: Vec<&str> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Action { target, action_id } if target == &alpha => Some(*action_id),
                _ => None,
            })
            .collect();
        assert_eq!(
            action_ids,
            vec![
                "target.build",
                "target.test",
                "target.pack",
                "target.run",
                "target.clean",
            ]
        );
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        for token in [
            "Build b",
            "Test t (disabled)",
            "Pack p (disabled)",
            "Run r (disabled)",
            "Clean c (disabled)",
        ] {
            assert!(text.contains(token), "missing {token:?}:\n{text}");
        }

        // Selecting disabled Test keeps parent target Details and highlights
        // the matching action-bar button; Enter/direct key report the reason.
        let _ = handle_key(&mut app, key(KeyCode::Char('j')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('j')), &flags, 0);
        assert_eq!(
            app.selection,
            Selection::TargetAction {
                target: alpha.clone(),
                action_id: "target.test",
            }
        );
        assert_eq!(
            app.status,
            "action disabled: adapter does not support verb `test`"
        );
        let terminal = draw_at(&mut app, 100, 30);
        let text = buffer_text(&terminal);
        assert!(text.contains("selector: target:alpha"), "{text}");
        let test_hit = *app
            .detail_action_hits
            .iter()
            .find(|hit| hit.action_id == "target.test")
            .expect("test action bar button");
        let cell = terminal
            .backend()
            .buffer()
            .cell((test_hit.rect.x + 1, test_hit.rect.y))
            .unwrap();
        assert!(cell.modifier.contains(Modifier::REVERSED), "highlighted");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.running.is_none());
        let _ = handle_key(&mut app, key(KeyCode::Char('t')), &flags, 0);
        assert!(app.running.is_none());
        assert_eq!(
            app.status,
            "action disabled: adapter does not support verb `test`"
        );

        // Build row Enter runs the parent target verb.
        let _ = handle_key(&mut app, key(KeyCode::Char('k')), &flags, 0);
        assert_eq!(
            app.selection,
            Selection::TargetAction {
                target: alpha.clone(),
                action_id: "target.build",
            }
        );
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        let job = app.running.as_ref().expect("build started from action row");
        assert_eq!(job.verb, "build");
        assert_eq!(job.selector, "target:alpha");
        drain_running(&mut app);

        // Mouse click on beta's Test row executes test target:beta.
        app.focus_pane(PaneId::Workspace);
        app.expanded.insert(alpha.clone(), false);
        app.set_selection(Selection::Node(beta.clone()), &flags);
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('j')), &flags, 0);
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.actions_group_expanded(&beta));
        assert_eq!(app.palette_action_enabled("target.test"), Ok(()));
        // Actions group row toggles on mouse click; Clean keeps confirmation.
        app.set_selection(
            Selection::ActionGroup {
                target: beta.clone(),
            },
            &flags,
        );
        app.outline_scroll = 0;
        let _ = draw_at(&mut app, 100, 30);
        let layout = app.last_layout.clone().unwrap();
        let inner = layout.inner_pane(PaneId::Workspace);
        let group_row_index = app
            .flatten_rows()
            .iter()
            .position(|row| matches!(row, Row::ActionGroup { target } if target == &beta))
            .unwrap();
        for expected_open in [false, true] {
            handle_mouse_at(
                &mut app,
                mouse_event(
                    MouseEventKind::Down(MouseButton::Left),
                    inner.x + 4,
                    inner.y + group_row_index as u16,
                ),
                &flags,
                0,
            );
            assert_eq!(app.actions_group_expanded(&beta), expected_open);
        }
        app.set_selection(
            Selection::TargetAction {
                target: beta.clone(),
                action_id: "target.clean",
            },
            &flags,
        );
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(matches!(app.confirm, Some(ConfirmKind::Clean { .. })));
        assert!(app.running.is_none());
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert!(app.confirm.is_none());

        app.outline_scroll = 0;
        let _ = draw_at(&mut app, 100, 30);
        let rows = app.flatten_rows();
        let test_row_index = rows
            .iter()
            .position(|row| {
                matches!(row, Row::Action { target, action_id } if target == &beta && *action_id == "target.test")
            })
            .unwrap();
        let layout = app.last_layout.clone().unwrap();
        let inner = layout.inner_pane(PaneId::Workspace);
        assert!(test_row_index < inner.height as usize);
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                inner.x + 6,
                inner.y + test_row_index as u16,
            ),
            &flags,
            0,
        );
        assert_eq!(
            app.selection,
            Selection::TargetAction {
                target: beta.clone(),
                action_id: "target.test",
            }
        );
        let job = app
            .running
            .as_ref()
            .expect("test started from action click");
        assert_eq!(job.verb, "test");
        assert_eq!(job.selector, "target:beta");
        drain_running(&mut app);
    }

    #[test]
    fn ide_logs_action_bar_mouse_keyboard_clear_follow_wrap_top_bottom_and_compact() {
        let flags = Flags::default();
        let mut app = sample_app();
        for i in 0..30 {
            app.logs.push(format!("line-{i}"));
        }
        app.focus_pane(PaneId::Logs);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        for token in [
            "[Clear l]",
            "[Follow f]",
            "[Wrap w]",
            "[Top g]",
            "[Bottom G]",
        ] {
            assert!(text.contains(token), "missing {token:?} in:\n{text}");
        }
        assert_eq!(
            app.log_action_hits
                .iter()
                .map(|hit| hit.action_id)
                .collect::<Vec<_>>(),
            vec![
                "logs.clear",
                "logs.toggle_follow",
                "logs.toggle_wrap",
                "logs.top",
                "logs.bottom",
            ]
        );
        let logs_inner = app.last_layout.as_ref().unwrap().inner_pane(PaneId::Logs);
        assert!(app
            .log_action_hits
            .iter()
            .all(|hit| hit.rect.y == logs_inner.y && hit.rect.height == 1));

        // Mouse clear resets the in-memory view and follow state.
        let clear = *app
            .log_action_hits
            .iter()
            .find(|hit| hit.action_id == "logs.clear")
            .expect("clear button");
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                clear.rect.x + 1,
                clear.rect.y,
            ),
            &flags,
            0,
        );
        assert_eq!(app.logs.len(), 0);
        assert_eq!(app.status, "logs cleared");
        assert!(app.log_follow);
        assert!(app.log_anchor.is_none());
        assert_eq!(app.focus, PaneId::Logs);
        let _ = draw_at(&mut app, 100, 30);
        let clear = *app
            .log_action_hits
            .iter()
            .find(|hit| hit.action_id == "logs.clear")
            .expect("clear button");
        handle_mouse_at(
            &mut app,
            mouse_event(
                MouseEventKind::Down(MouseButton::Left),
                clear.rect.x + 1,
                clear.rect.y,
            ),
            &flags,
            0,
        );
        assert_eq!(app.status, "action disabled: no logs to clear");
        assert_eq!(app.log_action_focus, Some(0));

        // Keyboard focus + Enter walks Clear/Follow/Wrap/Top/Bottom.
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert_eq!(app.log_action_focus, None);
        assert_eq!(app.focus, PaneId::Logs);
        for i in 0..30 {
            app.logs.push(format!("line-{i}"));
        }
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(&mut app, key(KeyCode::Right), &flags, 0);
        assert_eq!(app.log_action_focus, Some(0));
        let _ = handle_key(&mut app, key(KeyCode::Right), &flags, 0);
        assert_eq!(app.log_action_focus, Some(1));
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(!app.log_follow);
        let _ = handle_key(&mut app, key(KeyCode::Right), &flags, 0);
        assert_eq!(app.log_action_focus, Some(2));
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(!app.log_wrap);
        assert_eq!(app.status, "log wrap off");
        let _ = handle_key(&mut app, key(KeyCode::Right), &flags, 0);
        assert_eq!(app.log_action_focus, Some(3));
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(!app.log_follow);
        assert_eq!(app.log_anchor.unwrap().row_in_line, 0);
        let _ = handle_key(&mut app, key(KeyCode::Right), &flags, 0);
        assert_eq!(app.log_action_focus, Some(4));
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert!(app.log_follow);
        assert!(app.log_anchor.is_none());
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert_eq!(app.log_action_focus, None);
        assert_eq!(app.focus, PaneId::Logs);

        // Direct Logs keys: l clears, g/G jump top/bottom.
        let _ = handle_key(&mut app, key(KeyCode::Char('l')), &flags, 0);
        assert_eq!(app.logs.len(), 0);
        assert_eq!(app.status, "logs cleared");
        for i in 0..30 {
            app.logs.push(format!("line-{i}"));
        }
        let _ = draw_at(&mut app, 100, 30);
        let _ = handle_key(&mut app, key(KeyCode::Char('g')), &flags, 0);
        assert!(!app.log_follow);
        assert_eq!(app.log_anchor.unwrap().row_in_line, 0);
        let _ = handle_key(&mut app, key(KeyCode::Char('G')), &flags, 0);
        assert!(app.log_follow);
        assert!(app.log_anchor.is_none());

        // Narrow layouts use compact shortcut buttons.
        let mut compact = sample_app();
        compact.focus_pane(PaneId::Logs);
        let text = buffer_text(&draw_at(&mut compact, 70, 20));
        for token in ["[l]", "[f]", "[w]", "[g]", "[G]"] {
            assert!(
                text.contains(token),
                "missing compact {token:?} in:\n{text}"
            );
        }
        assert!(!text.contains("[Clear l]"), "{text}");
        assert_eq!(compact.log_action_hits.len(), 5);
    }

    #[test]
    fn ide_orca_guard_detection_uses_injected_six_markers() {
        let markers = [
            "ORCA_TERMINAL_HANDLE",
            "ORCA_PANE_KEY",
            "ORCA_APP_VERSION",
            "ORCA_VERSION",
            "ORCA_USER_DATA",
            "ORCA_WORKSPACE_ID",
        ];
        for marker in markers {
            assert!(
                orca_file_link_guard_from_vars(|key| key == marker),
                "{marker}"
            );
        }
        assert!(!orca_file_link_guard_from_vars(|_| false));
        assert!(orca_file_link_guard_from_vars(
            |key| key == "ORCA_TERMINAL_HANDLE"
        ));
        assert_eq!(
            orca_file_link_guard_from_env(),
            orca_file_link_guard_from_vars(|key| std::env::var_os(key).is_some())
        );
    }

    #[test]
    fn ide_orca_guard_renders_preview_and_edit_titles_with_compensated_width() {
        assert_eq!(display_width("\u{2800}"), 1);
        assert_eq!(display_width(" \u{2800}a.txt"), display_width("  a.txt"));
        assert_eq!(guarded_host_label("pixi.toml", true), "\u{2800}pixi.toml");
        assert_eq!(guarded_host_label("pixi.toml", false), "pixi.toml");
        let (flags, mut app) = ide_flags_app(
            "ide-orca-guard",
            &[
                ("a.txt", "hello"),
                ("pixi.toml", "x"),
                ("polyorch.lock", "y"),
                ("CMakeLists.txt", "z"),
                ("Makefile", "m"),
            ],
        );
        assert!(!app.orca_file_link_guard, "fixtures must not read host env");
        app.orca_file_link_guard = true;
        app.focus_pane(PaneId::Files);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        for name in [
            "a.txt",
            "pixi.toml",
            "polyorch.lock",
            "CMakeLists.txt",
            "Makefile",
        ] {
            assert!(
                text.contains(&format!("\u{2800}{name}")),
                "unguarded {name}: {text}"
            );
            assert_eq!(
                display_width(&format!(" \u{2800}{name}")),
                display_width(&format!("  {name}")),
                "guard must occupy one cell"
            );
        }
        assert!(text.contains(" \u{2800}a.txt"), "{text}");
        app.orca_file_link_guard = false;
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(!text.contains('\u{2800}'), "{text}");
        app.orca_file_link_guard = true;
        app.main_view = MainView::File("a.txt".into());
        app.focus_pane(PaneId::Main);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("Preview:\u{2800}a.txt"), "{text}");
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        app.start_edit_file("a.txt").unwrap();
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("Edit:\u{2800}a.txt"), "{text}");
    }

    #[test]
    fn footer_status_tokens_100x30_60x18_40x10_compact_and_palette_order_disabled_reasons() {
        let (flags, mut app) = ide_flags_app("ide-footer", &[("a.txt", "a"), (".h", "h")]);
        let _ = draw_at(&mut app, 100, 30);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        assert!(text.contains("ready focus:Workspace"), "{text}");
        assert!(text.contains("edit:off  all:off  zoom:none"), "{text}");
        for token in [
            "Tab focus",
            "Actions Ctrl-P",
            "? help",
            "q quit",
            "Build b",
            "Filter /",
            "mouse:on",
        ] {
            assert!(text.contains(token), "missing {token:?} at 100x30:\n{text}");
        }
        let text60 = buffer_text(&draw_at(&mut app, 60, 18));
        assert!(text60.contains("edit:off  all:off  zoom:none"), "{text60}");
        for token in ["Tab", "Files", "Acts", "?", "q", "m:on"] {
            assert!(
                text60.contains(token),
                "missing {token:?} at 60x18:\n{text60}"
            );
        }
        let text40 = buffer_text(&draw_at(&mut app, 40, 10));
        assert!(text40.contains("e:off a:off z:none"), "{text40}");
        for token in ["Tab", "Files", "Acts", "?", "q", "m:on"] {
            assert!(
                text40.contains(token),
                "missing {token:?} at 40x10:\n{text40}"
            );
        }

        // Palette order per focus.
        let _ = draw_at(&mut app, 100, 30);
        app.focus_pane(PaneId::Files);
        let ids: Vec<&str> = palette_visible_indices(&app, "")
            .into_iter()
            .map(|i| all_actions()[i].id)
            .collect();
        assert_eq!(
            &ids[..10],
            &[
                "files.open",
                "files.new",
                "files.new_folder",
                "files.rename",
                "files.delete",
                "files.edit",
                "files.toggle_show_all",
                "files.filter",
                "view.refresh",
                "help.show",
            ]
        );
        app.focus_pane(PaneId::Main);
        let ids: Vec<&str> = palette_visible_indices(&app, "")
            .into_iter()
            .map(|i| all_actions()[i].id)
            .collect();
        assert_eq!(
            &ids[..5],
            &[
                "main.toggle_wrap",
                "main.edit",
                "main.back",
                "view.filter",
                "view.refresh",
            ]
        );
        app.focus_pane(PaneId::Logs);
        let ids: Vec<&str> = palette_visible_indices(&app, "")
            .into_iter()
            .map(|i| all_actions()[i].id)
            .collect();
        assert_eq!(
            &ids[..6],
            &[
                "logs.clear",
                "logs.toggle_follow",
                "logs.toggle_wrap",
                "logs.top",
                "logs.bottom",
                "execution.cancel",
            ]
        );
        app.focus_pane(PaneId::Workspace);
        app.set_selection(
            Selection::Node(NodeKey::new(NodeKind::Target, "alpha")),
            &flags,
        );
        let ids: Vec<&str> = palette_visible_indices(&app, "")
            .into_iter()
            .map(|i| all_actions()[i].id)
            .collect();
        assert_eq!(
            &ids[..5],
            &[
                "target.build",
                "target.test",
                "target.pack",
                "target.run",
                "target.clean"
            ]
        );
        assert!(all_actions().iter().all(|action| {
            !matches!(
                action.id,
                "edit.save" | "edit.undo" | "edit.redo" | "edit.apply"
            )
        }));

        // Disabled reason strings.
        assert_eq!(app.palette_action_enabled("target.build"), Ok(()));
        app.focus_pane(PaneId::Logs);
        assert_eq!(
            app.palette_action_enabled("target.build"),
            Err("execution needs a Workspace target".to_string())
        );
        app.focus_pane(PaneId::Files);
        assert_eq!(
            app.palette_action_enabled("files.edit"),
            Err("editing is off (Ctrl-E)".to_string())
        );
        let _ = draw_at(&mut app, 70, 20);
        assert_eq!(
            app.palette_action_enabled("view.toggle_zoom"),
            Err("layout controls require wide layout".to_string())
        );
        app.focus_pane(PaneId::Workspace);
        app.set_selection(
            Selection::Node(NodeKey::new(NodeKind::Task, "build")),
            &flags,
        );
        assert_eq!(
            app.palette_action_enabled("target.build"),
            Err("task supports run only (r)".to_string())
        );
    }

    #[test]
    fn help_content_and_no_mouse_parity() {
        let help = help_content().join("\n");
        for token in [
            "Keybindings",
            "Workspace",
            "Files",
            "Main",
            "Logs",
            "Tab",
            "Ctrl-E",
            "Show all",
            "z toggles pane zoom",
            "h folds/expands focused tool pane",
            "click title buttons",
            "rail restores hidden sidebar",
            "Main is never collapsed",
            "protected",
            ".git",
            ".polyorch",
            ".pixi",
            "Ctrl-S",
            "Ctrl-Z",
            "Ctrl-Y",
            "dry-run",
            "frozen",
            "unsaved",
            "Action Palette",
            "copy-paste",
            "clipboard",
            "memory",
        ] {
            assert!(help.contains(token), "help missing {token:?}");
        }
        for forbidden in ["$EDITOR", "external editor", "copy/move/paste"] {
            assert!(!help.contains(forbidden), "help claims {forbidden:?}");
        }

        let (flags, mut app) = ide_flags_app("ide-no-mouse", &[("a.txt", "hello")]);
        app.mouse_requested = false;
        let _ = draw_at(&mut app, 100, 30);
        let text = buffer_text(&draw_at(&mut app, 100, 30));
        for token in ["Tab focus", "Actions Ctrl-P", "mouse:off (--no-mouse)"] {
            assert!(text.contains(token), "missing {token:?}:\n{text}");
        }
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
        assert!(!app.palette_open);
        // Complete keyboard flow remains available without mouse.
        let _ = handle_key(&mut app, key(KeyCode::Tab), &flags, 0);
        assert_eq!(app.focus, PaneId::Files);
        ide_focus_file(&mut app, "a.txt");
        let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
        assert_eq!(app.main_view, MainView::File("a.txt".into()));
        let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
        assert_eq!(app.focus, PaneId::Files);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('e'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
        assert!(app.edit.is_some());
        let _ = handle_key(&mut app, key(KeyCode::Char('!')), &flags, 0);
        let _ = handle_key(
            &mut app,
            key_event(KeyCode::Char('s'), KeyModifiers::CONTROL),
            &flags,
            0,
        );
        assert_eq!(
            std::fs::read_to_string(ide_root(&flags).join("a.txt")).unwrap(),
            "!hello"
        );
    }
}
