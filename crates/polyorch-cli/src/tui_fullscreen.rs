//! Full-screen interactive TUI frontend over the existing query and execution
//! engine. Terminal/session ownership and rendering live here; scheduling and
//! secret redaction stay in the CLI child engine.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::ffi::OsStr;
use std::io::{self, IsTerminal, Write};
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::{Frame, Terminal};
use serde_json::Value;
use unicode_width::UnicodeWidthChar;

use crate::tui::{render_error, sanitize_terminal_text};
use crate::tui_action::{
    action_def, action_verb, all_actions, target_action_ids, target_unsupported_verb_reason,
    ActionDef, TargetCapability,
};
use crate::tui_edit::EditSession;
use crate::tui_exec::{
    abort_active_child, cancel_running_child, run_with_mode_observer_options, signal_active_child,
    StreamSignalMode, TuiExecRequest,
};
use crate::tui_files::{is_protected_path, FilePreview, FileRow, FileRowKind, FileTree};
use crate::tui_layout::{
    layout_areas, normalize_focus, LayoutAreas, LayoutMode, PaneId, PanelState,
};
use crate::tui_terminal::{
    debug_hook_enabled, install_panic_hook, perform_suspend, report_suspend_error, RealOps,
    SignalGuard, SuspendOutcome, TerminalSession, IS_UI_THREAD, SUSPEND_REQUESTED,
    TERMINATE_REQUESTED,
};
use crate::{query_data, Flags};
use polyorch_core::event_log::{
    project_event, timestamp_token, LogKind, LogLink, LogLinkTarget, LogRecord, LogSegment,
    LogSeverity, LogStream, LogTone,
};
use polyorch_core::fs::WriteOutcome;

pub(crate) fn color_enabled(flag_no_color: bool, no_color_val: Option<&OsStr>) -> bool {
    if flag_no_color {
        return false;
    }
    !matches!(no_color_val, Some(value) if !value.is_empty())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum NodeKind {
    Target,
    Task,
    Device,
    Env,
    Deps,
    Exec,
}

impl NodeKind {
    fn prefix(self) -> &'static str {
        match self {
            NodeKind::Target => "target",
            NodeKind::Task => "task",
            NodeKind::Device => "device",
            NodeKind::Env => "env",
            NodeKind::Deps => "deps",
            NodeKind::Exec => "exec",
        }
    }

    fn title(self) -> &'static str {
        match self {
            NodeKind::Target => "Targets",
            NodeKind::Task => "Tasks",
            NodeKind::Device => "Devices",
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActionState {
    Idle,
    Queued,
    Running,
    Ok,
    Failed,
    Skipped,
    Cancelled,
    TimedOut,
    Stale,
}

impl ActionState {
    fn label(self) -> &'static str {
        match self {
            ActionState::Idle => "idle",
            ActionState::Queued => "queued",
            ActionState::Running => "running",
            ActionState::Ok => "ok",
            ActionState::Failed => "failed",
            ActionState::Skipped => "skipped",
            ActionState::Cancelled => "cancelled",
            ActionState::TimedOut => "timed_out",
            ActionState::Stale => "stale",
        }
    }

    fn from_task_status(status: &str) -> Option<Self> {
        match status {
            "success" => Some(ActionState::Ok),
            "failed" => Some(ActionState::Failed),
            "skipped" => Some(ActionState::Skipped),
            "cancelled" => Some(ActionState::Cancelled),
            "timed_out" => Some(ActionState::TimedOut),
            _ => None,
        }
    }
}

fn action_state_style(state: ActionState, color: bool) -> Style {
    match state {
        ActionState::Running | ActionState::Queued => {
            set_fg(Style::default(), color, Color::Yellow)
        }
        ActionState::Ok => set_fg(Style::default(), color, Color::Green),
        ActionState::Failed | ActionState::TimedOut => set_fg(Style::default(), color, Color::Red),
        ActionState::Stale => set_fg(Style::default(), color, Color::Magenta),
        ActionState::Skipped | ActionState::Cancelled | ActionState::Idle => Style::default(),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ActionEventSummary {
    logs: usize,
    diagnostics: usize,
    artifacts: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LastActionSummary {
    verb: String,
    state: ActionState,
    duration_ms: Option<u64>,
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
struct DeviceMeta {
    provider: String,
    kind: String,
    selector_summary: String,
    env: Option<String>,
    requires_host: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DeviceRuntime {
    state: String,
    stale: bool,
    last_queried: Option<String>,
    reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TargetDeviceMeta {
    device: Option<String>,
    artifact_kind: String,
    artifact_verb: String,
    artifact_ref: String,
    app_id: String,
    activity: Option<String>,
}

#[derive(Clone, Debug)]
struct DeviceChooser {
    target_id: String,
    pending_action: Option<String>,
    selected: usize,
}

#[derive(Clone, Debug, Default)]
struct WorkspaceModel {
    target_ids: Vec<String>,
    task_ids: Vec<String>,
    device_ids: Vec<String>,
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
            device_ids: Vec::new(),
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
            NodeKind::Device => &self.device_ids,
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
    action_prereqs: HashMap<String, Vec<String>>,
    disabled_actions: HashMap<String, String>,
    install_prefix: Option<String>,
    install_mode: Option<String>,
    destructive_reset: bool,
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
        let raw_verbs = data.get("verbs").and_then(Value::as_array).map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect::<Vec<_>>()
        });
        let mut verbs = raw_verbs.clone();
        let mut disabled_actions = HashMap::new();
        let mut install_prefix = None;
        let mut install_mode = None;
        let mut destructive_reset = false;
        if let Some(actions) = data.get("actions").and_then(Value::as_array) {
            let list = verbs.get_or_insert_with(Vec::new);
            for action in actions {
                let Some(id) = action.get("id").and_then(Value::as_str) else {
                    continue;
                };
                if id == "install" {
                    install_prefix = action
                        .get("prefix")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    install_mode = action
                        .get("installMode")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    destructive_reset = action
                        .get("destructiveReset")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                }
                if action.get("enabled").and_then(Value::as_bool) == Some(true) {
                    if !list.iter().any(|existing| existing == id) {
                        list.push(id.to_string());
                    }
                } else if let Some(reason) = action.get("reason").and_then(Value::as_str) {
                    if raw_verbs
                        .as_ref()
                        .is_some_and(|raw| raw.iter().any(|verb| verb == id))
                    {
                        disabled_actions.insert(id.to_string(), reason.to_string());
                    }
                }
            }
        }
        if let Some(list) = &mut verbs {
            list.retain(|verb| !disabled_actions.contains_key(verb));
        }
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
            verbs,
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
            action_prereqs: data
                .get("actions")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|action| {
                            let id = action.get("id").and_then(Value::as_str)?;
                            let prereqs = action
                                .get("prerequisites")
                                .and_then(Value::as_array)
                                .map(|list| {
                                    list.iter()
                                        .filter_map(Value::as_str)
                                        .map(str::to_string)
                                        .collect::<Vec<_>>()
                                })
                                .unwrap_or_default();
                            Some((id.to_string(), prereqs))
                        })
                        .collect()
                })
                .unwrap_or_default(),
            disabled_actions,
            install_prefix,
            install_mode,
            destructive_reset,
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
    let toolchain_override = check
        .and_then(|value| value.get("toolchainOverride"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    match key.kind {
        NodeKind::Device => Vec::new(),
        NodeKind::Env => {
            let mut lines = vec![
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
            ];
            let used_by: Vec<String> = check
                .and_then(|value| value.get("usedByDeps"))
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(sanitize_or_dash)
                        .collect()
                })
                .unwrap_or_default();
            if !used_by.is_empty() {
                lines.push(format!("used by deps: {}", used_by.join(", ")));
            }
            lines
        }
        NodeKind::Deps => {
            let toolchain = field("toolchain");
            let provider = field("toolchainProvider");
            let mut toolchain_text = if toolchain == "-" {
                "- (host PATH)".to_string()
            } else {
                format!("{toolchain} ({provider})")
            };
            if toolchain_override {
                toolchain_text.push_str(" (override)");
            }
            let mut lines = vec![
                format!("selector: {}", sanitize_or_dash(&key.selector())),
                "kind: deps".to_string(),
                format!("status: {}", field("status")),
                format!("provider: {}", field("provider")),
                format!("manifest: {}", field("manifest")),
                format!("lockfile: {}", field("lockfile")),
                format!("profile: {}", field("profile")),
                format!("triplet: {}", field("triplet")),
                format!("active: {active_text}"),
                format!("toolchain: {toolchain_text}"),
                format!("tool source: {}", field("toolSource")),
                format!("tool: {}", field("tool")),
                format!("tool version: {}", field("toolVersion")),
            ];
            if field("provider") == "vcpkg" {
                lines.push(format!("vcpkg root: {}", field("vcpkgRoot")));
            }
            if field("provider") == "conan" {
                lines.push(format!("conan home: {}", field("conanHome")));
            }
            lines.push(format!("hint: {}", field("hint")));
            lines
        }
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

fn deps_toolchain_detail(model: &WorkspaceModel, deps_id: Option<&str>) -> String {
    let Some(id) = deps_id else {
        return "deps toolchain: -".to_string();
    };
    let Some(check) = model
        .config_meta
        .get(&NodeKey::new(NodeKind::Deps, id.to_string()))
    else {
        return format!("deps toolchain: {id} (-)");
    };
    let field = |name: &str| -> String {
        check
            .get(name)
            .and_then(Value::as_str)
            .map(sanitize_or_dash)
            .unwrap_or_else(|| "-".to_string())
    };
    let toolchain = field("toolchain");
    let provider = field("toolchainProvider");
    let mut text = if toolchain == "-" {
        "- (host PATH)".to_string()
    } else {
        format!("{toolchain} ({provider})")
    };
    if check
        .get("toolchainOverride")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        text.push_str(" (override)");
    }
    format!("deps toolchain: {text}")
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
                deps_toolchain_detail(model, info.deps.as_deref()),
            ];
            if let Some(prefix) = &info.install_prefix {
                lines.push(format!("install prefix: {}", sanitize_or_dash(prefix)));
            }
            if let Some(mode) = &info.install_mode {
                let reset = if info.destructive_reset {
                    "destructive leaf reset; no ledger/rollback"
                } else {
                    "managed ledger/transaction"
                };
                lines.push(format!("install mode: {mode} ({reset})"));
            }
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
                "deps toolchain: -".to_string(),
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
                "deps toolchain: -".to_string(),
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LogAnchor {
    line_id: u64,
    row_in_line: usize,
}

#[derive(Clone, Debug)]
struct LogEntry {
    id: u64,
    segments: Vec<LogSegment>,
    #[allow(dead_code)]
    text: String,
    #[allow(dead_code)]
    kind: LogKind,
    tone: LogTone,
    stream: LogStream,
    #[allow(dead_code)]
    task_id: Option<String>,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
struct LogRow {
    line_id: u64,
    row_in_line: usize,
    text: String,
    tone: LogTone,
    stream: LogStream,
    spans: Vec<LogSegment>,
}

#[derive(Clone, Debug)]
struct LogLinkHit {
    rect: Rect,
    link: LogLink,
}

#[derive(Clone, Debug, Default)]
struct LogLayout {
    generation: u64,
    width: usize,
    wrap: bool,
    line_rows: VecDeque<usize>,
    total_rows: usize,
}

fn segments_text(segments: &[LogSegment]) -> String {
    segments.iter().map(|seg| seg.text.as_str()).collect()
}

fn append_segment_char(row: &mut Vec<LogSegment>, link: Option<&LogLink>, ch: char) {
    let ch = if ch == '\t' { ' ' } else { ch };
    if let Some(last) = row.last_mut() {
        if last.link == link.cloned() {
            last.text.push(ch);
            return;
        }
    }
    row.push(LogSegment {
        text: ch.to_string(),
        link: link.cloned(),
    });
}

fn finish_segment_row(
    row: Vec<LogSegment>,
    emit: &mut impl FnMut(usize, Vec<LogSegment>, String) -> bool,
    row_index: usize,
) -> bool {
    let text = segments_text(&row);
    emit(row_index, row, text)
}

fn for_each_wrapped_segment_row(
    segments: &[LogSegment],
    width: usize,
    wrap: bool,
    mut emit: impl FnMut(usize, Vec<LogSegment>, String) -> bool,
) -> usize {
    let total_text: usize = segments.iter().map(|seg| seg.text.len()).sum();
    if !wrap {
        let row: Vec<LogSegment> = segments
            .iter()
            .map(|seg| LogSegment {
                text: seg
                    .text
                    .chars()
                    .map(|ch| if ch == '\t' { ' ' } else { ch })
                    .collect(),
                link: seg.link.clone(),
            })
            .collect();
        emit(0, row, segments_text(segments));
        return 1;
    }
    if total_text == 0 {
        emit(0, Vec::new(), String::new());
        return 1;
    }
    let width = width.max(1);
    let mut row_index = 0usize;
    let mut started = false;
    let mut current: Vec<LogSegment> = Vec::new();
    let mut chunk_width = 0usize;
    for segment in segments {
        for ch in segment.text.chars() {
            let glyph_width = char_display_width(ch);
            if glyph_width == 0 {
                if !started {
                    started = true;
                    chunk_width = 0;
                }
                append_segment_char(&mut current, segment.link.as_ref(), ch);
                continue;
            }
            if glyph_width > width {
                if started {
                    if !finish_segment_row(std::mem::take(&mut current), &mut emit, row_index) {
                        return row_index + 1;
                    }
                    row_index += 1;
                    started = false;
                    chunk_width = 0;
                }
                let mut row = Vec::new();
                append_segment_char(&mut row, segment.link.as_ref(), ch);
                if !finish_segment_row(row, &mut emit, row_index) {
                    return row_index + 1;
                }
                row_index += 1;
                continue;
            }
            if started && chunk_width > 0 && chunk_width + glyph_width > width {
                if !finish_segment_row(std::mem::take(&mut current), &mut emit, row_index) {
                    return row_index + 1;
                }
                row_index += 1;
                started = false;
                chunk_width = 0;
            }
            if !started {
                started = true;
                chunk_width = 0;
            }
            append_segment_char(&mut current, segment.link.as_ref(), ch);
            chunk_width += glyph_width;
        }
    }
    if started {
        if !finish_segment_row(current, &mut emit, row_index) {
            return row_index + 1;
        }
        row_index += 1;
    }
    row_index.max(1)
}

fn wrap_segment_row_count(segments: &[LogSegment], width: usize, wrap: bool) -> usize {
    for_each_wrapped_segment_row(segments, width, wrap, |_, _, _| true)
}

fn render_wrapped_segment_slices(
    segments: &[LogSegment],
    width: usize,
    wrap: bool,
    start_row: usize,
    limit: usize,
) -> Vec<(Vec<LogSegment>, String)> {
    if limit == 0 {
        return Vec::new();
    }
    let end_row = start_row.saturating_add(limit);
    let mut rows = Vec::new();
    for_each_wrapped_segment_row(segments, width, wrap, |row_index, row, text| {
        if row_index >= start_row && row_index < end_row {
            rows.push((row, text));
        }
        row_index + 1 < end_row
    });
    rows
}

#[derive(Debug, Default)]
struct LogBuffer {
    entries: VecDeque<LogEntry>,
    bytes: usize,
    next_id: u64,
    layout: LogLayout,
    wrap_counter: usize,
    open_blocks: HashMap<String, usize>,
}

impl LogBuffer {
    fn push_segments(
        &mut self,
        segments: Vec<LogSegment>,
        kind: LogKind,
        tone: LogTone,
        stream: LogStream,
        task_id: Option<String>,
    ) {
        if let Some(task_id) = &task_id {
            if let Some(count) = self.open_blocks.get_mut(task_id) {
                *count += 1;
            }
        }
        self.next_id += 1;
        let id = self.next_id;
        let text = segments_text(&segments);
        self.bytes = self.bytes.saturating_add(text.len());
        if self.layout.width > 0 {
            let count = wrap_segment_row_count(&segments, self.layout.width, self.layout.wrap);
            self.layout.line_rows.push_back(count);
            self.layout.total_rows += count;
        }
        self.entries.push_back(LogEntry {
            id,
            segments,
            text,
            kind,
            tone,
            stream,
            task_id,
        });
        while self.entries.len() > MAX_LOG_LINES || self.bytes > MAX_LOG_BYTES {
            let Some(removed) = self.entries.pop_front() else {
                break;
            };
            if let Some(task_id) = &removed.task_id {
                let remove = match self.open_blocks.get_mut(task_id) {
                    Some(count) => {
                        *count = count.saturating_sub(1);
                        *count == 0
                    }
                    None => false,
                };
                if remove {
                    self.open_blocks.remove(task_id);
                }
            }
            self.bytes = self.bytes.saturating_sub(removed.text.len());
            if self.layout.width > 0 {
                if let Some(count) = self.layout.line_rows.pop_front() {
                    self.layout.total_rows = self.layout.total_rows.saturating_sub(count);
                }
            }
        }
    }

    fn push_entry(&mut self, text: String, kind: LogKind, tone: LogTone, stream: LogStream) {
        self.push_segments(vec![LogSegment::plain(text)], kind, tone, stream, None);
    }

    #[cfg(test)]
    fn push(&mut self, line: String) {
        self.push_entry(line, LogKind::Raw, LogTone::Normal, LogStream::None);
    }

    fn push_record(&mut self, record: LogRecord) {
        let prefix = match record.kind {
            LogKind::TaskStarted => {
                if let Some(task_id) = &record.task_id {
                    self.open_blocks.insert(task_id.clone(), 0);
                }
                "┌ "
            }
            LogKind::TaskLog => "│ ",
            LogKind::TaskArtifact | LogKind::TaskDiagnostic => "├─ ",
            LogKind::TaskFinished => {
                if let Some(task_id) = &record.task_id {
                    self.open_blocks.remove(task_id);
                }
                "└ "
            }
            LogKind::RunStarted | LogKind::RunFinished | LogKind::Raw => "",
        };
        let mut segments = Vec::with_capacity(record.segments.len() + 1);
        segments.push(LogSegment::plain(format!(
            "{} {}",
            timestamp_token(record.timestamp.as_deref()),
            prefix
        )));
        segments.extend(record.segments);
        self.push_segments(
            segments,
            record.kind,
            record.tone,
            record.stream,
            record.task_id,
        );
    }

    fn push_ui_record(&mut self, record: LogRecord) {
        self.push_record(record);
    }

    fn ui_record(severity: LogSeverity, stream: LogStream, text: String) -> LogRecord {
        let mut record = LogRecord {
            kind: LogKind::Raw,
            severity,
            tone: severity.tone(),
            stream,
            timestamp: None,
            task_id: None,
            ref_: None,
            verb: None,
            code: None,
            segments: vec![LogSegment::plain(text)],
        };
        if stream == LogStream::Stderr && record.tone == LogTone::Normal {
            record.tone = LogTone::Warning;
        }
        record
    }

    fn push_ui(&mut self, severity: LogSeverity, stream: LogStream, text: String) {
        let record = Self::ui_record(severity, stream, text);
        self.push_ui_record(record);
    }

    fn push_preformatted(&mut self, line: String) {
        self.push_entry(line, LogKind::Raw, LogTone::Normal, LogStream::None);
    }

    fn len(&self) -> usize {
        self.entries.len()
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.open_blocks.clear();
        self.bytes = 0;
        self.layout.line_rows.clear();
        self.layout.total_rows = 0;
        self.layout.generation = self.layout.generation.saturating_add(1);
        self.wrap_counter += 1;
    }

    fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn all_links(&self) -> Vec<LogLink> {
        let mut links = Vec::new();
        for entry in &self.entries {
            for segment in &entry.segments {
                if let Some(link) = &segment.link {
                    links.push(link.clone());
                }
            }
        }
        links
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
            let count = wrap_segment_row_count(&entry.segments, width, wrap);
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
            let slices = render_wrapped_segment_slices(
                &entry.segments,
                self.layout.width,
                self.layout.wrap,
                local_start,
                take,
            );
            for (offset, (spans, text)) in slices.into_iter().enumerate() {
                rows.push(LogRow {
                    line_id: entry.id,
                    row_in_line: local_start + offset,
                    text,
                    tone: entry.tone,
                    stream: entry.stream,
                    spans,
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
    Event(Value),
    Done {
        verb: String,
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

fn log_style(tone: LogTone, color: bool) -> Style {
    match tone {
        LogTone::Error => {
            let style = set_fg(Style::default(), color, Color::Red);
            if color {
                style
            } else {
                style.add_modifier(Modifier::BOLD)
            }
        }
        LogTone::Warning => set_fg(Style::default(), color, Color::Yellow),
        LogTone::Success => {
            let style = set_fg(Style::default(), color, Color::Green);
            if color {
                style
            } else {
                style.add_modifier(Modifier::BOLD)
            }
        }
        LogTone::Normal => Style::default(),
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
    verb: String,
    selector: String,
    node_key: Option<NodeKey>,
    rx: Option<Receiver<UiEvent>>,
    cancel: CancelState,
    retry_signal: Option<i32>,
    handle: Option<JoinHandle<()>>,
    task_finished_event: bool,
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
        action_id: String,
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
        action_id: String,
    },
    Reference {
        from: NodeKey,
        group: RefGroup,
        raw: String,
    },
}

fn device_profile_static_reason(
    artifact_kind: &str,
    device_id: &str,
    profile: &polyorch_config::DeviceProfile,
) -> Option<String> {
    if !polyorch_core::device::artifact_kind_compatible(artifact_kind, &profile.provider) {
        return Some("artifact mismatch".to_string());
    }
    let host = polyorch_core::platform::host_platform_id();
    if profile.provider == "ios" && !host.starts_with("macos") {
        return Some("unsupported host".to_string());
    }
    if let Some(required) = &profile.requires_host {
        let host_ok = required == host
            || (required == "macos" && host.starts_with("macos"))
            || (required == "linux" && host.starts_with("linux"))
            || (required == "windows" && host.starts_with("windows"));
        if !host_ok {
            return Some("unsupported host".to_string());
        }
    }
    let _ = device_id;
    None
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
            action_id: action_id.clone(),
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

fn selection_key_from_selector(selector: &str, model: &WorkspaceModel) -> Option<NodeKey> {
    let (prefix, id) = selector.split_once(':')?;
    let kind = match prefix {
        "target" => NodeKind::Target,
        "task" => NodeKind::Task,
        "device" => NodeKind::Device,
        "env" => NodeKind::Env,
        "deps" => NodeKind::Deps,
        "exec" => NodeKind::Exec,
        _ => return None,
    };
    let key = NodeKey::new(kind, id);
    model.nodes.contains_key(&key).then_some(key)
}

fn code_link_scroll_row(
    lines: &[String],
    width: usize,
    wrap: bool,
    line: u32,
    column: u32,
) -> usize {
    let width = width.max(1);
    let target = line.saturating_sub(1) as usize;
    let mut row = 0usize;
    for (index, text) in lines.iter().enumerate() {
        if index > target {
            break;
        }
        let sanitized = sanitize_terminal_text(text);
        if index < target {
            row += wrap_line_display(&sanitized, width, wrap).len();
        } else {
            if !wrap {
                break;
            }
            let take = column.saturating_sub(1) as usize;
            let prefix: String = sanitized.chars().take(take).collect();
            let col_width = display_width(&prefix);
            row += col_width / width;
        }
    }
    row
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
    DeviceChooser,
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
        action_id: String,
    },
    SelectFile(String),
    Refresh,
    FileOp(FileOpKind),
    ExecutionStart(String),
    CloseEditByToggleOff,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ConfirmKind {
    Delete {
        rel: String,
        recursive: bool,
    },
    Unsaved {
        pending: PendingAction,
    },
    Clean {
        target: Selection,
    },
    Deploy {
        target: Selection,
    },
    InstallOverwrite {
        target: Selection,
        prefix: String,
        summary: String,
    },
    CleanStaging {
        entries: Vec<String>,
    },
    DeviceAction {
        action_id: String,
        target_id: Option<String>,
        device_id: String,
        message: String,
    },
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

fn orca_file_link_guard_from_env_lookup(
    mut lookup: impl FnMut(&str) -> Option<std::ffi::OsString>,
) -> bool {
    orca_file_link_guard_from_vars(|key| lookup(key).is_some())
}

fn orca_file_link_guard_from_env() -> bool {
    orca_file_link_guard_from_env_lookup(|key| std::env::var_os(key))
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
            Selection::Node(key) if key.kind == NodeKind::Deps => {
                if action_id.starts_with("deps.") {
                    0
                } else {
                    1
                }
            }
            Selection::Node(key) if key.kind == NodeKind::Env => {
                if action_id == "env.activate" {
                    0
                } else if action_id == "env.reset" {
                    1
                } else if action_id.starts_with("target.") || action_id == "task.run" {
                    2
                } else if matches!(action_id, "view.refresh" | "view.filter" | "help.show") {
                    1
                } else {
                    2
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
    if let Some(confirm) = &app.confirm {
        match confirm {
            ConfirmKind::Clean { target } | ConfirmKind::Deploy { target } => {
                let label = if matches!(confirm, ConfirmKind::Deploy { .. }) {
                    "Deploy"
                } else {
                    "Clean"
                };
                return format!(
                    "{label} {}? Y/Enter confirm, N/Esc cancel",
                    sanitize_terminal_text(&selection_selector(target))
                );
            }
            ConfirmKind::InstallOverwrite {
                prefix, summary, ..
            } => {
                return format!(
                    "Replace install prefix {} ({})? Y/Enter confirm, N/Esc cancel",
                    sanitize_terminal_text(prefix),
                    sanitize_terminal_text(summary)
                );
            }
            ConfirmKind::CleanStaging { entries } => {
                return format!(
                    "Clean stale staging entries ({})? y/Y confirm, Enter/N/Esc cancel",
                    sanitize_terminal_text(&entries.join(", "))
                );
            }
            ConfirmKind::DeviceAction {
                action_id, message, ..
            } => {
                let label = action_id.strip_prefix("device.").unwrap_or(action_id);
                return format!(
                    "Confirm device {label}: {} Y/Enter confirm, N/Esc cancel",
                    sanitize_terminal_text(message)
                );
            }
            _ => {}
        }
    }
    format!("> {}_", sanitize_terminal_text(&app.palette_query))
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct DetailActionHit {
    rect: Rect,
    action_id: String,
    index: usize,
}

struct App {
    model: WorkspaceModel,
    disabled: Option<&'static str>,
    session_override: Option<String>,
    session_devices: HashMap<String, String>,
    device_meta: BTreeMap<String, DeviceMeta>,
    target_devices: HashMap<String, TargetDeviceMeta>,
    device_states: HashMap<String, DeviceRuntime>,
    default_env: Option<String>,
    device_chooser: Option<DeviceChooser>,
    device_section_expanded: bool,
    frozen: bool,
    plain: bool,
    startup_env: Option<String>,
    startup_toolchain: Option<String>,
    parallel_override: Option<(
        polyorch_config::ParallelSetting,
        polyorch_config::ParallelSetting,
    )>,
    parallel_status: String,
    parallel_compact: String,
    parallel_modal: bool,
    parallel_jobs_input: String,
    parallel_workers_input: String,
    parallel_field: usize,
    selection: Selection,
    focus: PaneId,
    states: HashMap<NodeKey, NodeState>,
    action_states: HashMap<String, ActionState>,
    action_durations: HashMap<String, u64>,
    action_events: HashMap<String, ActionEventSummary>,
    target_last_action: HashMap<NodeKey, LastActionSummary>,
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
    log_link_hits: Vec<LogLinkHit>,
    log_link_focus: Option<usize>,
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
                TargetCapability::known(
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
            session_override: None,
            session_devices: HashMap::new(),
            device_meta: BTreeMap::new(),
            target_devices: HashMap::new(),
            device_states: HashMap::new(),
            default_env: None,
            device_chooser: None,
            device_section_expanded: true,
            frozen: flags.frozen,
            plain: flags.plain,
            startup_env: flags.env.clone(),
            startup_toolchain: flags.toolchain.clone(),
            parallel_override: None,
            parallel_status: parallel_status_text(flags, None),
            parallel_compact: parallel_compact_text(flags, None),
            parallel_modal: false,
            parallel_jobs_input: "auto".to_string(),
            parallel_workers_input: "auto".to_string(),
            parallel_field: 0,
            selection,
            focus: PaneId::Workspace,
            states: HashMap::new(),
            action_states: HashMap::new(),
            action_durations: HashMap::new(),
            action_events: HashMap::new(),
            target_last_action: HashMap::new(),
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
            log_link_hits: Vec::new(),
            log_link_focus: None,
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
        if let Ok((_root, _manifest, cfg)) = crate::load_config(flags) {
            app.apply_config_devices(&cfg);
        }
        app
    }

    fn apply_config_devices(&mut self, cfg: &polyorch_config::Config) {
        let mut ids: Vec<String> = cfg.devices.keys().cloned().collect();
        ids.sort();
        self.model
            .nodes
            .retain(|key, _| key.kind != NodeKind::Device || ids.iter().any(|id| id == &key.id));
        self.model
            .config_meta
            .retain(|key, _| key.kind != NodeKind::Device || ids.iter().any(|id| id == &key.id));
        let mut meta = BTreeMap::new();
        for id in &ids {
            let profile = &cfg.devices[id];
            self.model
                .nodes
                .entry(NodeKey::new(NodeKind::Device, id.clone()))
                .or_insert_with(|| NodeInfo {
                    needs_raw: Vec::new(),
                });
            self.model.config_meta.insert(
                NodeKey::new(NodeKind::Device, id.clone()),
                serde_json::json!({
                    "provider": profile.provider,
                    "kind": profile.kind,
                    "selectorSummary": polyorch_core::device::profile_selector_summary(&profile.selector),
                    "env": profile.env.clone().or_else(|| cfg.defaults.env.clone()),
                }),
            );
            meta.insert(
                id.clone(),
                DeviceMeta {
                    provider: profile.provider.clone(),
                    kind: profile.kind.clone(),
                    selector_summary: polyorch_core::device::profile_selector_summary(
                        &profile.selector,
                    ),
                    env: profile.env.clone().or_else(|| cfg.defaults.env.clone()),
                    requires_host: profile.requires_host.clone(),
                },
            );
        }
        self.model.device_ids = ids;
        self.device_meta = meta;
        self.default_env = cfg.defaults.env.clone();
        self.target_devices = cfg
            .targets
            .iter()
            .filter_map(|(id, target)| {
                let binding = target.device.as_ref()?;
                Some((
                    id.clone(),
                    TargetDeviceMeta {
                        device: binding.device.clone(),
                        artifact_kind: binding.artifact.kind.clone(),
                        artifact_verb: binding.artifact.verb.clone(),
                        artifact_ref: binding.artifact.ref_.clone(),
                        app_id: binding.app_id.clone(),
                        activity: binding.activity.clone(),
                    },
                ))
            })
            .collect();
        self.session_devices.retain(|target_id, device_id| {
            cfg.targets.contains_key(target_id) && cfg.devices.contains_key(device_id)
        });
        self.device_states
            .retain(|device_id, _| cfg.devices.contains_key(device_id));
        if let Some(chooser) = &self.device_chooser {
            if !cfg.targets.contains_key(&chooser.target_id)
                || !self.target_devices.contains_key(&chooser.target_id)
            {
                self.device_chooser = None;
            }
        }
    }

    fn effective_flags(&self, flags: &Flags) -> Flags {
        let mut effective = flags.clone();
        if let Some(id) = &self.session_override {
            effective.env = Some(id.clone());
            effective.toolchain = Some(id.clone());
        }
        if let Some((jobs, workers)) = self.parallel_override {
            effective.jobs = Some(jobs);
            effective.workers = Some(workers);
        }
        effective
    }

    fn selected_env_id(&self) -> Option<String> {
        match &self.selection {
            Selection::Node(key) if key.kind == NodeKind::Env => Some(key.id.clone()),
            _ => None,
        }
    }

    fn activate_env_id(&mut self, id: &str) {
        let default = self.startup_env.as_deref() == Some(id)
            && self.startup_toolchain.as_deref() == Some(id);
        let previous = self.session_override.clone();
        self.session_override = if default { None } else { Some(id.to_string()) };
        if previous != self.session_override {
            self.invalidate_all_actions();
        }
    }

    fn reset_env_id(&mut self, _flags: &Flags) -> KeyOutcome {
        if self.session_override.is_none() {
            self.set_status_error("action disabled: no session override");
            return KeyOutcome::Continue;
        }
        self.session_override = None;
        self.invalidate_all_actions();
        KeyOutcome::Continue
    }

    fn device_action_enabled_reason(&self, action_id: &str) -> Result<(), String> {
        if action_id == "device.pair" {
            return Err("requires interactive terminal; use CLI".to_string());
        }
        if let Some(reason) = self.disabled {
            return Err(reason.to_string());
        }
        if self.frozen {
            return Err("frozen".to_string());
        }
        if self.running.is_some() {
            return Err("execution already running".to_string());
        }
        if action_id == "device.refresh" {
            return Ok(());
        }
        if matches!(
            action_id,
            "device.start" | "device.stop" | "device.erase" | "device.delete"
        ) {
            let Some(device_id) = self.selected_device_id() else {
                return Err("select a device".to_string());
            };
            let Some(meta) = self.device_meta.get(&device_id) else {
                return Err("unknown device profile".to_string());
            };
            if matches!(action_id, "device.start" | "device.stop") && meta.kind == "physical" {
                return Err("unsupported capability".to_string());
            }
            return Ok(());
        }
        let selection = execution_context(self).map_err(str::to_string)?;
        let Some(target) = selection_parent_target(&selection) else {
            return Err("no target binding".to_string());
        };
        if !self.target_devices.contains_key(&target.id) {
            return Err("no device binding".to_string());
        }
        if action_id == "device.change" {
            return Ok(());
        }
        if let Some((device_id, _)) = self.effective_device_for_target(&target.id) {
            if let Some(reason) = self.device_static_disabled_reason(&target.id, &device_id) {
                return Err(reason);
            }
        }
        Ok(())
    }

    fn selected_device_id(&self) -> Option<String> {
        match &self.selection {
            Selection::Node(key) if key.kind == NodeKind::Device => Some(key.id.clone()),
            _ => None,
        }
    }

    fn effective_device_for_target(&self, target_id: &str) -> Option<(String, bool)> {
        self.target_devices.get(target_id)?;
        if let Some(session) = self.session_devices.get(target_id) {
            return Some((session.clone(), true));
        }
        self.target_devices
            .get(target_id)
            .and_then(|binding| binding.device.clone())
            .map(|device| (device, false))
    }

    fn device_static_disabled_reason(&self, target_id: &str, device_id: &str) -> Option<String> {
        let binding = self.target_devices.get(target_id)?;
        let Some(meta) = self.device_meta.get(device_id) else {
            return Some("unknown device profile".to_string());
        };
        if !polyorch_core::device::artifact_kind_compatible(&binding.artifact_kind, &meta.provider)
        {
            return Some("artifact mismatch".to_string());
        }
        let host = polyorch_core::platform::host_platform_id();
        if meta.provider == "ios" && !host.starts_with("macos") {
            return Some("unsupported host".to_string());
        }
        if let Some(required) = &meta.requires_host {
            let host_ok = required == host
                || (required == "macos" && host.starts_with("macos"))
                || (required == "linux" && host.starts_with("linux"))
                || (required == "windows" && host.starts_with("windows"));
            if !host_ok {
                return Some("unsupported host".to_string());
            }
        }
        None
    }

    fn device_row_state(&self, device_id: &str) -> (&'static str, String) {
        let Some(runtime) = self.device_states.get(device_id) else {
            return ("?", "unknown (stale)".to_string());
        };
        let glyph = match runtime.state.as_str() {
            "ready" => "●",
            "stopped" => "○",
            "booting" => "◐",
            _ => "◌",
        };
        let text = if runtime.stale {
            format!("{} (stale)", runtime.state)
        } else if let Some(reason) = &runtime.reason {
            format!("{} ({})", runtime.state, reason)
        } else {
            runtime.state.clone()
        };
        (glyph, text)
    }

    fn device_detail_lines_for(&self, device_id: &str) -> Vec<String> {
        let Some(meta) = self.device_meta.get(device_id) else {
            return vec![format!("device: {}", sanitize_or_dash(device_id))];
        };
        let runtime = self.device_states.get(device_id);
        let state = runtime
            .map(|runtime| runtime.state.as_str())
            .unwrap_or("unknown");
        let state_text = match runtime {
            Some(runtime) if !runtime.stale => format!(
                "{} (queried {}, fresh)",
                state,
                runtime.last_queried.as_deref().unwrap_or("-")
            ),
            Some(_) => format!("{state} (stale)"),
            None => "unknown (stale)".to_string(),
        };
        let env = meta
            .env
            .as_deref()
            .map(|env| {
                if self.default_env.as_deref() == Some(env) {
                    format!("{env} (default)")
                } else {
                    env.to_string()
                }
            })
            .unwrap_or_else(|| "-".to_string());
        let mut lines = vec![
            format!("device: {}", sanitize_or_dash(device_id)),
            format!(
                "provider: {} / {}",
                sanitize_or_dash(&meta.provider),
                sanitize_or_dash(&meta.kind)
            ),
            format!("selector: {}", sanitize_or_dash(&meta.selector_summary)),
            format!("env: {env}"),
            format!("state: {state_text}"),
            "lease: free".to_string(),
        ];
        if let Some(reason) = runtime.and_then(|runtime| runtime.reason.as_deref()) {
            lines.push(format!("reason: {}", sanitize_or_dash(reason)));
        }
        lines
    }

    fn target_device_detail_lines(&self, target_id: &str) -> Vec<String> {
        let Some(binding) = self.target_devices.get(target_id) else {
            return Vec::new();
        };
        let mut lines = vec!["Device".to_string()];
        match self.effective_device_for_target(target_id) {
            Some((device_id, session)) => {
                let label = if session { "session" } else { "default" };
                lines.push(format!(
                    "  device    {} ({label})",
                    sanitize_or_dash(&device_id)
                ));
                if let Some(meta) = self.device_meta.get(&device_id) {
                    lines.push(format!(
                        "  provider  {} / {}",
                        sanitize_or_dash(&meta.provider),
                        sanitize_or_dash(&meta.kind)
                    ));
                    let env = meta
                        .env
                        .as_deref()
                        .map(|env| {
                            if self.default_env.as_deref() == Some(env) {
                                format!("{env} (default)")
                            } else {
                                env.to_string()
                            }
                        })
                        .unwrap_or_else(|| "-".to_string());
                    lines.push(format!("  env       {env}"));
                }
                if let Some(reason) = self.device_static_disabled_reason(target_id, &device_id) {
                    lines.push(format!("  status    (disabled: {reason})"));
                }
            }
            None => lines.push("  device    (not selected)".to_string()),
        }
        if self.frozen {
            lines.push("  status    (disabled: frozen)".to_string());
        }
        lines.push(format!("  app_id    {}", sanitize_or_dash(&binding.app_id)));
        lines.push(format!(
            "  artifact  {}: {}",
            sanitize_or_dash(&binding.artifact_kind),
            sanitize_or_dash(&binding.artifact_ref)
        ));
        if let Some(activity) = &binding.activity {
            lines.push(format!("  activity  {}", sanitize_or_dash(activity)));
        }
        lines
    }

    fn selected_device_status_text(&self) -> Option<String> {
        let target = selection_parent_target(&self.selection)?;
        self.target_devices.get(&target.id)?;
        match self.effective_device_for_target(&target.id) {
            Some((device_id, session)) => Some(format!(
                "device:{} ({})",
                sanitize_or_dash(&device_id),
                if session { "session" } else { "default" }
            )),
            None => Some("device:(not selected)".to_string()),
        }
    }

    fn in_device_context(&self) -> bool {
        self.device_chooser.is_some()
            || matches!(
                self.selection,
                Selection::Section(NodeKind::Device)
                    | Selection::Node(NodeKey {
                        kind: NodeKind::Device,
                        ..
                    })
            )
    }

    fn refresh_devices(&mut self, flags: &Flags) -> Result<(), String> {
        if self.frozen {
            return Err("frozen".to_string());
        }
        let data = crate::device::query_device_inventory(flags)
            .map_err(|error| error.diagnostic.message.clone())?;
        let ts = crate::util::now_rfc3339();
        if let Some(profiles) = data.get("profiles").and_then(Value::as_array) {
            for profile in profiles {
                let Some(id) = profile.get("id").and_then(Value::as_str) else {
                    continue;
                };
                let state = profile
                    .get("state")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
                    .to_string();
                let stale = profile
                    .get("stale")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let reason = profile
                    .get("reason")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let last_queried = if stale {
                    None
                } else {
                    Some(
                        profile
                            .get("lastQueried")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .unwrap_or_else(|| ts.clone()),
                    )
                };
                self.device_states.insert(
                    id.to_string(),
                    DeviceRuntime {
                        state,
                        stale,
                        last_queried,
                        reason,
                    },
                );
            }
        }
        self.invalidate_all_actions();
        Ok(())
    }

    fn device_refresh_action(&mut self, flags: &Flags) {
        if self.frozen {
            self.set_status_error("action disabled: frozen");
            return;
        }
        if self.device_meta.is_empty() {
            self.set_status_info("no device profiles configured");
            return;
        }
        match self.refresh_devices(flags) {
            Ok(()) => self.set_status_success("devices refreshed"),
            Err(error) => self.set_status_error(format!(
                "device refresh failed: {}",
                sanitize_terminal_text(&error)
            )),
        }
    }

    fn device_chooser_rows(&self) -> Vec<(String, Option<String>)> {
        let Some(chooser) = &self.device_chooser else {
            return Vec::new();
        };
        self.model
            .device_ids
            .iter()
            .map(|id| {
                (
                    id.clone(),
                    self.device_static_disabled_reason(&chooser.target_id, id),
                )
            })
            .collect()
    }

    fn open_device_chooser(
        &mut self,
        target_id: &str,
        pending_action: Option<String>,
        flags: &Flags,
    ) {
        if self.frozen {
            self.set_status_error("action disabled: frozen");
            return;
        }
        let refresh_error = self.refresh_devices(flags).err();
        let previous = self
            .effective_device_for_target(target_id)
            .map(|(device, _)| device);
        let rows: Vec<(String, Option<String>)> = self
            .model
            .device_ids
            .iter()
            .map(|id| {
                (
                    id.clone(),
                    self.device_static_disabled_reason(target_id, id),
                )
            })
            .collect();
        let compatible: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, (_, reason))| reason.is_none())
            .map(|(index, _)| index)
            .collect();
        let selected = previous
            .and_then(|id| rows.iter().position(|(candidate, _)| *candidate == id))
            .filter(|index| rows[*index].1.is_none())
            .or_else(|| compatible.first().copied())
            .unwrap_or(0);
        self.device_chooser = Some(DeviceChooser {
            target_id: target_id.to_string(),
            pending_action,
            selected,
        });
        self.palette_open = false;
        self.help_open = false;
        self.filter_active = false;
        self.files_filter_active = false;
        self.cancel_drag();
        if let Some(error) = refresh_error {
            self.set_status_error(format!(
                "device refresh failed: {}",
                sanitize_terminal_text(&error)
            ));
        } else {
            self.set_status_info(format!(
                "select device for {}",
                sanitize_terminal_text(target_id)
            ));
        }
    }

    fn move_device_chooser(&mut self, delta: isize) {
        let rows = self.device_chooser_rows();
        let Some(chooser) = self.device_chooser.as_mut() else {
            return;
        };
        if rows.is_empty() {
            return;
        }
        let compatible: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, (_, reason))| reason.is_none())
            .map(|(index, _)| index)
            .collect();
        if compatible.is_empty() {
            chooser.selected = chooser.selected.min(rows.len().saturating_sub(1));
            return;
        }
        let current_pos = compatible
            .iter()
            .position(|index| *index == chooser.selected)
            .unwrap_or(0);
        let next_pos =
            (current_pos as isize + delta).rem_euclid(compatible.len() as isize) as usize;
        chooser.selected = compatible[next_pos];
    }

    fn cancel_device_chooser(&mut self) {
        self.device_chooser = None;
        self.set_status_info("device selection cancelled");
    }

    fn accept_device_chooser(&mut self, flags: &Flags, now_ms: u64) -> KeyOutcome {
        let Some(chooser) = self.device_chooser.clone() else {
            return KeyOutcome::Continue;
        };
        let rows = self.device_chooser_rows();
        let Some((device_id, reason)) = rows.get(chooser.selected).cloned() else {
            return KeyOutcome::Continue;
        };
        if let Some(reason) = reason {
            self.set_status_error(format!("action disabled: {reason}"));
            return KeyOutcome::Continue;
        }
        self.session_devices
            .insert(chooser.target_id.clone(), device_id.clone());
        self.device_chooser = None;
        self.invalidate_all_actions();
        self.set_status_success(format!(
            "device selected for {}: {} (session)",
            sanitize_terminal_text(&chooser.target_id),
            sanitize_terminal_text(&device_id)
        ));
        if let Some(action_id) = chooser.pending_action {
            return self.request_device_action(&action_id, flags, now_ms);
        }
        KeyOutcome::Continue
    }

    fn refresh_device_chooser(&mut self, flags: &Flags) {
        match self.refresh_devices(flags) {
            Ok(()) => {
                let rows = self.device_chooser_rows();
                if let Some(chooser) = self.device_chooser.as_mut() {
                    chooser.selected = chooser.selected.min(rows.len().saturating_sub(1));
                }
                self.set_status_success("devices refreshed");
            }
            Err(error) => self.set_status_error(format!(
                "device refresh failed: {}",
                sanitize_terminal_text(&error)
            )),
        }
    }

    fn ensure_selected_describe(&mut self, flags: &Flags) {
        let flags = self.effective_flags(flags);
        self.ensure_describe_for_selection(&self.selection.clone(), &flags);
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
            if key.kind.is_config() || key.kind == NodeKind::Device {
                return;
            }
            let needs_retry = match self.details.get(&key) {
                Some(Ok(_)) => {
                    key.kind == NodeKind::Target
                        && !matches!(
                            self.capabilities.get(&key),
                            Some(TargetCapability::Known { .. })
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
        self.logs
            .push_ui(LogSeverity::Error, LogStream::None, line.clone());
        self.set_status_error(line);
    }

    fn input_mode(&self) -> InputMode {
        if self.confirm.is_some() {
            InputMode::Confirm
        } else if self.device_chooser.is_some() {
            InputMode::DeviceChooser
        } else if self.parallel_modal || self.file_prompt.is_some() {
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

    fn open_parallel_modal(&mut self, flags: &Flags) {
        self.close_palette();
        self.modal_error = None;
        if let Some((jobs, workers)) = self.parallel_override {
            self.parallel_jobs_input = parallel_setting_arg(jobs);
            self.parallel_workers_input = parallel_setting_arg(workers);
        } else if let Some((jobs, workers)) = requested_from_flags(flags) {
            self.parallel_jobs_input = parallel_setting_arg(jobs);
            self.parallel_workers_input = parallel_setting_arg(workers);
        } else {
            self.parallel_jobs_input = "auto".to_string();
            self.parallel_workers_input = "auto".to_string();
        }
        self.parallel_field = 0;
        self.parallel_modal = true;
    }

    fn close_parallel_modal(&mut self) {
        self.parallel_modal = false;
        self.modal_error = None;
        self.cancel_drag();
    }

    fn apply_parallel_modal(&mut self, flags: &Flags) {
        let jobs =
            match crate::parallel_policy::parse_cli_setting("jobs", &self.parallel_jobs_input) {
                Ok(value) => value,
                Err(error) => {
                    self.set_modal_error(error.diagnostic.message);
                    return;
                }
            };
        let workers = match crate::parallel_policy::parse_cli_setting(
            "workers",
            &self.parallel_workers_input,
        ) {
            Ok(value) => value,
            Err(error) => {
                self.set_modal_error(error.diagnostic.message);
                return;
            }
        };
        let requested = crate::parallel_policy::RequestedParallel {
            jobs,
            workers,
            jobs_source: "session",
            workers_source: "session",
        };
        if let Err(error) = crate::parallel_policy::resolve_effective(&requested) {
            self.set_modal_error(error.diagnostic.message);
            return;
        }
        let inherited = requested_from_flags(flags);
        self.parallel_override = if inherited == Some((jobs, workers)) {
            None
        } else {
            Some((jobs, workers))
        };
        self.parallel_modal = false;
        self.modal_error = None;
        self.refresh_parallel_status(flags);
        self.set_status_success(format!(
            "parallel settings applied to this session: {} jobs, {} workers",
            setting_json_display(jobs),
            setting_json_display(workers)
        ));
    }

    fn reset_parallel_override(&mut self, flags: &Flags) {
        self.parallel_override = None;
        self.parallel_modal = false;
        self.modal_error = None;
        self.refresh_parallel_status(flags);
        self.set_status_success("parallel settings reset to inherited defaults");
    }

    fn refresh_parallel_status(&mut self, flags: &Flags) {
        self.parallel_status = parallel_status_text(flags, self.parallel_override);
        self.parallel_compact = parallel_compact_text(flags, self.parallel_override);
        self.invalidate_all_actions();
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
        if action_verb(action_id).is_some() {
            if let Some(reason) = self.disabled {
                return Err(reason.to_string());
            }
            if running {
                return Err("execution already running".to_string());
            }
            let selection = execution_context(self).map_err(str::to_string)?;
            if let Some(target) = selection_parent_target(&selection) {
                let verb = action_verb(action_id)
                    .ok_or_else(|| "adapter does not support this verb".to_string())?;
                return self.target_verb_enabled(target, verb);
            }
            return match &selection {
                Selection::Node(key) if key.kind == NodeKind::Task => {
                    Err("task supports run only (r)".to_string())
                }
                Selection::Node(key) if key.kind.is_config() => {
                    Err("read-only config node selected".to_string())
                }
                Selection::Section(_) => Err("no target selected".to_string()),
                Selection::Reference { .. } => {
                    Err("reference row not executable (Enter jumps)".to_string())
                }
                _ => Err("no target selected".to_string()),
            };
        }
        match action_id {
            "staging.clean" => {
                if let Some(reason) = self.disabled {
                    Err(reason.to_string())
                } else if running {
                    Err("execution already running".to_string())
                } else {
                    Ok(())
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
            "deps.install" | "deps.verify" => {
                if let Some(reason) = self.disabled {
                    Err(reason.to_string())
                } else if running {
                    Err("execution already running".to_string())
                } else {
                    let selection = execution_context(self).map_err(str::to_string)?;
                    match &selection {
                        Selection::Node(key) if key.kind == NodeKind::Deps => Ok(()),
                        _ => Err("select a dependency binding".to_string()),
                    }
                }
            }
            "env.activate" => {
                if running {
                    Err("execution already running".to_string())
                } else if self.selected_env_id().is_some() {
                    Ok(())
                } else {
                    Err("select an environment binding".to_string())
                }
            }
            "env.reset" => {
                if running {
                    Err("execution already running".to_string())
                } else if self.session_override.is_none() {
                    Err("no session override".to_string())
                } else if self.selected_env_id().is_some() {
                    Ok(())
                } else {
                    Err("select an environment binding".to_string())
                }
            }
            "parallel.settings" => {
                if running {
                    Err("execution already running".to_string())
                } else {
                    Ok(())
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
            "device.run" | "device.install" | "device.stop_app" | "device.uninstall"
            | "device.change" | "device.start" | "device.stop" | "device.erase"
            | "device.delete" | "device.refresh" | "device.pair" => {
                self.device_action_enabled_reason(action_id)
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
        if matches!(
            self.confirm,
            Some(
                ConfirmKind::Clean { .. }
                    | ConfirmKind::Deploy { .. }
                    | ConfirmKind::InstallOverwrite { .. }
                    | ConfirmKind::CleanStaging { .. }
            )
        ) {
            self.confirm = None;
        }
    }

    fn palette_move(&mut self, delta: isize) {
        if matches!(
            self.confirm,
            Some(
                ConfirmKind::Clean { .. }
                    | ConfirmKind::Deploy { .. }
                    | ConfirmKind::InstallOverwrite { .. }
                    | ConfirmKind::CleanStaging { .. }
            )
        ) {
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

    fn dispatch_action(&mut self, action_id: &str, flags: &Flags, now_ms: u64) -> KeyOutcome {
        if let Err(reason) = self.palette_action_enabled(action_id) {
            self.set_status_error(format!("action disabled: {reason}"));
            return KeyOutcome::Continue;
        }
        self.close_palette();
        if action_id == "parallel.settings" {
            self.open_parallel_modal(flags);
            return KeyOutcome::Continue;
        }
        if action_id == "staging.clean" {
            match crate::load_config(flags) {
                Ok((root, _manifest, cfg)) => match crate::staging_cleanup::plan(&root, &cfg) {
                    Ok(plan) if plan.legacy.is_empty() => {
                        self.set_status_info("no legacy staging entries to clean");
                    }
                    Ok(plan) => {
                        self.modal_error = None;
                        self.clear_confirm_hits();
                        self.confirm = Some(ConfirmKind::CleanStaging {
                            entries: plan.legacy,
                        });
                    }
                    Err(error) => self.set_status_error(format!(
                        "staging cleanup refused: {}",
                        error.diagnostic.message
                    )),
                },
                Err(error) => self.set_status_error(format!(
                    "staging cleanup failed: {}",
                    error.diagnostic.message
                )),
            }
            return KeyOutcome::Continue;
        }
        if action_id == "target.clean" || action_id == "target.deploy" {
            if let Some(key) = selection_parent_target(&self.selection) {
                let target = Selection::Node(key.clone());
                self.modal_error = None;
                self.clear_confirm_hits();
                self.confirm = Some(if action_id == "target.clean" {
                    ConfirmKind::Clean { target }
                } else {
                    ConfirmKind::Deploy { target }
                });
            }
            return KeyOutcome::Continue;
        }
        self.execute_action(action_id, flags, now_ms);
        KeyOutcome::Continue
    }

    fn execute_action(&mut self, action_id: &str, flags: &Flags, now_ms: u64) {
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
            "target.configure" => {
                let _ = self.request_execution("configure", flags, now_ms);
            }
            "target.install" => {
                let _ = self.request_execution("install", flags, now_ms);
            }
            "target.deploy" => {
                let _ = self.request_execution("deploy", flags, now_ms);
            }
            "deps.install" | "deps.verify" => {
                let _ = self.request_deps_action(action_id, flags);
            }
            "env.activate" => {
                if let Some(id) = self.selected_env_id() {
                    self.activate_env_id(&id);
                    self.refresh_effective(flags);
                    let suffix = if self.session_override.is_some() {
                        "session override"
                    } else {
                        "startup default"
                    };
                    self.set_status_success(format!("environment activated: {id} ({suffix})"));
                }
            }
            "env.reset" => {
                if self.session_override.is_none() {
                    self.set_status_error("action disabled: no session override");
                } else {
                    let _ = self.reset_env_id(flags);
                    self.refresh_effective(flags);
                    self.set_status_success("environment reset to startup default");
                }
            }
            "execution.cancel" => {
                if self.running.is_some() {
                    self.request_cancel(now_ms, false);
                }
            }
            "view.refresh" => self.refresh(flags),
            "device.run" | "device.install" | "device.stop_app" | "device.uninstall" => {
                let _ = self.request_device_action(action_id, flags, now_ms);
            }
            "device.change" => {
                if self.frozen {
                    self.set_status_error("action disabled: frozen");
                } else if let Some(target) = selection_parent_target(&self.selection).cloned() {
                    if !self.target_devices.contains_key(&target.id) {
                        self.set_status_error("action disabled: no device binding");
                    } else if !self.guard_edit(PendingAction::ExecutionStart(action_id.to_string()))
                    {
                        // unchanged: guard edit handles dirty prompts
                    } else {
                        self.open_device_chooser(&target.id, None, flags);
                    }
                } else {
                    self.set_status_error("action disabled: no target selected");
                }
            }
            "device.start" | "device.stop" | "device.erase" | "device.delete" => {
                let _ = self.request_device_object_action(action_id, flags, now_ms);
            }
            "device.refresh" => self.device_refresh_action(flags),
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
            other => {
                if let Some(verb) = action_verb(other) {
                    let _ = self.request_execution(verb, flags, now_ms);
                }
            }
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
            NodeKind::Device => self.device_section_expanded,
            NodeKind::Env => self.env_section_expanded,
            NodeKind::Deps => self.deps_section_expanded,
            NodeKind::Exec => self.exec_section_expanded,
        }
    }

    fn set_section_expanded(&mut self, kind: NodeKind, expanded: bool) {
        match kind {
            NodeKind::Target => self.targets_section_expanded = expanded,
            NodeKind::Task => self.tasks_section_expanded = expanded,
            NodeKind::Device => self.device_section_expanded = expanded,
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

    fn action_ref_for(target: &NodeKey, verb: &str) -> String {
        format!("{}#{}", target.selector(), verb)
    }

    fn parse_target_action_ref(ref_: &str) -> Option<(NodeKey, String)> {
        let rest = ref_.strip_prefix("target:")?;
        let (target, verb) = rest.split_once('#')?;
        if target.is_empty() || verb.is_empty() {
            return None;
        }
        Some((
            NodeKey::new(NodeKind::Target, target.to_string()),
            verb.to_string(),
        ))
    }

    fn action_state_for_action(&self, target: &NodeKey, action_id: &str) -> ActionState {
        let Some(verb) = action_verb(action_id) else {
            return ActionState::Idle;
        };
        let key = Self::action_ref_for(target, verb);
        self.action_states
            .get(&key)
            .copied()
            .unwrap_or(ActionState::Idle)
    }

    fn action_duration_for_action(&self, target: &NodeKey, action_id: &str) -> Option<u64> {
        let verb = action_verb(action_id)?;
        let key = Self::action_ref_for(target, verb);
        self.action_durations.get(&key).copied()
    }

    fn mark_action_ref(
        &mut self,
        ref_: &str,
        verb: Option<&str>,
        state: ActionState,
        duration_ms: Option<u64>,
    ) {
        let Some(target_parsed) = Self::parse_target_action_ref(ref_) else {
            if let Some(verb) = verb {
                let key = format!("{ref_}#{verb}");
                self.action_states.insert(key, state);
            }
            return;
        };
        let (target, parsed_verb) = target_parsed;
        let verb = verb.map(str::to_string).unwrap_or(parsed_verb);
        let key = Self::action_ref_for(&target, &verb);
        self.action_states.insert(key.clone(), state);
        if let Some(duration) = duration_ms {
            self.action_durations.insert(key, duration);
        } else if state == ActionState::Stale {
            self.action_durations.remove(&key);
        }
        self.target_last_action.insert(
            target.clone(),
            LastActionSummary {
                verb: verb.clone(),
                state,
                duration_ms,
            },
        );
        let node_state = match state {
            ActionState::Running | ActionState::Queued => Some(NodeState::Running),
            ActionState::Ok => Some(NodeState::Ok),
            ActionState::Failed
            | ActionState::TimedOut
            | ActionState::Skipped
            | ActionState::Cancelled => Some(NodeState::Failed),
            _ => None,
        };
        if let Some(node_state) = node_state {
            self.states.insert(target, node_state);
        }
    }

    fn apply_structured_event(&mut self, event: &Value) {
        let typ = event.get("type").and_then(Value::as_str).unwrap_or("");
        let ref_ = event.get("ref").and_then(Value::as_str).unwrap_or("");
        let verb = event.get("verb").and_then(Value::as_str);
        match typ {
            "taskStarted" => {
                if let Some((target, verb_text)) = Self::parse_target_action_ref(ref_) {
                    let effective_verb = verb.unwrap_or(&verb_text).to_string();
                    self.invalidate_dependents_for(&target, &effective_verb);
                    self.action_events
                        .entry(Self::action_ref_for(&target, &effective_verb))
                        .or_default();
                    self.mark_action_ref(ref_, Some(&effective_verb), ActionState::Running, None);
                } else if !ref_.is_empty() {
                    self.mark_action_ref(ref_, verb, ActionState::Running, None);
                }
            }
            "taskFinished" => {
                let state = event
                    .get("status")
                    .and_then(Value::as_str)
                    .and_then(ActionState::from_task_status)
                    .unwrap_or(ActionState::Failed);
                let duration = event.get("durationMs").and_then(Value::as_u64);
                if !ref_.is_empty() {
                    self.mark_action_ref(ref_, verb, state, duration);
                }
            }
            "taskLog" | "taskDiagnostic" | "taskArtifact" => {
                let mut key = ref_.to_string();
                if !key.is_empty() {
                    if !self.action_states.contains_key(&key) {
                        if let Some(verb_text) = verb {
                            key = format!("{ref_}#{verb_text}");
                        }
                    }
                    let summary = self.action_events.entry(key).or_default();
                    match typ {
                        "taskLog" => summary.logs += 1,
                        "taskDiagnostic" => summary.diagnostics += 1,
                        "taskArtifact" => summary.artifacts += 1,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    fn invalidate_dependents_for(&mut self, target: &NodeKey, prerequisite_verb: &str) {
        let mut queue = self.action_dependents(target, prerequisite_verb);
        let mut seen = HashSet::new();
        while let Some(verb) = queue.pop() {
            if !seen.insert(verb.clone()) {
                continue;
            }
            let key = Self::action_ref_for(target, &verb);
            if let Some(state) = self.action_states.get(&key).copied() {
                if state != ActionState::Idle {
                    self.action_states.insert(key.clone(), ActionState::Stale);
                    self.action_durations.remove(&key);
                }
            }
            for next in self.action_dependents(target, &verb) {
                queue.push(next);
            }
            if let Some(last) = self.target_last_action.get_mut(target) {
                if last.verb == verb {
                    last.state = ActionState::Stale;
                }
            }
        }
    }

    fn action_dependents(&self, target: &NodeKey, prerequisite_verb: &str) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(Ok(info)) = self.details.get(target) {
            for (verb, prereqs) in &info.action_prereqs {
                if prereqs.iter().any(|dep| dep == prerequisite_verb) {
                    out.push(verb.clone());
                }
            }
        }
        out.sort();
        out.dedup();
        out
    }

    fn invalidate_all_actions(&mut self) {
        let keys: Vec<String> = self.action_states.keys().cloned().collect();
        for key in keys {
            if let Some(state) = self.action_states.get_mut(&key) {
                if *state != ActionState::Running && *state != ActionState::Queued {
                    *state = ActionState::Stale;
                }
            }
            if !self
                .action_states
                .get(&key)
                .copied()
                .unwrap_or(ActionState::Idle)
                .eq(&ActionState::Running)
            {
                self.action_durations.remove(&key);
            }
        }
        for last in self.target_last_action.values_mut() {
            if last.state != ActionState::Running {
                last.state = ActionState::Stale;
                last.duration_ms = None;
            }
        }
    }

    fn action_detail_lines(&self) -> Vec<String> {
        let target = match &self.selection {
            Selection::Node(key) if key.kind == NodeKind::Target => Some(key.clone()),
            Selection::ActionGroup { target } | Selection::TargetAction { target, .. } => {
                Some(target.clone())
            }
            _ => None,
        };
        let Some(target) = target else {
            return Vec::new();
        };
        let selected_action = match &self.selection {
            Selection::TargetAction { action_id, .. } => Some(action_id.clone()),
            _ => None,
        };
        let mut lines = Vec::new();
        for action_id in self.target_action_ids_for(&target) {
            let Some(verb) = action_verb(&action_id).map(str::to_string) else {
                continue;
            };
            let state = self.action_state_for_action(&target, &action_id);
            let selected = selected_action.as_deref() == Some(action_id.as_str());
            if state == ActionState::Idle && !selected {
                continue;
            }
            let duration = self.action_duration_for_action(&target, &action_id);
            let line = match duration {
                Some(ms) => format!("action {verb}: {} ({ms}ms)", state.label()),
                None => format!("action {verb}: {}", state.label()),
            };
            lines.push(line);
        }
        lines
    }

    fn target_action_ids_for(&self, key: &NodeKey) -> Vec<String> {
        let mut ids: Vec<String> = target_action_ids()
            .iter()
            .map(|id| (*id).to_string())
            .collect();
        if let Some(TargetCapability::Known { verbs: list, .. }) = self.capabilities.get(key) {
            let mut custom: Vec<&String> = list
                .iter()
                .filter(|item| !polyorch_config::action_meta::is_standard_verb(item))
                .collect();
            custom.sort();
            custom.dedup();
            for verb in custom {
                let id = format!("target.{verb}");
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        ids
    }

    fn target_action_disabled_reason(&self, key: &NodeKey, action_id: &str) -> Option<String> {
        let verb = action_verb(action_id)?;
        if let Some(reason) = self.disabled {
            return Some(reason.to_string());
        }
        if self.running.is_some() {
            return Some("execution already running".to_string());
        }
        self.target_verb_enabled(key, verb).err()
    }

    fn target_verb_enabled(&self, key: &NodeKey, verb: &str) -> Result<(), String> {
        if key.kind != NodeKind::Target {
            return Ok(());
        }
        match self.capabilities.get(key) {
            Some(TargetCapability::Known { verbs, disabled }) => {
                if let Some(reason) = disabled.get(verb) {
                    Err(reason.clone())
                } else if verbs.iter().any(|supported| supported == verb) {
                    Ok(())
                } else {
                    Err(target_unsupported_verb_reason(verb).to_string())
                }
            }
            Some(TargetCapability::Unknown) | None => {
                Err("target capability unknown (describe unavailable)".to_string())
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
            || (key.kind == NodeKind::Device
                && self.device_meta.get(&key.id).is_some_and(|meta| {
                    meta.provider.to_lowercase().contains(&query)
                        || meta.kind.to_lowercase().contains(&query)
                        || meta.selector_summary.to_lowercase().contains(&query)
                }))
    }

    fn flatten_rows(&self) -> Vec<Row> {
        let filtered = !self.filter_query.is_empty();
        let mut rows = Vec::new();
        let mut kinds = vec![NodeKind::Target, NodeKind::Task];
        if !self.plain && !self.model.device_ids.is_empty() {
            kinds.push(NodeKind::Device);
        }
        kinds.extend([NodeKind::Env, NodeKind::Deps, NodeKind::Exec]);
        for kind in kinds {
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
                        for action_id in self.target_action_ids_for(&key) {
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
        let flags = self.effective_flags(flags);
        match crate::load_config(&flags) {
            Ok((root, _manifest, cfg)) => {
                let result = Ok(crate::build_target_capabilities_from_config(
                    &root,
                    &cfg,
                    flags.prefix.as_deref(),
                ));
                self.apply_capability_result(result);
                self.apply_config_devices(&cfg);
            }
            Err(error) => {
                self.apply_capability_result(Err(crate::tui::render_error("config", &error)));
            }
        }
    }

    fn retry_selected_capability(&mut self, flags: &Flags) {
        let selection = self.selection.clone();
        self.ensure_describe_for_selection(&selection, flags);
    }

    fn ensure_describe(&mut self, key: &NodeKey, flags: &Flags) {
        if key.kind.is_config() || key.kind == NodeKind::Device || self.details.contains_key(key) {
            return;
        }
        let flags = self.effective_flags(flags);
        let selector = key.selector();
        match query_data("describe", Some(&selector), &flags) {
            Ok(data) => {
                let info = DescribeInfo::from_value(&data, &selector);
                if key.kind == NodeKind::Target {
                    let capability = match &info.verbs {
                        Some(verbs) => TargetCapability::Known {
                            verbs: verbs.clone(),
                            disabled: info
                                .disabled_actions
                                .iter()
                                .map(|(verb, reason)| (verb.clone(), reason.clone()))
                                .collect(),
                        },
                        None => TargetCapability::Unknown,
                    };
                    self.capabilities.insert(key.clone(), capability);
                }
                self.details.insert(key.clone(), Ok(info));
            }
            Err(error) => {
                let line = render_error("describe", &error);
                self.logs
                    .push_ui(LogSeverity::Error, LogStream::None, line.clone());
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
        if matches!(
            self.confirm,
            Some(
                ConfirmKind::Clean { .. }
                    | ConfirmKind::Deploy { .. }
                    | ConfirmKind::InstallOverwrite { .. }
                    | ConfirmKind::CleanStaging { .. }
            )
        ) {
            self.confirm = None;
        }
        self.detail_scroll = 0;
        self.main_view = MainView::Details;
        self.details_action_focus = None;
        self.cancel_drag();
        self.retry_selected_capability(flags);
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
        let mut lines = match &self.selection {
            Selection::Section(_) => vec!["no node selected".to_string()],
            Selection::Node(key) if key.kind == NodeKind::Device => {
                self.device_detail_lines_for(&key.id)
            }
            Selection::Node(key) => {
                let mut lines = detail_lines_for_node(key, self.details.get(key), &self.model);
                if key.kind == NodeKind::Target {
                    lines.extend(self.target_device_detail_lines(&key.id));
                }
                lines
            }
            Selection::ActionGroup { target } | Selection::TargetAction { target, .. } => {
                let mut lines =
                    detail_lines_for_node(target, self.details.get(target), &self.model);
                if target.kind == NodeKind::Target {
                    lines.extend(self.target_device_detail_lines(&target.id));
                }
                lines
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
        };
        lines.extend(self.action_detail_lines());
        if let Some(id) = &self.session_override {
            if !matches!(
                self.selection,
                Selection::Section(_) | Selection::Reference { .. }
            ) {
                lines.push(format!("session override: {id}"));
            }
        }
        lines.push(self.parallel_status.clone());
        lines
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
                let selection = Selection::TargetAction {
                    target,
                    action_id: action_id.clone(),
                };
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
        action_id: String,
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
        self.clear_confirm_hits();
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
        self.log_link_focus = None;
        self.log_link_hits.clear();
        self.log_follow = true;
        self.set_status_info("logs cleared");
    }

    fn move_log_link_focus(&mut self, delta: isize) {
        if self.focus != PaneId::Logs || self.edit.is_some() {
            return;
        }
        let links = self.logs.all_links();
        if links.is_empty() {
            self.log_link_focus = None;
            self.set_status_info("no log links");
            return;
        }
        let current = self.log_link_focus.unwrap_or(usize::MAX);
        let next = if current == usize::MAX {
            if delta < 0 {
                links.len() - 1
            } else {
                0
            }
        } else {
            let step = delta.rem_euclid(links.len() as isize) as usize;
            (current.min(links.len() - 1) + step) % links.len()
        };
        self.log_link_focus = Some(next);
        self.log_action_focus = None;
        self.set_status_info(format!(
            "link {}/{}: {}",
            next + 1,
            links.len(),
            sanitize_terminal_text(&links[next].label)
        ));
    }

    fn focused_log_link(&self) -> Option<LogLink> {
        let links = self.logs.all_links();
        let index = self.log_link_focus?;
        links.get(index).cloned()
    }

    fn activate_focused_log_link(&mut self, flags: &Flags, now_ms: u64) -> bool {
        let Some(link) = self.focused_log_link() else {
            return false;
        };
        self.activate_log_link(&link, flags, now_ms);
        true
    }

    fn activate_log_link(&mut self, link: &LogLink, flags: &Flags, now_ms: u64) {
        match &link.target {
            LogLinkTarget::Ref { selector, verb } => {
                let base = selector.split('#').next().unwrap_or(selector);
                let Some(key) = selection_key_from_selector(base, &self.model) else {
                    self.set_status_error(format!(
                        "link rejected: unknown ref {}",
                        sanitize_terminal_text(selector)
                    ));
                    return;
                };
                let action_id = verb.as_deref().map(|verb| format!("target.{verb}"));
                let selection = if let Some(action_id) = action_id {
                    if key.kind == NodeKind::Target
                        && self
                            .target_action_ids_for(&key)
                            .iter()
                            .any(|id| id == &action_id)
                    {
                        self.expanded.insert(key.clone(), true);
                        self.actions_expanded.insert(key.clone(), true);
                        Selection::TargetAction {
                            target: key,
                            action_id,
                        }
                    } else {
                        Selection::Node(key)
                    }
                } else {
                    Selection::Node(key)
                };
                if self.edit_dirty() {
                    self.set_status_error("link blocked: unsaved edits");
                    return;
                }
                self.close_edit_session();
                self.set_selection(selection, flags);
                self.focus_pane(PaneId::Workspace);
                self.set_status_info(format!("link ref {}", sanitize_terminal_text(selector)));
            }
            LogLinkTarget::Artifact { rel }
            | LogLinkTarget::Log { rel }
            | LogLinkTarget::Run { rel }
            | LogLinkTarget::Provenance { rel } => {
                self.open_log_link_preview(rel, None, flags, now_ms);
            }
            LogLinkTarget::Code { path, line, column } => {
                self.open_log_link_preview(path, Some((*line, *column)), flags, now_ms);
            }
        }
    }

    fn open_log_link_preview(
        &mut self,
        rel: &str,
        location: Option<(u32, u32)>,
        _flags: &Flags,
        _now_ms: u64,
    ) {
        let Some(rel) = polyorch_core::event_log::validate_workspace_rel_path(rel) else {
            self.set_status_error("link rejected: invalid workspace path");
            return;
        };
        if self.edit_dirty() {
            self.set_status_error("link blocked: unsaved edits");
            return;
        }
        self.close_edit_session();
        self.invalidate_preview();
        let preview = match self.cached_preview(&rel) {
            Ok(preview) => preview,
            Err(error) => {
                self.set_status_error(format!("link rejected: {}", sanitize_terminal_text(&error)));
                return;
            }
        };
        self.main_view = MainView::File(rel.clone());
        self.main_scroll = 0;
        self.focus_pane(PaneId::Main);
        if let Some((line, column)) = location {
            let width = self.main_viewport().width.max(1) as usize;
            let row = code_link_scroll_row(&preview.lines, width, self.main_wrap, line, column);
            let total = main_preview_rows(self, width).len();
            let viewport = self.main_viewport().height.max(1) as usize;
            self.main_scroll = row.min(total.saturating_sub(viewport));
            self.set_status_info(format!(
                "code link {}:{}:{}",
                sanitize_terminal_text(&rel),
                line,
                column
            ));
        } else {
            self.set_status_info(format!("preview {}", sanitize_terminal_text(&rel)));
        }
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
        self.log_link_focus = None;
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
        if let Err(reason) = self.palette_action_enabled(&ids[next]) {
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
        let Some(action_id) = ids.get(index).cloned() else {
            return;
        };
        self.details_action_focus = Some(index);
        self.dispatch_details_action(&action_id, flags, now_ms);
    }

    fn dispatch_details_action(&mut self, action_id: &str, flags: &Flags, now_ms: u64) {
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
        verb: &str,
    ) -> Result<ExecPlan, String> {
        let selection = normalize_selection_for_execution(selection);
        match &selection {
            Selection::Node(key) => match key.kind {
                NodeKind::Task if verb == "run" => Ok(ExecPlan {
                    verb: verb.to_string(),
                    selector: key.selector(),
                    node: key.clone(),
                    device: None,
                    confirm: false,
                }),
                NodeKind::Task => Err("task supports run only (r)".to_string()),
                NodeKind::Device => Err("select a target".to_string()),
                NodeKind::Env | NodeKind::Deps | NodeKind::Exec => {
                    Err("read-only config node selected".to_string())
                }
                NodeKind::Target => {
                    self.target_verb_enabled(key, verb)?;
                    Ok(ExecPlan {
                        verb: verb.to_string(),
                        selector: key.selector(),
                        node: key.clone(),
                        device: None,
                        confirm: false,
                    })
                }
            },
            Selection::ActionGroup { .. } | Selection::TargetAction { .. } => {
                Err("no target selected".to_string())
            }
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

    #[cfg(test)]
    fn exec_plan_for_selection(&self, verb: &str) -> Result<ExecPlan, String> {
        self.exec_plan_for_selection_value(&self.selection, verb)
    }

    fn start_execution(&mut self, verb: &str, flags: &Flags) {
        if let Some(reason) = self.disabled {
            self.set_status_error(format!("action disabled: {reason}"));
            return;
        }
        if self.running.is_some() {
            self.set_status_error("execution already running");
            return;
        }
        if !self.guard_edit(PendingAction::ExecutionStart(verb.to_string())) {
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
            device,
            confirm,
        } = plan;
        let queued_ref = format!("{selector}#{verb}");
        self.mark_action_ref(&queued_ref, Some(&verb), ActionState::Queued, None);
        let flags_clone = self.effective_flags(flags);
        let worker_selector = selector.clone();
        let worker_verb = verb.clone();
        let (tx, rx) = mpsc::sync_channel::<UiEvent>(UI_CHANNEL_BOUND);
        let handle = std::thread::spawn(move || {
            let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
                let request = TuiExecRequest {
                    verb: worker_verb.clone(),
                    selector: worker_selector.clone(),
                    device: device.clone(),
                    confirm,
                };
                let mut writer = EventWriter::new(tx.clone());
                let event_tx = tx.clone();
                let mut observer = |value: &Value| {
                    // Bounded channel backpressure: never drop lifecycle or
                    // diagnostic events, and keep taskLog delivery lossless.
                    let _ = event_tx.send(UiEvent::Event(value.clone()));
                };
                let code = run_with_mode_observer_options(
                    &flags_clone,
                    &request,
                    &mut writer,
                    StreamSignalMode::External,
                    &mut observer,
                    true,
                );
                drop(writer);
                code
            }));
            let code = match outcome {
                Ok(code) => code,
                Err(_) => {
                    let line = format!(
                        "error {}: worker panic; child group aborted",
                        sanitize_terminal_text(&worker_verb)
                    );
                    let _ = tx.send(UiEvent::Line(line));
                    1
                }
            };
            let _ = tx.send(UiEvent::Done {
                verb: worker_verb,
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
            task_finished_event: false,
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
        self.invalidate_all_actions();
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

    fn refresh_effective(&mut self, flags: &Flags) {
        let effective = self.effective_flags(flags);
        let list =
            query_data("list", None, &effective).map_err(|error| render_error("list", &error));
        let graph = if list.is_ok() {
            query_data("graph", None, &effective).map_err(|error| render_error("graph", &error))
        } else {
            Err(String::new())
        };
        let doctor = if list.is_ok() && graph.is_ok() {
            query_data("doctor", None, &effective).map_err(|error| render_error("doctor", &error))
        } else {
            Err(String::new())
        };
        self.refresh_from_queries_with_doctor(list, graph, doctor, &effective);
    }

    fn refresh(&mut self, flags: &Flags) {
        if !self.guard_edit(PendingAction::Refresh) {
            return;
        }
        if self.in_device_context() {
            self.device_refresh_action(flags);
            return;
        }
        self.refresh_effective(flags);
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
                let _ = self.dispatch_action(&action_id, flags, now_ms);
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
                self.start_execution(&verb, flags);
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

    fn full_screen_context(&self, verb: &str) -> Result<ExecPlan, String> {
        let selection = execution_context(self).map_err(str::to_string)?;
        self.exec_plan_for_selection_value(&selection, verb)
    }

    fn request_execution(&mut self, verb: &str, flags: &Flags, now_ms: u64) -> KeyOutcome {
        if let Some(reason) = self.disabled {
            self.set_status_error(format!("action disabled: {reason}"));
            return KeyOutcome::Continue;
        }
        if self.running.is_some() {
            self.set_status_error("execution already running");
            return KeyOutcome::Continue;
        }
        if !self.guard_edit(PendingAction::ExecutionStart(verb.to_string())) {
            return KeyOutcome::Continue;
        }
        let effective = self.effective_flags(flags);
        if verb == "install" && !effective.replace {
            match self.full_screen_context(verb) {
                Ok(plan) => {
                    match crate::run::preflight_install_for_target(&effective, &plan.selector) {
                        Ok(Some(report)) if report.needs_replace() => {
                            self.modal_error = None;
                            self.clear_confirm_hits();
                            self.palette_open = false;
                            self.confirm = Some(ConfirmKind::InstallOverwrite {
                                target: Selection::Node(plan.node.clone()),
                                prefix: report.prefix.clone(),
                                summary: report.summary(),
                            });
                            return KeyOutcome::Continue;
                        }
                        Ok(_) => {}
                        Err(reason) => {
                            self.set_status_error(format!("install preflight failed: {reason}"));
                            return KeyOutcome::Continue;
                        }
                    }
                }
                Err(status) => {
                    self.set_status_error(status);
                    return KeyOutcome::Continue;
                }
            }
        }
        let _ = now_ms;
        match self.full_screen_context(verb) {
            Ok(plan) => self.spawn_execution(plan, flags),
            Err(status) => self.set_status_error(status),
        }
        KeyOutcome::Continue
    }

    fn request_device_object_action(
        &mut self,
        action_id: &str,
        flags: &Flags,
        _now_ms: u64,
    ) -> KeyOutcome {
        if let Some(reason) = self.disabled {
            self.set_status_error(format!("action disabled: {reason}"));
            return KeyOutcome::Continue;
        }
        if flags.frozen || self.frozen {
            self.set_status_error("action disabled: frozen");
            return KeyOutcome::Continue;
        }
        if self.running.is_some() {
            self.set_status_error("action disabled: execution already running");
            return KeyOutcome::Continue;
        }
        let Some(device_id) = self.selected_device_id() else {
            self.set_status_error("action disabled: select a device");
            return KeyOutcome::Continue;
        };
        let effective = self.effective_flags(flags);
        let (_root, _manifest, cfg) = match crate::load_config(&effective) {
            Ok(value) => value,
            Err(error) => {
                self.set_status_error(format!(
                    "device action failed: {}",
                    sanitize_terminal_text(&error.diagnostic.message)
                ));
                return KeyOutcome::Continue;
            }
        };
        let Some(profile) = cfg.devices.get(&device_id) else {
            self.set_status_error(format!(
                "action disabled: unknown device profile `{}`",
                sanitize_terminal_text(&device_id)
            ));
            return KeyOutcome::Continue;
        };
        if matches!(action_id, "device.start" | "device.stop") && profile.kind == "physical" {
            self.set_status_error("action disabled: unsupported capability");
            return KeyOutcome::Continue;
        }
        if !self.guard_edit(PendingAction::ExecutionStart(action_id.to_string())) {
            return KeyOutcome::Continue;
        }
        if action_id == "device.start" {
            let plan = ExecPlan {
                verb: "device-start".to_string(),
                selector: device_id.clone(),
                node: NodeKey::new(NodeKind::Device, device_id),
                device: None,
                confirm: false,
            };
            self.spawn_execution(plan, flags);
            return KeyOutcome::Continue;
        }
        let message = match action_id {
            "device.stop" => format!(
                "stop {} \"{}\"? Running apps will be stopped; app data is not deleted.",
                sanitize_or_dash(&profile.kind),
                sanitize_or_dash(&device_id)
            ),
            "device.erase" => format!(
                "erase {} \"{}\"? Device data will be wiped.",
                sanitize_or_dash(&profile.kind),
                sanitize_or_dash(&device_id)
            ),
            "device.delete" => format!(
                "delete {} \"{}\"? Synthetic device object will be removed.",
                sanitize_or_dash(&profile.kind),
                sanitize_or_dash(&device_id)
            ),
            _ => return KeyOutcome::Continue,
        };
        self.modal_error = None;
        self.clear_confirm_hits();
        self.confirm = Some(ConfirmKind::DeviceAction {
            action_id: action_id.to_string(),
            target_id: None,
            device_id,
            message,
        });
        KeyOutcome::Continue
    }

    fn request_device_action(
        &mut self,
        action_id: &str,
        flags: &Flags,
        _now_ms: u64,
    ) -> KeyOutcome {
        if let Some(reason) = self.disabled {
            self.set_status_error(format!("action disabled: {reason}"));
            return KeyOutcome::Continue;
        }
        if flags.frozen || self.frozen {
            self.set_status_error("action disabled: frozen");
            return KeyOutcome::Continue;
        }
        if self.running.is_some() {
            self.set_status_error("action disabled: execution already running");
            return KeyOutcome::Continue;
        }
        if !self.guard_edit(PendingAction::ExecutionStart(action_id.to_string())) {
            return KeyOutcome::Continue;
        }
        let selection = match execution_context(self) {
            Ok(selection) => selection,
            Err(reason) => {
                self.set_status_error(format!("action disabled: {reason}"));
                return KeyOutcome::Continue;
            }
        };
        let Some(target_key) = selection_parent_target(&selection).cloned() else {
            self.set_status_error("action disabled: no target selected");
            return KeyOutcome::Continue;
        };
        let effective = self.effective_flags(flags);
        let (_root, _manifest, cfg) = match crate::load_config(&effective) {
            Ok(value) => value,
            Err(error) => {
                self.set_status_error(format!(
                    "device action failed: {}",
                    sanitize_terminal_text(&error.diagnostic.message)
                ));
                return KeyOutcome::Continue;
            }
        };
        let target_id = target_key.id.clone();
        let Some(target) = cfg.targets.get(&target_id) else {
            self.set_status_error(format!(
                "action disabled: unknown target `{}`",
                sanitize_terminal_text(&target_id)
            ));
            return KeyOutcome::Continue;
        };
        let Some(binding) = &target.device else {
            self.set_status_error("action disabled: no device binding");
            return KeyOutcome::Continue;
        };
        let device_id = self
            .session_devices
            .get(&target_id)
            .cloned()
            .or_else(|| binding.device.clone());
        let Some(device_id) = device_id else {
            self.open_device_chooser(&target_id, Some(action_id.to_string()), flags);
            return KeyOutcome::Continue;
        };
        let Some(profile) = cfg.devices.get(&device_id) else {
            self.set_status_error(format!(
                "action disabled: unknown device profile `{}`",
                sanitize_terminal_text(&device_id)
            ));
            return KeyOutcome::Continue;
        };
        if let Some(reason) =
            device_profile_static_reason(&binding.artifact.kind, &device_id, profile)
        {
            self.set_status_error(format!("action disabled: {reason}"));
            return KeyOutcome::Continue;
        }
        if action_id == "device.uninstall" {
            self.modal_error = None;
            self.clear_confirm_hits();
            self.palette_open = false;
            self.confirm = Some(ConfirmKind::DeviceAction {
                action_id: action_id.to_string(),
                target_id: Some(target_id),
                device_id: device_id.clone(),
                message: format!(
                    "uninstall {} from {}? App data will be removed.",
                    sanitize_or_dash(&binding.app_id),
                    sanitize_or_dash(&device_id)
                ),
            });
            return KeyOutcome::Continue;
        }
        let verb = match action_id {
            "device.run" => "device-run",
            "device.install" => "device-install",
            "device.stop_app" => "device-stop-app",
            _ => return KeyOutcome::Continue,
        };
        let plan = ExecPlan {
            verb: verb.to_string(),
            selector: target_key.selector(),
            node: target_key,
            device: Some(device_id),
            confirm: false,
        };
        self.spawn_execution(plan, flags);
        KeyOutcome::Continue
    }

    fn request_deps_action(&mut self, action_id: &str, flags: &Flags) -> KeyOutcome {
        if let Some(reason) = self.disabled {
            self.set_status_error(format!("action disabled: {reason}"));
            return KeyOutcome::Continue;
        }
        if self.running.is_some() {
            self.set_status_error("action disabled: execution already running");
            return KeyOutcome::Continue;
        }
        let selection = match execution_context(self) {
            Ok(selection) => selection,
            Err(reason) => {
                self.set_status_error(format!("action disabled: {reason}"));
                return KeyOutcome::Continue;
            }
        };
        let Selection::Node(key) = selection else {
            self.set_status_error("action disabled: select a dependency binding");
            return KeyOutcome::Continue;
        };
        if key.kind != NodeKind::Deps {
            self.set_status_error("action disabled: select a dependency binding");
            return KeyOutcome::Continue;
        }
        let verb = if action_id == "deps.verify" {
            "deps-verify"
        } else {
            "deps-install"
        };
        if !self.guard_edit(PendingAction::ExecutionStart(verb.to_string())) {
            return KeyOutcome::Continue;
        }
        let plan = ExecPlan {
            verb: verb.to_string(),
            selector: key.id.clone(),
            node: key,
            device: None,
            confirm: false,
        };
        self.spawn_execution(plan, flags);
        KeyOutcome::Continue
    }

    fn revalidate_device_confirm(
        &self,
        action_id: &str,
        target_id: Option<&str>,
        device_id: &str,
        flags: &Flags,
    ) -> Result<ExecPlan, String> {
        if let Some(reason) = self.disabled {
            return Err(reason.to_string());
        }
        if flags.frozen || self.frozen {
            return Err("frozen".to_string());
        }
        if self.running.is_some() {
            return Err("execution already running".to_string());
        }
        let effective = self.effective_flags(flags);
        let (_root, _manifest, cfg) =
            crate::load_config(&effective).map_err(|error| error.diagnostic.message.clone())?;
        if let Some(target_id) = target_id {
            let selection_target = selection_parent_target(&self.selection)
                .map(|key| key.id.as_str())
                .ok_or_else(|| "selection changed".to_string())?;
            if selection_target != target_id {
                return Err("selection changed".to_string());
            }
            let target = cfg
                .targets
                .get(target_id)
                .ok_or_else(|| "target removed".to_string())?;
            let binding = target
                .device
                .as_ref()
                .ok_or_else(|| "device binding removed".to_string())?;
            let effective_device = self
                .session_devices
                .get(target_id)
                .cloned()
                .or_else(|| binding.device.clone())
                .ok_or_else(|| "device selection removed".to_string())?;
            if effective_device != device_id {
                return Err("device selection changed".to_string());
            }
            let profile = cfg
                .devices
                .get(device_id)
                .ok_or_else(|| "device profile removed".to_string())?;
            if let Some(reason) =
                device_profile_static_reason(&binding.artifact.kind, device_id, profile)
            {
                return Err(reason);
            }
            let verb = match action_id {
                "device.uninstall" => "device-uninstall",
                _ => return Err("unsupported device action".to_string()),
            };
            return Ok(ExecPlan {
                verb: verb.to_string(),
                selector: format!("target:{target_id}"),
                node: NodeKey::new(NodeKind::Target, target_id),
                device: Some(device_id.to_string()),
                confirm: true,
            });
        }
        if self.selected_device_id().as_deref() != Some(device_id) {
            return Err("selection changed".to_string());
        }
        let profile = cfg
            .devices
            .get(device_id)
            .ok_or_else(|| "device profile removed".to_string())?;
        if profile.kind == "physical" {
            return Err("unsupported capability".to_string());
        }
        let verb = match action_id {
            "device.stop" => "device-stop",
            "device.erase" => "device-erase",
            "device.delete" => "device-delete",
            _ => return Err("unsupported device action".to_string()),
        };
        Ok(ExecPlan {
            verb: verb.to_string(),
            selector: device_id.to_string(),
            node: NodeKey::new(NodeKind::Device, device_id),
            device: None,
            confirm: true,
        })
    }

    fn confirm_cancel(&mut self) {
        let device_cancel = matches!(self.confirm, Some(ConfirmKind::DeviceAction { .. }));
        let install_overwrite = matches!(self.confirm, Some(ConfirmKind::InstallOverwrite { .. }));
        if matches!(
            self.confirm,
            Some(
                ConfirmKind::Clean { .. }
                    | ConfirmKind::Deploy { .. }
                    | ConfirmKind::CleanStaging { .. }
            )
        ) || install_overwrite
        {
            self.palette_open = false;
        }
        self.confirm = None;
        self.modal_error = None;
        self.clear_confirm_hits();
        self.cancel_drag();
        if install_overwrite {
            self.set_status_info("install replacement cancelled; destination unchanged");
        }
        if device_cancel {
            self.set_status_info("device action cancelled");
        }
    }

    fn confirm_accept(&mut self, flags: &Flags, now_ms: u64) -> KeyOutcome {
        let Some(confirm) = self.confirm.clone() else {
            return KeyOutcome::Continue;
        };
        match confirm {
            ConfirmKind::DeviceAction {
                action_id,
                target_id,
                device_id,
                ..
            } => {
                self.confirm = None;
                self.modal_error = None;
                self.clear_confirm_hits();
                self.palette_open = false;
                match self.revalidate_device_confirm(
                    &action_id,
                    target_id.as_deref(),
                    &device_id,
                    flags,
                ) {
                    Ok(plan) => self.spawn_execution(plan, flags),
                    Err(reason) => {
                        self.set_status_error(format!("device confirmation invalidated: {reason}"));
                    }
                }
                KeyOutcome::Continue
            }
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
            ConfirmKind::Deploy { target } => {
                let current = selection_parent_target(&self.selection)
                    .map(|key| Selection::Node(key.clone()))
                    .unwrap_or(Selection::Section(NodeKind::Target));
                if target == current && self.palette_action_enabled("target.deploy").is_ok() {
                    self.confirm = None;
                    self.modal_error = None;
                    self.clear_confirm_hits();
                    self.palette_open = false;
                    self.execute_action("target.deploy", flags, now_ms);
                } else {
                    self.confirm = None;
                    self.modal_error = None;
                    self.clear_confirm_hits();
                    self.palette_open = false;
                    if let Err(reason) = self.palette_action_enabled("target.deploy") {
                        self.set_status_error(format!("action disabled: {reason}"));
                    } else {
                        self.set_status_error("deploy confirmation invalidated");
                    }
                }
                KeyOutcome::Continue
            }
            ConfirmKind::InstallOverwrite { target, .. } => {
                let current = selection_parent_target(&self.selection)
                    .map(|key| Selection::Node(key.clone()))
                    .unwrap_or(Selection::Section(NodeKind::Target));
                if target == current && self.palette_action_enabled("target.install").is_ok() {
                    self.confirm = None;
                    self.modal_error = None;
                    self.clear_confirm_hits();
                    self.palette_open = false;
                    let mut replaced_flags = flags.clone();
                    replaced_flags.replace = true;
                    let _ = self.request_execution("install", &replaced_flags, now_ms);
                } else {
                    self.confirm = None;
                    self.modal_error = None;
                    self.clear_confirm_hits();
                    self.palette_open = false;
                    if let Err(reason) = self.palette_action_enabled("target.install") {
                        self.set_status_error(format!("action disabled: {reason}"));
                    } else {
                        self.set_status_error("install confirmation invalidated");
                    }
                }
                KeyOutcome::Continue
            }
            ConfirmKind::CleanStaging { .. } => {
                self.confirm = None;
                self.modal_error = None;
                self.clear_confirm_hits();
                self.palette_open = false;
                match crate::load_config(flags) {
                    Ok((root, _manifest, cfg)) => match crate::staging_cleanup::plan(&root, &cfg) {
                        Ok(plan) if plan.legacy.is_empty() => {
                            self.set_status_info("no legacy staging entries to clean");
                        }
                        Ok(plan) => match crate::staging_cleanup::execute(&plan) {
                            Ok(deleted) => self.set_status_success(format!(
                                "removed {} legacy staging entries",
                                deleted.len()
                            )),
                            Err(error) => self.set_status_error(format!(
                                "staging cleanup failed: {}",
                                error.diagnostic.message
                            )),
                        },
                        Err(error) => self.set_status_error(format!(
                            "staging cleanup refused: {}",
                            error.diagnostic.message
                        )),
                    },
                    Err(error) => self.set_status_error(format!(
                        "staging cleanup failed: {}",
                        error.diagnostic.message
                    )),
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
    verb: String,
    selector: String,
    node: NodeKey,
    device: Option<String>,
    confirm: bool,
}

fn help_content() -> Vec<&'static str> {
    vec![
        "Keybindings",
        "Layout: IDE at width >= 100 and body >= 18; otherwise Compact/Stacked/Single fallback with four focusable views Workspace, Files (full body), Main, Logs; footer Files/Back toggles full-body Files",
        "Panes: Workspace and Files sidebar; Main Details/preview/edit; Logs below Main",
        "Layout: z toggles pane zoom; h folds/expands focused tool pane; click title buttons or collapsed stubs; rail restores hidden sidebar",
        "Workspace: j/k/Up/Down select; PgUp/PgDn/Home/End; Enter/Space expand/run or jump; Left/Right collapse/expand; target Actions group lists Configure/Build/Test/Pack/Run/Clean/Install/Deploy plus bound custom actions (unsupported disabled with reason); / filter",
        "Files: j/k select; Enter/Space or double-click file previews in Main; Right/Left or click toggles dirs; n new file; N new folder; F2 rename; Delete delete; e edit; a Show all; / filter; default-visible dot directories (protected dirs stay read-only)",
        "Main: j/k/PgUp/PgDn/Home/End scroll; w wrap; e edit previewed file; Details action bar Left/Right focus action buttons, Enter run, Esc leave focus; Esc back to last navigator; / filter workspace",
        "Logs: j/k/PgUp/PgDn/Home/End scroll; f follow; w wrap; Clear l; g/G top/bottom; Logs action bar Left/Right focus action buttons, Enter run; x cancel running execution",
        "Log links: n/p next/previous link; Enter or click activates; ref selects Workspace target/action, artifact/log/run/provenance/code opens read-only Main preview (code scrolls to line:column); editing still needs Ctrl-E; links are workspace-relative and safe-fs validated",
        "Edit: type text; Enter newline; Tab spaces; arrows/Home/End/PgUp/PgDn; Ctrl-S save; Ctrl-Z undo; Ctrl-Y redo; Esc exit with unsaved guard",
        "Edit gate: Ctrl-E toggles editing (default off); --dry-run/--frozen lock editing off; writes refused while off; [ro] marks protected/read-only files; save statuses report saved <rel> with durability best-effort/unconfirmed variants",
        "Hidden directories such as .pixi/.polyorch/.git are default-visible dot directories (protected dirs stay read-only); Show all reveals hidden dotfiles",
        "Execution: C/b/t/p/r/c/i/D target actions from Workspace or Main Details; Details action bar mirrors all actions with disabled reasons; task supports run only (r); x/Ctrl-C cancel; q quits (reaps child); Ctrl-Z suspend outside Edit",
        "Action Palette: Ctrl-P or : opens; type to filter; Up/Down select; Enter run; Esc close; clean and deploy require confirmation",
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

fn parallel_setting_arg(setting: polyorch_config::ParallelSetting) -> String {
    match setting {
        polyorch_config::ParallelSetting::Auto => "auto".to_string(),
        polyorch_config::ParallelSetting::Fixed(n) => n.to_string(),
    }
}

fn setting_json_display(setting: polyorch_config::ParallelSetting) -> String {
    parallel_setting_arg(setting)
}

fn requested_from_flags(
    flags: &Flags,
) -> Option<(
    polyorch_config::ParallelSetting,
    polyorch_config::ParallelSetting,
)> {
    let (_, _, config) = crate::load_config(flags).ok()?;
    let requested =
        crate::parallel_policy::resolve_requested(&config, flags.jobs, flags.workers).ok()?;
    Some((requested.jobs, requested.workers))
}

fn resolved_status_text(
    flags: &Flags,
    override_setting: Option<(
        polyorch_config::ParallelSetting,
        polyorch_config::ParallelSetting,
    )>,
) -> (String, String) {
    let requested = if let Some((jobs, workers)) = override_setting {
        Some(crate::parallel_policy::RequestedParallel {
            jobs,
            workers,
            jobs_source: "session",
            workers_source: "session",
        })
    } else {
        crate::load_config(flags).ok().and_then(|(_, _, config)| {
            crate::parallel_policy::resolve_requested(&config, flags.jobs, flags.workers).ok()
        })
    };
    let Some(requested) = requested else {
        return ("parallel: auto".to_string(), "P:auto".to_string());
    };
    let resolved = crate::parallel_policy::resolve_effective(&requested);
    match resolved {
        Ok(resolved) => {
            let short = format!(
                "{}/{} {}",
                resolved.jobs, resolved.workers, resolved.jobs_source
            );
            let full = crate::parallel_policy::summary_line(&resolved);
            (full, short)
        }
        Err(_) => ("parallel: invalid".to_string(), "P:invalid".to_string()),
    }
}

fn parallel_status_text(
    flags: &Flags,
    override_setting: Option<(
        polyorch_config::ParallelSetting,
        polyorch_config::ParallelSetting,
    )>,
) -> String {
    resolved_status_text(flags, override_setting).0
}

fn parallel_compact_text(
    flags: &Flags,
    override_setting: Option<(
        polyorch_config::ParallelSetting,
        polyorch_config::ParallelSetting,
    )>,
) -> String {
    format!("P:{}", resolved_status_text(flags, override_setting).1)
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
            ConfirmKind::Deploy { target } => Some(format!(
                "Deploy {}? Y/Enter confirm, N/Esc cancel",
                sanitize_terminal_text(&selection_selector(target))
            )),
            ConfirmKind::InstallOverwrite {
                prefix, summary, ..
            } => Some(format!(
                "Replace install prefix {} ({})? Y/Enter confirm, N/Esc cancel",
                sanitize_terminal_text(prefix),
                sanitize_terminal_text(summary)
            )),
            ConfirmKind::CleanStaging { entries } => Some(format!(
                "Clean stale staging entries ({})? y/Y confirm, Enter/N/Esc cancel",
                sanitize_terminal_text(&entries.join(", "))
            )),
            ConfirmKind::DeviceAction {
                action_id, message, ..
            } => {
                let label = action_id.strip_prefix("device.").unwrap_or(action_id);
                Some(format!(
                    "Confirm device {label}: {} Y/Enter confirm, N/Esc cancel",
                    sanitize_terminal_text(message)
                ))
            }
        }
    } else if app.parallel_modal {
        Some(format!(
            "parallel settings: jobs[{}] workers[{}]  (Tab switch, Enter apply, Ctrl-R reset, Esc cancel)",
            sanitize_terminal_text(&app.parallel_jobs_input),
            sanitize_terminal_text(&app.parallel_workers_input)
        ))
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
    let device = app
        .selected_device_status_text()
        .map(|text| format!("  {text}"))
        .unwrap_or_default();
    if compact {
        format!("  e:{edit} a:{all} z:{zoom}{device}")
    } else {
        format!("  edit:{edit}  all:{all}  zoom:{zoom}{device}")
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
    if app.device_chooser.is_some() {
        return (
            vec![
                FooterHint::plain("Up/Down select"),
                FooterHint::plain("Enter select"),
                FooterHint::plain("Esc cancel"),
                FooterHint::plain("F5 refresh"),
            ],
            Vec::new(),
            leading,
        );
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
        PaneId::Workspace => {
            if matches!(&app.selection, Selection::Node(key) if key.kind == NodeKind::Deps) {
                vec![
                    footer_action_hint("deps.install"),
                    footer_action_hint("deps.verify"),
                    footer_action_hint("view.filter"),
                ]
            } else if matches!(&app.selection, Selection::Node(key) if key.kind == NodeKind::Env) {
                let mut hints = vec![footer_action_hint("env.activate")];
                if app.session_override.is_some() {
                    hints.push(footer_action_hint("env.reset"));
                }
                hints.push(footer_action_hint("view.filter"));
                hints
            } else {
                let mut hints: Vec<FooterHint> = Vec::new();
                for action_id in ["target.build", "target.test"] {
                    if app.palette_action_enabled(action_id).is_ok() {
                        hints.push(footer_action_hint(action_id));
                    }
                }
                if app.palette_action_enabled(run_action).is_ok() {
                    hints.push(footer_action_hint(run_action));
                }
                hints.push(footer_action_hint("view.filter"));
                hints
            }
        }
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
            FooterHint::plain("n/p links"),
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
            Row::Node(key) if key.kind == NodeKind::Device => {
                let (glyph, state) = app.device_row_state(&key.id);
                let disabled = if app.frozen {
                    "  (disabled: frozen)"
                } else {
                    ""
                };
                let meta = app
                    .device_meta
                    .get(&key.id)
                    .map(|meta| format!("  {}/{}", meta.provider, meta.kind))
                    .unwrap_or_default();
                lines.push(Line::styled(
                    format!(
                        "  {glyph} {}  {}{}{}",
                        sanitize_or_dash(&key.id),
                        state,
                        meta,
                        disabled
                    ),
                    base,
                ));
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
                let (state_text, style) = if key.kind == NodeKind::Target {
                    if let Some(last) = app.target_last_action.get(key) {
                        (
                            format!(" [{} {}]", last.state.label(), last.verb),
                            action_state_style(last.state, app.color).patch(base),
                        )
                    } else {
                        (
                            state.label().to_string(),
                            state_style(state, app.color).patch(base),
                        )
                    }
                } else {
                    (
                        state.label().to_string(),
                        state_style(state, app.color).patch(base),
                    )
                };
                let active_marker = if key.kind == NodeKind::Env
                    && app.model.active_env_ids.iter().any(|id| id == &key.id)
                {
                    " [active]"
                } else {
                    ""
                };
                lines.push(Line::from(vec![
                    Span::styled(
                        format!(
                            "  {}{}{}",
                            expander,
                            sanitize_or_dash(&key.id),
                            active_marker
                        ),
                        base,
                    ),
                    Span::styled(state_text, style),
                ]));
            }
            Row::ActionGroup { target } => {
                let glyph = if app.actions_group_expanded(target) {
                    "▾"
                } else {
                    "▸"
                };
                lines.push(Line::styled(format!("    {glyph} Actions"), base));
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
                    None => action_id
                        .strip_prefix("target.")
                        .unwrap_or(action_id)
                        .to_string(),
                };
                let disabled_reason = app.target_action_disabled_reason(target, action_id);
                let enabled = disabled_reason.is_none();
                let suffix = match disabled_reason {
                    Some(reason) => format!(" (disabled: {reason})"),
                    None => String::new(),
                };
                let action_state = app.action_state_for_action(target, action_id);
                let duration = app.action_duration_for_action(target, action_id);
                let badge = if action_state == ActionState::Idle {
                    String::new()
                } else {
                    match duration {
                        Some(ms) => format!(" [{} {ms}ms]", action_state.label()),
                        None => format!(" [{}]", action_state.label()),
                    }
                };
                let mut style = if action_state != ActionState::Idle {
                    action_state_style(action_state, app.color).patch(base)
                } else {
                    base
                };
                if !enabled {
                    style = style.add_modifier(Modifier::DIM);
                }
                lines.push(Line::styled(format!("      {label}{badge}{suffix}"), style));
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
                lines.push(Line::styled(format!("  {}", sanitize_or_dash(text)), base));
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

fn details_action_ids(app: &App) -> Vec<String> {
    let mut ids = Vec::new();
    match &app.selection {
        Selection::Node(key) if key.kind == NodeKind::Target => {
            ids.extend(app.target_action_ids_for(key));
            if app.target_devices.contains_key(&key.id) {
                for id in [
                    "device.run",
                    "device.install",
                    "device.stop_app",
                    "device.uninstall",
                    "device.change",
                ] {
                    ids.push(id.to_string());
                }
            }
        }
        Selection::ActionGroup { target } | Selection::TargetAction { target, .. }
            if target.kind == NodeKind::Target =>
        {
            ids.extend(app.target_action_ids_for(target));
            if app.target_devices.contains_key(&target.id) {
                for id in [
                    "device.run",
                    "device.install",
                    "device.stop_app",
                    "device.uninstall",
                    "device.change",
                ] {
                    ids.push(id.to_string());
                }
            }
        }
        Selection::Node(key) if key.kind == NodeKind::Device => {
            for id in [
                "device.start",
                "device.stop",
                "device.erase",
                "device.delete",
            ] {
                ids.push(id.to_string());
            }
        }
        Selection::Node(key) if key.kind == NodeKind::Task => ids.push("task.run".to_string()),
        Selection::Node(key) if key.kind == NodeKind::Deps => {
            ids.push("deps.install".to_string());
            ids.push("deps.verify".to_string());
        }
        Selection::Node(key) if key.kind == NodeKind::Env => {
            ids.push("env.activate".to_string());
            if app.session_override.is_some() {
                ids.push("env.reset".to_string());
            }
        }
        _ => {}
    }
    if app.running.is_some() {
        ids.push("execution.cancel".to_string());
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

fn action_bar_row_count(ids: &[String], width: u16) -> u16 {
    if ids.is_empty() || width == 0 {
        return 0;
    }
    let actions: Vec<String> = ids
        .iter()
        .filter_map(|id| action_button_label(id).map(|(_, _)| id.clone()))
        .collect();
    if actions.is_empty() {
        return 0;
    }
    let full_width = actions
        .iter()
        .filter_map(|id| action_button_label(id).map(|(full, _)| full))
        .map(|label| display_width(&label))
        .sum::<usize>()
        + actions.len().saturating_sub(1);
    if full_width <= width as usize {
        return 1;
    }
    let mut rows = 1u16;
    let mut used = 0usize;
    let width = width as usize;
    for id in &actions {
        let label_width = action_button_label(id)
            .map(|(_, compact)| display_width(&compact))
            .unwrap_or(0);
        let needed = if used == 0 {
            label_width
        } else {
            used + 1 + label_width
        };
        if needed > width && used > 0 {
            rows = rows.saturating_add(1);
            used = label_width;
        } else {
            used = needed;
        }
    }
    rows
}

fn details_action_bar_height(app: &App, inner_width: u16, inner_height: u16) -> u16 {
    if inner_height == 0 {
        return 0;
    }
    let rows = action_bar_row_count(&details_action_ids(app), inner_width);
    rows.min(inner_height)
}

fn details_content_inner(app: &App, inner: Rect) -> Rect {
    let bar_height = details_action_bar_height(app, inner.width, inner.height);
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
    action_id: String,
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

fn action_button_label(action_id: &str) -> Option<(String, String)> {
    if let Some(action) = action_def(action_id) {
        return Some((
            detail_action_button_label(action, false),
            detail_action_button_label(action, true),
        ));
    }
    let key = action_id.strip_prefix("target.")?;
    Some((format!("[{key}]"), format!("[{key}]")))
}

fn action_bar_buttons(app: &App, ids: &[String], inner: Rect) -> Vec<DetailActionButton> {
    if ids.is_empty() || inner.width == 0 || inner.height == 0 {
        return Vec::new();
    }
    let actions: Vec<(usize, String, (String, String))> = ids
        .iter()
        .enumerate()
        .filter_map(|(index, id)| action_button_label(id).map(|labels| (index, id.clone(), labels)))
        .collect();
    let full: Vec<String> = actions
        .iter()
        .map(|(_, _, labels)| labels.0.clone())
        .collect();
    let compact: Vec<String> = actions
        .iter()
        .map(|(_, _, labels)| labels.1.clone())
        .collect();
    let width = inner.width as usize;
    let full_width =
        full.iter().map(|label| display_width(label)).sum::<usize>() + full.len().saturating_sub(1);
    let labels = if full_width <= width { full } else { compact };
    let mut buttons = Vec::new();
    let mut x = inner.x;
    let mut y = inner.y;
    let right = inner.x.saturating_add(inner.width);
    let bottom = inner.y.saturating_add(inner.height);
    for ((index, action_id, _), label) in actions.into_iter().zip(labels) {
        let label_width = display_width(&label) as u16;
        if x > inner.x && x.saturating_add(label_width) > right {
            x = inner.x;
            y = y.saturating_add(1);
        }
        if y >= bottom {
            break;
        }
        let visible_width = right.saturating_sub(x).min(label_width);
        if visible_width == 0 {
            break;
        }
        let enabled = app.palette_action_enabled(&action_id).is_ok();
        buttons.push(DetailActionButton {
            index,
            action_id,
            label,
            rect: Rect::new(x, y, visible_width, 1),
            enabled,
        });
        x = x.saturating_add(label_width).saturating_add(1);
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
            action_id: button.action_id.clone(),
            index: button.index,
        });
    }
}

fn logs_action_buttons(app: &App, inner: Rect) -> Vec<DetailActionButton> {
    let ids: Vec<String> = logs_action_ids()
        .iter()
        .map(|id| (*id).to_string())
        .collect();
    action_bar_buttons(app, &ids, inner)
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

fn event_lines(
    app: &mut App,
    rows: Vec<LogRow>,
    inner_h: usize,
    content_inner: Rect,
) -> Vec<Line<'static>> {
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
    let focused = app.focused_log_link();
    let mut lines = Vec::with_capacity(rows.len());
    for (row_index, row) in rows.into_iter().enumerate() {
        let base = log_style(row.tone, app.color);
        let mut spans: Vec<Span<'static>> = Vec::new();
        let mut col = 0usize;
        for segment in &row.spans {
            let width = display_width(&segment.text);
            let style = match &segment.link {
                Some(link) => {
                    if focused.as_ref().is_some_and(|focused| {
                        focused.target == link.target && focused.label == link.label
                    }) {
                        base.add_modifier(
                            Modifier::REVERSED | Modifier::BOLD | Modifier::UNDERLINED,
                        )
                    } else {
                        base.add_modifier(Modifier::UNDERLINED)
                    }
                }
                None => base,
            };
            if let Some(link) = &segment.link {
                if width > 0 && col < content_inner.width as usize {
                    let available = content_inner.width as usize - col;
                    let hit_width = width.min(available) as u16;
                    if (row_index as u16) < content_inner.height && hit_width > 0 {
                        app.log_link_hits.push(LogLinkHit {
                            rect: Rect::new(
                                content_inner.x + col as u16,
                                content_inner.y + row_index as u16,
                                hit_width,
                                1,
                            ),
                            link: link.clone(),
                        });
                    }
                }
            }
            spans.push(Span::styled(segment.text.clone(), style));
            col += width;
        }
        lines.push(Line::from(spans));
    }
    lines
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
        let total = edit_total_rows(&app.edit, width);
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
            action_id: action_id.clone(),
        };
        app.activate_target_action(selection, action_id.clone(), flags, now_ms);
        app.ensure_selection_visible_layout();
        return;
    }
    let col_in = column - inner.x;
    let expander_hit = match &row_data {
        Row::Section { .. } => col_in < 2,
        Row::Node(_) => (2..4).contains(&col_in),
        _ => false,
    };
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
            let selection = Selection::TargetAction {
                target,
                action_id: action_id.clone(),
            };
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
            .cloned()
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
            .cloned()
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
            .cloned()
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
            .cloned()
        {
            app.cancel_drag();
            app.focus_pane(PaneId::Logs);
            app.activate_log_action_at(hit.index, flags, now_ms);
            return;
        }
    }
    if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left)) {
        if let Some(hit) = app
            .log_link_hits
            .iter()
            .find(|hit| point_in(hit.rect, column, row))
            .cloned()
        {
            app.cancel_drag();
            app.focus_pane(PaneId::Logs);
            app.activate_log_link(&hit.link, flags, now_ms);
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
    app.log_link_hits.clear();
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
            Line::from(format!(
                "{}  {}",
                app.execution_status(),
                app.parallel_compact
            )),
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
                    .find(|button| button.action_id == *action_id)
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
                let lines = event_lines(app, rows, viewport, content_inner);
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

    if let Some(chooser) = app.device_chooser.clone() {
        if let Some(geom) = popup_geometry(area) {
            let rows = app.device_chooser_rows();
            let title = format!(
                "Select device for {}",
                sanitize_terminal_text(&chooser.target_id)
            );
            let mut lines = Vec::new();
            let viewport = (geom.inner.height as usize).saturating_sub(1);
            if rows.is_empty() {
                lines.push(Line::from("no device profiles configured"));
            } else {
                for (index, (id, reason)) in rows.iter().enumerate() {
                    if lines.len() >= viewport {
                        break;
                    }
                    let selected = index == chooser.selected;
                    let marker = if selected { "▸ " } else { "  " };
                    let meta = app.device_meta.get(id);
                    let provider = meta
                        .map(|meta| format!("{}/{}", meta.provider, meta.kind))
                        .unwrap_or_else(|| "-".to_string());
                    let state = app
                        .device_states
                        .get(id)
                        .map(|runtime| runtime.state.clone())
                        .unwrap_or_else(|| "unknown".to_string());
                    let mut text = format!("{marker}{}  {provider}  {state}", sanitize_or_dash(id));
                    if let Some(reason) = reason {
                        text.push_str(&format!("  (disabled: {reason})"));
                    } else if selected {
                        text.push_str("  (selected)");
                    }
                    lines.push(Line::from(text));
                }
            }
            lines.push(Line::from(
                "[Cancel Esc] [Select Enter] [Refresh devices F5]",
            ));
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
            let title = if matches!(
                app.confirm,
                Some(
                    ConfirmKind::Clean { .. }
                        | ConfirmKind::Deploy { .. }
                        | ConfirmKind::InstallOverwrite { .. }
                )
            ) {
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
        InputMode::Filter | InputMode::Help | InputMode::Palette | InputMode::DeviceChooser => true,
    }
}

fn handle_device_chooser_key(
    app: &mut App,
    key: KeyEvent,
    flags: &Flags,
    now_ms: u64,
) -> KeyOutcome {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    if ctrl && !alt && matches!(key.code, KeyCode::Char('r') | KeyCode::Char('R')) {
        app.refresh_device_chooser(flags);
        return KeyOutcome::Continue;
    }
    if ctrl && !alt && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C')) {
        app.cancel_device_chooser();
        return KeyOutcome::Continue;
    }
    if ctrl || alt {
        return KeyOutcome::Continue;
    }
    match key.code {
        KeyCode::Up | KeyCode::Char('k') => app.move_device_chooser(-1),
        KeyCode::Down | KeyCode::Char('j') => app.move_device_chooser(1),
        KeyCode::Enter => return app.accept_device_chooser(flags, now_ms),
        KeyCode::Esc => app.cancel_device_chooser(),
        KeyCode::F(5) => app.refresh_device_chooser(flags),
        _ => {}
    }
    KeyOutcome::Continue
}

fn handle_confirm_key(app: &mut App, key: KeyEvent, flags: &Flags, now_ms: u64) -> KeyOutcome {
    if key.modifiers.contains(KeyModifiers::CONTROL) || key.modifiers.contains(KeyModifiers::ALT) {
        return KeyOutcome::Continue;
    }
    let unsaved = matches!(app.confirm, Some(ConfirmKind::Unsaved { .. }));
    let clean_staging = matches!(app.confirm, Some(ConfirmKind::CleanStaging { .. }));
    match key.code {
        KeyCode::Char('y') | KeyCode::Char('Y') if !unsaved => app.confirm_accept(flags, now_ms),
        KeyCode::Enter if clean_staging => {
            app.confirm_cancel();
            app.set_status_info("staging cleanup cancelled; nothing deleted");
            KeyOutcome::Continue
        }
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

fn handle_prompt_key(app: &mut App, key: KeyEvent, flags: &Flags) {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    if app.parallel_modal {
        if ctrl && !alt && matches!(key.code, KeyCode::Char('r') | KeyCode::Char('R')) {
            app.reset_parallel_override(flags);
            return;
        }
        if ctrl && !alt && matches!(key.code, KeyCode::Char('u') | KeyCode::Char('U')) {
            if app.parallel_field == 0 {
                app.parallel_jobs_input.clear();
            } else {
                app.parallel_workers_input.clear();
            }
            app.modal_error = None;
            return;
        }
        if ctrl || alt {
            return;
        }
        match key.code {
            KeyCode::Tab
            | KeyCode::BackTab
            | KeyCode::Left
            | KeyCode::Right
            | KeyCode::Up
            | KeyCode::Down => {
                app.parallel_field = 1 - app.parallel_field;
                app.modal_error = None;
            }
            KeyCode::Char(ch) if !ch.is_control() => {
                if app.parallel_field == 0 {
                    app.parallel_jobs_input.push(ch);
                } else {
                    app.parallel_workers_input.push(ch);
                }
                app.modal_error = None;
            }
            KeyCode::Backspace => {
                if app.parallel_field == 0 {
                    app.parallel_jobs_input.pop();
                } else {
                    app.parallel_workers_input.pop();
                }
                app.modal_error = None;
            }
            KeyCode::Enter => app.apply_parallel_modal(flags),
            KeyCode::Esc => app.close_parallel_modal(),
            _ => {}
        }
        return;
    }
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
        KeyCode::Char('C') => Some("target.configure"),
        KeyCode::Char('b') => Some("target.build"),
        KeyCode::Char('t') => Some("target.test"),
        KeyCode::Char('p') if app.focus != PaneId::Logs => Some("target.pack"),
        KeyCode::Char('c') => Some("target.clean"),
        KeyCode::Char('i') if selection_parent_target(&app.selection).is_some() => {
            Some("target.install")
        }
        KeyCode::Char('D') if selection_parent_target(&app.selection).is_some() => {
            Some("target.deploy")
        }
        KeyCode::Char('r') => Some(match &app.selection {
            Selection::Node(key) if key.kind == NodeKind::Task => "task.run",
            _ => "target.run",
        }),
        KeyCode::Char('a')
            if app.focus != PaneId::Files
                && matches!(&app.selection, Selection::Node(key) if key.kind == NodeKind::Env) =>
        {
            Some("env.activate")
        }
        KeyCode::Char('d')
            if matches!(&app.selection, Selection::Node(key) if key.kind == NodeKind::Env)
                && app.session_override.is_some() =>
        {
            Some("env.reset")
        }
        KeyCode::Char('i') if matches!(&app.selection, Selection::Node(key) if key.kind == NodeKind::Deps) => {
            Some("deps.install")
        }
        KeyCode::Char('v') if matches!(&app.selection, Selection::Node(key) if key.kind == NodeKind::Deps) => {
            Some("deps.verify")
        }
        KeyCode::Char('S') => Some("staging.clean"),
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
    if mode == InputMode::DeviceChooser {
        return handle_device_chooser_key(app, key, flags, now_ms);
    }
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
                if app.parallel_modal {
                    app.close_parallel_modal();
                } else {
                    app.file_prompt = None;
                    app.prompt_input.clear();
                    app.modal_error = None;
                    app.cancel_drag();
                }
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
            InputMode::DeviceChooser => {
                app.cancel_device_chooser();
                return KeyOutcome::Continue;
            }
        }
    }
    match mode {
        InputMode::Confirm => return handle_confirm_key(app, key, flags, now_ms),
        InputMode::DeviceChooser => {
            return handle_device_chooser_key(app, key, flags, now_ms);
        }
        InputMode::Prompt => {
            handle_prompt_key(app, key, flags);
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
        if app.focus == PaneId::Logs && app.log_link_focus.is_some() {
            app.log_link_focus = None;
            return KeyOutcome::Continue;
        }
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
            KeyCode::Char('n') => app.move_log_link_focus(1),
            KeyCode::Char('p') => app.move_log_link_focus(-1),
            KeyCode::Enter => {
                if app.log_action_focus.is_some() {
                    app.activate_focused_log_action(flags, now_ms);
                } else if app.log_link_focus.is_some() {
                    let _ = app.activate_focused_log_link(flags, now_ms);
                } else {
                    app.activate_focused_log_action(flags, now_ms);
                }
            }
            _ => {}
        },
    }
    KeyOutcome::Continue
}

fn log_stream_ui_line(app: &mut App, line: String) {
    if line.starts_with("- event: ") {
        app.logs.push_preformatted(line);
    } else if line.starts_with("error ") {
        app.logs.push_ui(LogSeverity::Error, LogStream::None, line);
    } else if line.starts_with("warning ") {
        app.logs
            .push_ui(LogSeverity::Warning, LogStream::None, line);
    } else if line.starts_with("stderr: ") {
        app.logs.push_ui(LogSeverity::Info, LogStream::Stderr, line);
    } else if let Some(rest) = line.strip_prefix("- ") {
        app.logs
            .push_ui(LogSeverity::Info, LogStream::None, rest.to_string());
    } else {
        app.logs.push_ui(LogSeverity::Info, LogStream::None, line);
    }
}

fn service_running(app: &mut App, now_ms: u64) -> Option<i32> {
    let mut job = app.running.take()?;
    let mut task_finished_event = job.task_finished_event;
    let done_ref = format!("{}#{}", job.selector, job.verb);
    let mut done: Option<(String, String, i32)> = None;
    for _ in 0..MAX_DRAIN_PER_TICK {
        let Some(rx) = job.rx.as_ref() else {
            app.logs.push_ui(
                LogSeverity::Error,
                LogStream::None,
                format!("error {}: execution channel disconnected", job.verb),
            );
            done = Some((job.verb.clone(), job.selector.clone(), 1));
            break;
        };
        match rx.try_recv() {
            Ok(UiEvent::Line(line)) => {
                log_stream_ui_line(app, line);
            }
            Ok(UiEvent::Event(event)) => {
                let event_type = event.get("type").and_then(Value::as_str).unwrap_or("");
                if event_type == "taskFinished"
                    && event.get("ref").and_then(Value::as_str) == Some(done_ref.as_str())
                {
                    task_finished_event = true;
                }
                for record in project_event(&event) {
                    app.logs.push_record(record);
                }
                app.apply_structured_event(&event);
                if event_type == "taskStarted"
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
                app.logs.push_ui(
                    LogSeverity::Error,
                    LogStream::None,
                    format!("error {}: execution channel disconnected", job.verb),
                );
                done = Some((job.verb.clone(), job.selector.clone(), 1));
                break;
            }
        }
    }
    job.task_finished_event = task_finished_event;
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
            let cancelled_ref = format!("{}#{}", job.selector, job.verb);
            app.mark_action_ref(
                &cancelled_ref,
                Some(&job.verb),
                ActionState::Cancelled,
                None,
            );
            app.set_status_error(format!("force killed {} {}", job.verb, job.selector));
            return None;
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
        if !task_finished_event {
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
            let done_ref = format!("{selector}#{verb}");
            app.mark_action_ref(
                &done_ref,
                Some(&verb),
                if code == 0 {
                    ActionState::Ok
                } else {
                    ActionState::Failed
                },
                None,
            );
        }
        let status = format!("{verb} {selector} exited {code}");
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
                .any(|entry| entry.kind == LogKind::TaskStarted);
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
        let status_is_timer_slot = app.status.is_empty() || app.status.starts_with("running ");
        if let Some(job) = app.running.as_ref() {
            if !job.cancel.pending()
                && now_ms.saturating_sub(last_running_tick) >= 250
                && status_is_timer_slot
            {
                last_running_tick = now_ms;
                let elapsed_s = run_started_ms
                    .map(|started| now_ms.saturating_sub(started) / 1000)
                    .unwrap_or(0);
                let verb = job.verb.clone();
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
    if let Ok((_, _, cfg)) = crate::load_config(flags) {
        if app.startup_env.is_none() {
            app.startup_env = cfg.defaults.env.clone();
        }
        if app.startup_toolchain.is_none() {
            app.startup_toolchain = cfg.defaults.toolchain.clone();
        }
    }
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
mod tests;
