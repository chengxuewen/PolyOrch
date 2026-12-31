use super::*;
use crate::tui_terminal::*;
use polyorch_core::diag::{Diagnostic, PolyError};
use polyorch_core::event_log::LogLinkKind;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;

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
            action_prereqs: HashMap::new(),
            disabled_actions: HashMap::new(),
            install_prefix: None,
            install_mode: None,
            destructive_reset: false,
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
        app.logs.entries[0].text.starts_with("- error describe:"),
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
        crate::tui_action::TargetCapability::known(all_verbs()),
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
        Some(&crate::tui_action::TargetCapability::known(all_verbs()))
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
        device_ids: Vec::new(),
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
        action_prereqs: HashMap::new(),
        disabled_actions: HashMap::new(),
        install_prefix: None,
        install_mode: None,
        destructive_reset: false,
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
            "deps toolchain: -",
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
        action_prereqs: HashMap::new(),
        disabled_actions: HashMap::new(),
        install_prefix: None,
        install_mode: None,
        destructive_reset: false,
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
            "deps toolchain: -",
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
        verb: "build".to_string(),
        selector: "target:beta".into(),
        node_key: Some(beta),
        rx: Some(rx),
        cancel: CancelState::default(),
        retry_signal: None,
        task_finished_event: false,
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
        verb: "build".to_string(),
        selector: "target:beta".into(),
        node_key: Some(beta.clone()),
        rx: Some(rx),
        cancel: CancelState::default(),
        retry_signal: None,
        task_finished_event: false,
        handle: None,
    });
    tx.send(UiEvent::Done {
        verb: "build".to_string(),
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
    assert_eq!(job.verb.as_str(), "run");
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
                layout_areas(Rect::new(0, 0, width, height), focus, PanelState::default()).unwrap();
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
    app.logs
        .push_ui(LogSeverity::Error, LogStream::None, "error e: boom".into());
    app.logs.push_ui(
        LogSeverity::Warning,
        LogStream::Stderr,
        "stderr: warn".into(),
    );
    app.logs.push_ui(
        LogSeverity::Success,
        LogStream::None,
        "run success: yes".into(),
    );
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
    assert_eq!(job.verb.as_str(), "build");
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
        Selection::Node(NodeKey::new(NodeKind::Exec, "host")),
        &Flags::default(),
    );
    let _ = draw_at(&mut config, 100, 30);
    assert!(
        !config.footer_hits.iter().any(|hit| matches!(
            hit.action,
            FooterAction::Action("target.build")
                | FooterAction::Action("target.test")
                | FooterAction::Action("target.run")
                | FooterAction::Action("target.pack")
                | FooterAction::Action("target.clean")
                | FooterAction::Action("target.configure")
                | FooterAction::Action("target.install")
                | FooterAction::Action("target.deploy")
        )),
        "disabled target actions must not appear in footer: {:?}",
        config.footer_hits
    );
    let _ = config.dispatch_action("target.build", &flags, 0);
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
    let test_hit = app
        .detail_action_hits
        .iter()
        .find(|hit| hit.action_id == "target.test")
        .cloned()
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
            action_id: "target.test".to_string(),
        },
        "target.test".to_string(),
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
    assert!(
        !app.footer_hits
            .iter()
            .any(|hit| hit.action == FooterAction::Action("target.build")),
        "disabled target build must not appear in footer"
    );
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
    assert_eq!(
        (job.verb.as_str(), job.selector.as_str()),
        ("clean", "target:alpha")
    );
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
    let clean_hit = app
        .detail_action_hits
        .iter()
        .find(|hit| hit.action_id == "target.clean")
        .cloned()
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
    for _ in 0..6 {
        let _ = handle_key(&mut app, key(KeyCode::Right), &flags, 0);
    }
    assert_eq!(app.details_action_focus, Some(5));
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
            action_id: "target.clean".to_string(),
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
            action_id: "target.build".to_string(),
        }
    );
    assert_eq!(app.focus, PaneId::Workspace);
    let job = app.running.as_ref().expect("beta build started");
    assert_eq!(job.verb.as_str(), "build");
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
    assert_eq!(
        palette_prompt(&app),
        "Clean target:alpha? Y/Enter confirm, N/Esc cancel"
    );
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
    assert_eq!(
        (job.verb.as_str(), job.selector.as_str()),
        ("run", "task:build")
    );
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
    assert_eq!(
        (job.verb.as_str(), job.selector.as_str()),
        ("clean", "target:alpha")
    );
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
            crate::tui_action::TargetCapability::known(all_verbs()),
        );
    }
    app.apply_capability_result(Err("config failed \x1b[31m".to_string()));
    for key in [&alpha, &beta] {
        assert_eq!(
            app.capabilities.get(key),
            Some(&crate::tui_action::TargetCapability::Unknown)
        );
    }
    assert!(!app.logs.is_empty());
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
    assert!(text.contains("Build b (disabled"), "{text}");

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
    let build_hit = app
        .detail_action_hits
        .iter()
        .find(|hit| hit.action_id == "target.build")
        .cloned()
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
    assert!(
        !app.footer_hits
            .iter()
            .any(|hit| hit.action == FooterAction::Action("target.build")),
        "unknown capability target action must not appear in footer"
    );
    let _ = app.dispatch_action("target.build", &flags, 0);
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
            action_id: "target.build".to_string(),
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
        Some(&crate::tui_action::TargetCapability::known(all_verbs()))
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
        Some(&crate::tui_action::TargetCapability::known(all_verbs()))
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
    app.capabilities.insert(
        alpha.clone(),
        crate::tui_action::TargetCapability::known(all_verbs()),
    );
    app.capabilities
        .insert(beta.clone(), crate::tui_action::TargetCapability::Unknown);
    for key in [&alpha, &beta] {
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
        Some(&crate::tui_action::TargetCapability::known(vec![
            "build".to_string()
        ]))
    );
    assert_eq!(
        app.capabilities.get(&beta),
        Some(&crate::tui_action::TargetCapability::known(all_verbs()))
    );
    assert_eq!(
        app.palette_action_enabled("target.test"),
        Err("adapter does not support verb `test`".to_string())
    );
    assert_eq!(app.target_verb_enabled(&beta, "test"), Ok(()));
    assert!(app.expanded.get(&alpha).copied().unwrap_or(false));
    assert!(app.actions_group_expanded(&alpha));
    let text = buffer_text(&draw_at(&mut app, 100, 30));
    assert!(text.contains("Test t (disabled"), "{text}");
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
        Some(&crate::tui_action::TargetCapability::known(vec![
            "build".to_string()
        ]))
    );
    assert_eq!(
        app.capabilities.get(&beta),
        Some(&crate::tui_action::TargetCapability::known(all_verbs()))
    );
    assert!(
        app.details.is_empty(),
        "expand_all must not describe per target"
    );
    app.actions_expanded.insert(alpha.clone(), true);
    app.actions_expanded.insert(beta.clone(), true);
    let text = buffer_text(&draw_at(&mut app, 100, 30));
    assert!(text.contains("Test t (disabled"), "{text}");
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
            let expected1 = truncate_display_width(&sanitize_terminal_text(&rows[1]), w as usize);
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
        text.contains("Build"),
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
        verb: "build".to_string(),
        selector: "target:alpha".into(),
        node_key: Some(NodeKey::new(NodeKind::Target, "alpha")),
        rx: Some(rx),
        cancel: CancelState::default(),
        retry_signal: None,
        task_finished_event: false,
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
    app.set_selection(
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
    let _serial = crate::tui_exec::test_serial_lock();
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
        verb: "build".to_string(),
        selector: "target:alpha".into(),
        node_key: Some(NodeKey::new(NodeKind::Target, "alpha")),
        rx: Some(rx),
        cancel,
        retry_signal: None,
        task_finished_event: false,
        handle: Some(handle),
    });
    let started = Instant::now();
    let code = service_running(&mut app, 6000);
    assert_eq!(code, None, "force cancel must stay in TUI");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "force cancel hung: {:?}",
        started.elapsed()
    );
    assert!(receiver_dropped.load(Ordering::SeqCst));
    assert!(app.status.contains("force killed"), "{}", app.status);
    assert!(app.running.is_none());
    assert_eq!(
        app.action_states.get("target:alpha#build"),
        Some(&ActionState::Cancelled)
    );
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
    let _ = app.execute_pending(
        PendingAction::ExecutionStart("build".to_string()),
        &flags,
        0,
    );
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
        verb: "build".to_string(),
        selector: "target:alpha".into(),
        node_key: Some(alpha),
        rx: Some(rx),
        cancel: CancelState::default(),
        retry_signal: None,
        task_finished_event: false,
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
    let row_y =
        |app: &App, row_index: usize| -> u16 { inner.y + (row_index - app.outline_scroll) as u16 };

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
    assert_eq!(ids.first(), Some(&"env.activate"));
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
        verb: "build".to_string(),
        selector: "target:beta".into(),
        node_key: Some(beta),
        rx: Some(rx),
        cancel: CancelState::default(),
        retry_signal: None,
        task_finished_event: false,
        handle: None,
    });
    app.request_cancel(0, false);
    assert_eq!(service_running(&mut app, 6000), None);
    assert!(app.status.starts_with("force killed build target:beta"));
    assert_eq!(
        app.action_states.get("target:beta#build"),
        Some(&ActionState::Cancelled)
    );
    let terminal = draw_at(&mut app, 100, 30);
    assert!(buffer_text(&terminal).contains("force killed build target:beta"));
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
fn outline_indents_hierarchy_levels() {
    let mut app = app_for(
        list_json(&["alpha", "beta"], &[]),
        graph_json(
            &[
                ("target", "alpha", &["target:beta"]),
                ("target", "beta", &[]),
            ],
            &[],
        ),
    );
    let alpha = NodeKey::new(NodeKind::Target, "alpha");
    app.expanded.insert(alpha.clone(), true);
    app.actions_expanded.insert(alpha, true);
    let rendered: Vec<String> = outline_lines(&app)
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        })
        .collect();
    assert!(
        rendered.iter().any(|line| line == "▾ Targets (2)"),
        "{rendered:?}"
    );
    assert!(
        rendered.iter().any(|line| line == "  ▾ alpha"),
        "{rendered:?}"
    );
    assert!(
        rendered
            .iter()
            .any(|line| line.starts_with("    ▾ Actions")),
        "{rendered:?}"
    );
    assert!(
        rendered
            .iter()
            .any(|line| line.starts_with("      Build b")),
        "{rendered:?}"
    );
    assert!(
        rendered.iter().any(|line| line == "    Needs"),
        "{rendered:?}"
    );
    assert!(
        rendered.iter().any(|line| line == "      target:beta"),
        "{rendered:?}"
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
        mouse_event(
            MouseEventKind::Down(MouseButton::Left),
            inner.x + 2,
            inner.y,
        ),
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
        .find(|(index, row)| *index >= app.outline_scroll && matches!(row, Row::Reference { .. }))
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
    let current = scrollbar_geom(inner, total, inner.height as usize, app.outline_scroll).unwrap();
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
            InputMode::Confirm | InputMode::Prompt | InputMode::Edit | InputMode::DeviceChooser => {
            }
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
            verb: "build".to_string(),
            selector: "target:alpha".into(),
            node_key: Some(NodeKey::new(NodeKind::Target, "alpha")),
            rx: Some(rx),
            cancel: CancelState::default(),
            retry_signal: None,
            task_finished_event: false,
            handle: None,
        });
        match mode {
            InputMode::Normal => {}
            InputMode::Filter => app.open_filter(),
            InputMode::Help => app.open_help(),
            InputMode::Palette => app.open_palette(),
            InputMode::Confirm | InputMode::Prompt | InputMode::Edit | InputMode::DeviceChooser => {
            }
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
fn action_registry_covers_40_actions_and_derives_target_verbs() {
    let actions = crate::tui_action::all_actions();
    let target_ids = crate::tui_action::target_action_ids();
    assert_eq!(
        target_ids,
        &[
            "target.configure",
            "target.build",
            "target.test",
            "target.pack",
            "target.run",
            "target.clean",
            "target.install",
            "target.deploy",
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
    assert_eq!(actions.len(), 56);
    let expected_ids = [
        "target.configure",
        "target.build",
        "target.test",
        "target.pack",
        "target.run",
        "target.clean",
        "target.install",
        "target.deploy",
        "task.run",
        "deps.install",
        "deps.verify",
        "staging.clean",
        "env.activate",
        "env.reset",
        "parallel.settings",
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
        "device.run",
        "device.install",
        "device.stop_app",
        "device.change",
        "device.refresh",
        "device.pair",
        "device.start",
        "device.stop",
        "device.uninstall",
        "device.erase",
        "device.delete",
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
        app.palette_action_enabled("device.run"),
        Err("no device binding".to_string())
    );
    assert_eq!(
        app.palette_action_enabled("device.install"),
        Err("no device binding".to_string())
    );
    assert_eq!(
        app.palette_action_enabled("device.stop_app"),
        Err("no device binding".to_string())
    );
    assert_eq!(
        app.palette_action_enabled("device.change"),
        Err("no device binding".to_string())
    );
    assert_eq!(app.palette_action_enabled("device.refresh"), Ok(()));
    assert_eq!(
        app.palette_action_enabled("device.start"),
        Err("select a device".to_string())
    );
    assert_eq!(
        app.palette_action_enabled("device.stop"),
        Err("select a device".to_string())
    );
    assert_eq!(
        app.palette_action_enabled("device.pair"),
        Err("requires interactive terminal; use CLI".to_string())
    );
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
        verb: "build".to_string(),
        selector: "target:alpha".into(),
        node_key: Some(NodeKey::new(NodeKind::Target, "alpha")),
        rx: Some(rx),
        cancel: CancelState::default(),
        retry_signal: None,
        task_finished_event: false,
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
    assert_eq!(
        app.palette_action_enabled("device.run"),
        Err("execution already running".to_string())
    );
    assert_eq!(
        app.palette_action_enabled("device.refresh"),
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
    assert!(text.contains("Actions (56/56)"), "{text}");
    assert!(text.contains("Build target"), "{text}");
    assert!(text.contains("[b]"), "{text}");
    assert!(!text.contains("No matching actions"));
    type_text(&mut app, &flags, "refresh");
    let terminal = draw_at(&mut app, 100, 30);
    let text = buffer_text(&terminal);
    assert!(text.contains("Actions (2/56)"), "{text}");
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
    assert!(text.contains("Actions (1/56)"), "{text}");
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
    assert!(text.contains("Actions (0/56)"), "{text}");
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
    assert!(text.contains("Actions (1/56)"), "{text}");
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
    assert_eq!(job.verb.as_str(), "clean");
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
    assert!(matches!(app.confirm, Some(ConfirmKind::Clean { .. })));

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
    assert_eq!(job.verb.as_str(), "build");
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
    assert!(palette_row_index(&geom, 2, geom.inner.x, geom.inner.y + geom.inner.height).is_none());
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
    assert_eq!(job.verb.as_str(), "test");
    assert_eq!(job.selector, "target:alpha");
    drain_running(&mut app);

    // Scrolled row: click view.filter while the list is scrolled in a small terminal.
    let flags = workspace_flags("palette-click-scroll", "");
    let mut app = sample_app();
    app.open_palette();
    let _ = draw_at(&mut app, 100, 12);
    let filtered = palette_visible_indices(&app, &app.palette_query);
    let filter_index = filtered
        .iter()
        .position(|index| all_actions()[*index].id == "view.filter")
        .unwrap();
    app.palette_selected = filter_index;
    app.ensure_palette_selected_visible();
    let scroll = app.palette_scroll;
    assert!(scroll > 0);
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
    assert_eq!(job.verb.as_str(), "clean");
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
    assert!(text.contains("x1b[31m"), "{text}");
    assert!(text.contains("\\u{202E}"), "{text}");

    app.open_palette();
    app.palette_query = "bad\x1b[31m\u{202e}".into();
    let terminal = draw_at(&mut app, 100, 30);
    let text = buffer_text(&terminal);
    assert!(!text.contains('\x1b'), "raw ESC in palette:\n{text}");
    assert!(!text.contains('\u{202e}'), "raw bidi in palette");
    assert!(text.contains("x1b[31m"), "{text}");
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
            UiEvent::Event(_) => panic!("unexpected event"),
            UiEvent::Done { .. } => panic!("unexpected done"),
        }
        match rx.try_recv().unwrap() {
            UiEvent::Line(line) => assert_eq!(line, "two"),
            UiEvent::Event(_) => panic!("unexpected event"),
            UiEvent::Done { .. } => panic!("unexpected done"),
        }
        assert!(rx.try_recv().is_err(), "partial line sent before drop");
    }
    match rx.try_recv().unwrap() {
        UiEvent::Line(line) => assert_eq!(line, "part"),
        UiEvent::Event(_) => panic!("unexpected event"),
        UiEvent::Done { .. } => panic!("unexpected done"),
    }
    tx.send(UiEvent::Done {
        verb: "build".to_string(),
        selector: "target:alpha".into(),
        code: 0,
    })
    .unwrap();
    match rx.try_recv().unwrap() {
        UiEvent::Done { verb, code, .. } => {
            assert_eq!(verb, "build");
            assert_eq!(code, 0);
        }
        UiEvent::Line(_) | UiEvent::Event(_) => panic!("expected done"),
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
        UiEvent::Event(_) => panic!("unexpected event"),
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
            UiEvent::Event(_) => panic!("unexpected event"),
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
        verb: "build".to_string(),
        selector: "target:alpha".into(),
        code: 0,
    })
    .unwrap();
    let mut app = sample_app();
    let alpha = NodeKey::new(NodeKind::Target, "alpha");
    app.states.insert(alpha.clone(), NodeState::Running);
    app.running = Some(RunningJob {
        verb: "build".to_string(),
        selector: "target:alpha".into(),
        node_key: Some(alpha.clone()),
        rx: Some(rx),
        cancel: CancelState::default(),
        retry_signal: None,
        task_finished_event: false,
        handle: None,
    });
    assert_eq!(service_running(&mut app, 0), None);
    assert_eq!(app.logs.len(), MAX_DRAIN_PER_TICK);
    assert!(app.running.is_some());
    assert_eq!(app.states.get(&alpha), Some(&NodeState::Running));
    assert_eq!(service_running(&mut app, 0), None);
    assert!(app.running.is_none());
    assert_eq!(app.logs.len(), 300);
    assert_eq!(app.states.get(&alpha), Some(&NodeState::Ok));
    assert_eq!(app.status, "build target:alpha exited 0");
    assert_eq!(&app.logs.entries.back().unwrap().text, "- line-299");
    assert!(
        !app.logs
            .entries
            .iter()
            .any(|entry| entry.text == format!("- {}", app.status)),
        "UI final status must not duplicate into logs"
    );
}

#[test]
fn service_running_exits_on_pending_quit_after_done() {
    let _serial = crate::tui_exec::test_serial_lock();
    let (tx, rx) = mpsc::sync_channel::<UiEvent>(8);
    let mut app = sample_app();
    let alpha = NodeKey::new(NodeKind::Target, "alpha");
    app.running = Some(RunningJob {
        verb: "build".to_string(),
        selector: "target:alpha".into(),
        node_key: Some(alpha.clone()),
        rx: Some(rx),
        cancel: CancelState::default(),
        retry_signal: None,
        task_finished_event: false,
        handle: None,
    });
    app.request_cancel(0, true);
    tx.send(UiEvent::Done {
        verb: "build".to_string(),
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
    let mut app = App::from_queries_with_doctor(&Flags::default(), &list, Ok(graph), Ok(doctor));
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
    let list = serde_json::json!({"targets": [], "tasks": [], "envs": [], "deps": [], "exec": []});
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
            action_prereqs: HashMap::new(),
            disabled_actions: HashMap::new(),
            install_prefix: None,
            install_mode: None,
            destructive_reset: false,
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
            action_prereqs: HashMap::new(),
            disabled_actions: HashMap::new(),
            install_prefix: None,
            install_mode: None,
            destructive_reset: false,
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
            pending: PendingAction::ExecutionStart(ref verb)
        }) if verb == "build"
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
    let (flags, mut app) = ide_flags_app("ide-cache", &[("a.txt", "first"), ("b.txt", "second")]);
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
    assert_eq!(job.verb.as_str(), "build");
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
    assert!(!app.help_open && !app.palette_open && !app.filter_active && !app.files_filter_active);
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
    for token in ["[C]", "[b]", "[t]", "[p]", "[r]", "[c]", "[i]", "[D]"] {
        assert!(text.contains(token), "missing {token:?} in:\n{text}");
    }
    assert_eq!(
        app.detail_action_hits
            .iter()
            .map(|hit| hit.action_id.clone())
            .collect::<Vec<_>>(),
        vec![
            "target.configure",
            "target.build",
            "target.test",
            "target.pack",
            "target.run",
            "target.clean",
            "target.install",
            "target.deploy",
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
    for _ in 0..6 {
        let _ = handle_key(&mut app, key(KeyCode::Right), &flags, 0);
    }
    assert_eq!(app.details_action_focus, Some(5));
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
    let build = app
        .detail_action_hits
        .iter()
        .find(|hit| hit.action_id == "target.build")
        .cloned()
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
    assert_eq!(app.details_action_focus, Some(1));
    let job = app
        .running
        .as_ref()
        .expect("build started from mouse button");
    assert_eq!(job.verb.as_str(), "build");
    assert_eq!(job.selector, "target:alpha");
    drain_running(&mut app);

    // Narrow layouts fall back to compact shortcut buttons and keep hit rects.
    let (_flags, mut compact) = ide_flags_app("ide-details-actions-compact", &[("a.txt", "x")]);
    compact.focus_pane(PaneId::Main);
    let text = buffer_text(&draw_at(&mut compact, 70, 20));
    for token in ["[C]", "[b]", "[t]", "[p]", "[r]", "[c]", "[i]", "[D]"] {
        assert!(
            text.contains(token),
            "missing compact {token:?} in:\n{text}"
        );
    }
    assert!(!text.contains("[Build b]"), "{text}");
    assert_eq!(compact.detail_action_hits.len(), 8);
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
    assert!(!text.contains("[b]"), "{text}");
    assert_eq!(app.detail_action_hits.len(), 1);
    assert_eq!(app.detail_action_hits[0].action_id, "task.run");

    app.set_selection(Selection::Section(NodeKind::Target), &flags);
    let text = buffer_text(&draw_at(&mut app, 100, 30));
    assert!(!text.contains("[b]"), "{text}");
    assert!(app.detail_action_hits.is_empty());

    app.set_selection(Selection::Node(NodeKey::new(NodeKind::Env, "dev")), &flags);
    let text = buffer_text(&draw_at(&mut app, 100, 30));
    assert!(text.contains("selector: env:dev"), "{text}");
    assert!(!text.contains("[b]"), "{text}");
    assert_eq!(app.detail_action_hits.len(), 1);
    assert_eq!(app.detail_action_hits[0].action_id, "env.activate");

    let (_flags2, mut running) = ide_flags_app("ide-details-actions-running", &[("a.txt", "x")]);
    running.set_selection(
        Selection::Node(NodeKey::new(NodeKind::Target, "alpha")),
        &flags,
    );
    running.focus_pane(PaneId::Main);
    let (tx, rx) = mpsc::sync_channel::<UiEvent>(4);
    let _ = tx;
    running.running = Some(RunningJob {
        verb: "build".to_string(),
        selector: "target:alpha".into(),
        node_key: Some(NodeKey::new(NodeKind::Target, "alpha")),
        rx: Some(rx),
        cancel: CancelState::default(),
        retry_signal: None,
        task_finished_event: false,
        handle: None,
    });
    let text = buffer_text(&draw_at(&mut running, 100, 30));
    assert!(text.contains("[x]"), "{text}");
    for token in ["[C]", "[b]", "[t]", "[p]", "[r]", "[c]", "[i]", "[D]"] {
        assert!(text.contains(token), "missing {token:?} in:\n{text}");
    }
    assert_eq!(running.detail_action_hits.len(), 9);
    let _ = handle_key(&mut running, key(KeyCode::Right), &flags, 0);
    assert_eq!(running.details_action_focus, Some(0));
    assert_eq!(running.status, "action disabled: execution already running");
    let _ = handle_key(&mut running, key(KeyCode::Enter), &flags, 0);
    assert!(running.running.is_some());
    for _ in 0..8 {
        let _ = handle_key(&mut running, key(KeyCode::Right), &flags, 0);
    }
    assert_eq!(running.details_action_focus, Some(8));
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
            Row::Action { target, action_id } if target == &alpha => Some(action_id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        action_ids,
        vec![
            "target.configure",
            "target.build",
            "target.test",
            "target.pack",
            "target.run",
            "target.clean",
            "target.install",
            "target.deploy",
        ]
    );
    let text = buffer_text(&draw_at(&mut app, 100, 30));
    for token in [
        "Configure C",
        "Build b",
        "Test t (disabled",
        "Pack p (disabled",
        "Run r (disabled",
        "Clean c (disabled",
        "Install i (disabled",
        "Deploy D (disabled",
    ] {
        assert!(text.contains(token), "missing {token:?}:\n{text}");
    }

    // Selecting disabled Test keeps parent target Details and highlights
    // the matching action-bar button; Enter/direct key report the reason.
    for _ in 0..3 {
        let _ = handle_key(&mut app, key(KeyCode::Char('j')), &flags, 0);
    }
    assert_eq!(
        app.selection,
        Selection::TargetAction {
            target: alpha.clone(),
            action_id: "target.test".to_string(),
        }
    );
    assert_eq!(app.status, "");
    let terminal = draw_at(&mut app, 100, 30);
    let text = buffer_text(&terminal);
    assert!(text.contains("selector: target:alpha"), "{text}");
    let test_hit = app
        .detail_action_hits
        .iter()
        .find(|hit| hit.action_id == "target.test")
        .cloned()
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
            action_id: "target.build".to_string(),
        }
    );
    let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
    let job = app.running.as_ref().expect("build started from action row");
    assert_eq!(job.verb.as_str(), "build");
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
            action_id: "target.clean".to_string(),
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
            action_id: "target.test".to_string(),
        }
    );
    let job = app
        .running
        .as_ref()
        .expect("test started from action click");
    assert_eq!(job.verb.as_str(), "test");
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
            .map(|hit| hit.action_id.clone())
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
    let clear = app
        .log_action_hits
        .iter()
        .find(|hit| hit.action_id == "logs.clear")
        .cloned()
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
    let clear = app
        .log_action_hits
        .iter()
        .find(|hit| hit.action_id == "logs.clear")
        .cloned()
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
    for marker in markers {
        assert!(
            orca_file_link_guard_from_env_lookup(|key| {
                (key == marker).then(std::ffi::OsString::new)
            }),
            "empty-value presence for {marker}"
        );
    }
    assert!(!orca_file_link_guard_from_env_lookup(|_| None));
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
        &ids[..8],
        &[
            "target.configure",
            "target.build",
            "target.test",
            "target.pack",
            "target.run",
            "target.clean",
            "target.install",
            "target.deploy"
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

#[test]
fn ide_deps_details_show_toolchain_source_tool_and_hint() {
    let list = serde_json::json!({
        "targets": ["alpha"],
        "tasks": ["build"],
        "envs": ["dev"],
        "deps": ["dv", "cn"],
        "exec": ["host"]
    });
    let graph = graph_json(&[("target", "alpha", &[]), ("task", "build", &[])], &[]);
    let doctor = serde_json::json!({"checks": [
        {
            "name": "env:dev", "status": "ok", "provider": "pixi",
            "manifest": "pixi.toml", "lockfile": "pixi.lock",
            "environment": "default", "prefix": ".pixi/envs/default",
            "active": true, "usedByDeps": ["dv"]
        },
        {
            "name": "deps:dv", "status": "warn", "provider": "vcpkg",
            "manifest": "vcpkg.json", "lockfile": "-", "profile": "-",
            "triplet": "x64-linux", "active": true,
            "toolchain": "pixi", "toolchainProvider": "pixi",
            "toolchainOverride": true, "toolSource": "toolchain",
            "tool": "vcpkg 2026-11-30", "toolVersion": "2026-11-30",
            "toolPath": "/tmp/vcpkg", "vcpkgRoot": "/tmp/vcpkg-root",
            "hint": "set VCPKG_ROOT"
        },
        {
            "name": "deps:cn", "status": "ok", "provider": "conan",
            "manifest": "conanfile.py", "lockfile": "conan.lock",
            "profile": "-", "triplet": "-", "active": false,
            "toolchain": "-", "toolchainProvider": "host",
            "toolSource": "system", "tool": "conan 2.0",
            "toolVersion": "2.0", "conanHome": "/tmp/conan-home",
            "hint": "-"
        },
        {"name": "exec:host", "status": "ok", "provider": "host", "active": true},
        {"name": "target:alpha", "status": "ok", "tool": "cmake", "detail": "cmake version 9"}
    ]});
    let mut app = App::from_queries_with_doctor(&Flags::default(), &list, Ok(graph), Ok(doctor));
    app.disabled = None;
    let deps = detail_lines_for_node(&NodeKey::new(NodeKind::Deps, "dv"), None, &app.model);
    for expected in [
        "toolchain: pixi (pixi) (override)",
        "tool source: toolchain",
        "tool: vcpkg 2026-11-30",
        "tool version: 2026-11-30",
        "vcpkg root: /tmp/vcpkg-root",
        "hint: set VCPKG_ROOT",
    ] {
        assert!(
            deps.contains(&expected.to_string()),
            "{expected} missing: {deps:?}"
        );
    }
    let conan = detail_lines_for_node(&NodeKey::new(NodeKind::Deps, "cn"), None, &app.model);
    assert!(
        conan.contains(&"conan home: /tmp/conan-home".to_string()),
        "{conan:?}"
    );
    let env = detail_lines_for_node(&NodeKey::new(NodeKind::Env, "dev"), None, &app.model);
    assert!(env.contains(&"used by deps: dv".to_string()), "{env:?}");
    let alpha = NodeKey::new(NodeKind::Target, "alpha");
    app.details.insert(
        alpha.clone(),
        Ok(DescribeInfo {
            selector: "target:alpha".into(),
            kind: "target".into(),
            id: "alpha".into(),
            adapter: Some("process".into()),
            verbs: None,
            needs: Some(Vec::new()),
            platforms: Vec::new(),
            platform_set: None,
            defaulted: HashSet::new(),
            env: Some("dev".into()),
            exec: Some("host".into()),
            deps: Some("dv".into()),
            action_prereqs: HashMap::new(),
            disabled_actions: HashMap::new(),
            install_prefix: None,
            install_mode: None,
            destructive_reset: false,
        }),
    );
    let target_lines = detail_lines_for_node(&alpha, app.details.get(&alpha), &app.model);
    assert!(
        target_lines.contains(&"deps toolchain: pixi (pixi) (override)".to_string()),
        "{target_lines:?}"
    );
}

#[test]
fn ide_deps_install_verify_actions_dispatch_and_gate() {
    let mut app = config_app();
    let flags = Flags::default();
    let deps = NodeKey::new(NodeKind::Deps, "dv");
    app.set_selection(Selection::Node(deps.clone()), &flags);
    assert_eq!(
        details_action_ids(&app),
        vec!["deps.install", "deps.verify"]
    );
    assert_eq!(app.palette_action_enabled("deps.install"), Ok(()));
    assert_eq!(app.palette_action_enabled("deps.verify"), Ok(()));
    assert_eq!(
        direct_action_id(&app, key(KeyCode::Char('i'))),
        Some("deps.install")
    );
    assert_eq!(
        direct_action_id(&app, key(KeyCode::Char('v'))),
        Some("deps.verify")
    );
    let text = buffer_text(&draw_at(&mut app, 120, 30));
    assert!(text.contains("[Install i]"), "{text}");
    assert!(text.contains("[Verify v]"), "{text}");

    app.disabled = Some("dry-run");
    assert_eq!(
        app.palette_action_enabled("deps.install"),
        Err("dry-run".to_string())
    );
    let _ = app.dispatch_action("deps.install", &flags, 0);
    assert_eq!(app.status, "action disabled: dry-run");
    app.disabled = None;

    let (tx, rx) = mpsc::sync_channel::<UiEvent>(1);
    app.running = Some(RunningJob {
        verb: "deps-install".to_string(),
        selector: "dv".into(),
        node_key: Some(deps.clone()),
        rx: Some(rx),
        cancel: CancelState::default(),
        retry_signal: None,
        task_finished_event: false,
        handle: None,
    });
    assert_eq!(
        app.palette_action_enabled("deps.install"),
        Err("execution already running".to_string())
    );
    let _ = app.dispatch_action("deps.verify", &flags, 0);
    assert_eq!(app.status, "action disabled: execution already running");
    app.running = None;
    drop(tx);

    app.set_selection(
        Selection::Node(NodeKey::new(NodeKind::Target, "alpha")),
        &flags,
    );
    assert_eq!(
        app.palette_action_enabled("deps.install"),
        Err("select a dependency binding".to_string())
    );
    let _ = app.dispatch_action("deps.install", &flags, 0);
    assert_eq!(app.status, "action disabled: select a dependency binding");
}

#[test]
fn ide_env_actions_link_session_override_and_reset() {
    let mut app = config_app();
    let flags = Flags::default();
    app.startup_env = Some("dev".into());
    app.startup_toolchain = Some("dev".into());
    let env = NodeKey::new(NodeKind::Env, "alt");
    app.set_selection(Selection::Node(env), &flags);
    assert_eq!(details_action_ids(&app), vec!["env.activate"]);
    assert_eq!(app.palette_action_enabled("env.activate"), Ok(()));
    assert_eq!(
        app.palette_action_enabled("env.reset"),
        Err("no session override".to_string())
    );
    assert_eq!(
        direct_action_id(&app, key(KeyCode::Char('a'))),
        Some("env.activate")
    );
    app.activate_env_id("alt");
    let effective = app.effective_flags(&flags);
    assert_eq!(effective.env.as_deref(), Some("alt"));
    assert_eq!(effective.toolchain.as_deref(), Some("alt"));
    let args = crate::tui_exec::child_args(
        &crate::tui_exec::TuiExecRequest {
            verb: "build".to_string(),
            selector: "target:alpha".into(),
            device: None,
            confirm: false,
        },
        &effective,
    )
    .unwrap();
    assert!(
        args.windows(2).any(|pair| pair == ["--env", "alt"]),
        "{args:?}"
    );
    assert!(
        args.windows(2).any(|pair| pair == ["--toolchain", "alt"]),
        "{args:?}"
    );
    assert_eq!(app.palette_action_enabled("env.reset"), Ok(()));
    assert_eq!(
        direct_action_id(&app, key(KeyCode::Char('d'))),
        Some("env.reset")
    );
    assert_eq!(details_action_ids(&app), vec!["env.activate", "env.reset"]);
    assert!(app
        .detail_lines()
        .iter()
        .any(|line| line == "session override: alt"));
    let (tx, rx) = mpsc::sync_channel::<UiEvent>(1);
    app.running = Some(RunningJob {
        verb: "build".to_string(),
        selector: "target:alpha".into(),
        node_key: None,
        rx: Some(rx),
        cancel: CancelState::default(),
        retry_signal: None,
        task_finished_event: false,
        handle: None,
    });
    assert_eq!(
        app.palette_action_enabled("env.activate"),
        Err("execution already running".to_string())
    );
    assert_eq!(
        app.palette_action_enabled("env.reset"),
        Err("execution already running".to_string())
    );
    app.running = None;
    drop(tx);
    app.activate_env_id("dev");
    assert!(app.session_override.is_none());
    app.activate_env_id("alt");
    let _ = app.reset_env_id(&flags);
    assert!(app.session_override.is_none());
    let effective = app.effective_flags(&flags);
    assert!(effective.env.is_none());
    assert!(effective.toolchain.is_none());
}

#[test]
fn target_new_verbs_custom_actions_and_shortcut_context_matrix() {
    let flags = Flags::default();
    let mut app = sample_app();
    let alpha = NodeKey::new(NodeKind::Target, "alpha");
    app.capabilities.insert(
        alpha.clone(),
        TargetCapability::known(
            [
                "configure",
                "build",
                "test",
                "pack",
                "run",
                "clean",
                "install",
                "deploy",
                "custom",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
        ),
    );
    app.disabled = None;
    app.selection = Selection::Node(alpha.clone());

    for verb in ["configure", "install", "deploy"] {
        let plan = app
            .exec_plan_for_selection(verb)
            .unwrap_or_else(|reason| panic!("{verb}: {reason}"));
        assert_eq!(plan.verb, verb);
        assert_eq!(plan.selector, "target:alpha");
    }
    let custom_plan = app.exec_plan_for_selection("custom").expect("custom plan");
    assert_eq!(custom_plan.verb, "custom");

    // Direct keys work for Configure/Install/Deploy including ActionGroup/TargetAction rows.
    assert_eq!(
        direct_action_id(&app, key(KeyCode::Char('C'))),
        Some("target.configure")
    );
    assert_eq!(
        direct_action_id(&app, key(KeyCode::Char('i'))),
        Some("target.install")
    );
    assert_eq!(
        direct_action_id(&app, key(KeyCode::Char('D'))),
        Some("target.deploy")
    );
    app.selection = Selection::TargetAction {
        target: alpha.clone(),
        action_id: "target.build".to_string(),
    };
    assert_eq!(
        direct_action_id(&app, key(KeyCode::Char('i'))),
        Some("target.install")
    );
    assert_eq!(
        direct_action_id(&app, key(KeyCode::Char('D'))),
        Some("target.deploy")
    );
    app.selection = Selection::ActionGroup {
        target: alpha.clone(),
    };
    assert_eq!(
        direct_action_id(&app, key(KeyCode::Char('D'))),
        Some("target.deploy")
    );

    // `a` is context-aware: Files focus owns Show all even when Env is selected.
    app.selection = Selection::Node(alpha.clone());
    app.focus = PaneId::Files;
    assert_eq!(
        direct_action_id(&app, key(KeyCode::Char('a'))),
        Some("files.toggle_show_all")
    );
    app.selection = Selection::Node(NodeKey::new(NodeKind::Env, "dev"));
    app.focus = PaneId::Files;
    assert_eq!(
        direct_action_id(&app, key(KeyCode::Char('a'))),
        Some("files.toggle_show_all")
    );
    app.focus = PaneId::Workspace;
    assert_eq!(
        direct_action_id(&app, key(KeyCode::Char('a'))),
        Some("env.activate")
    );

    // Bound custom action appears in Actions rows and the Details action bar.
    app.selection = Selection::Node(alpha.clone());
    app.expanded.insert(alpha.clone(), true);
    app.actions_expanded.insert(alpha.clone(), true);
    let rows = app.flatten_rows();
    assert!(rows.iter().any(|row| matches!(
        row,
        Row::Action { target, action_id } if target == &alpha && action_id == "target.custom"
    )));
    let details = details_action_ids(&app);
    assert!(
        details.iter().any(|id| id == "target.custom"),
        "{details:?}"
    );
    assert_eq!(
        app.palette_action_enabled("target.custom"),
        Ok(()),
        "custom action should be enabled when capability reports it"
    );

    // Deploy confirmation is created by dispatch and survives resize.
    app.selection = Selection::Node(alpha.clone());
    let _ = app.dispatch_action("target.deploy", &flags, 0);
    assert!(matches!(app.confirm, Some(ConfirmKind::Deploy { .. })));
    app.on_resize();
    assert!(matches!(app.confirm, Some(ConfirmKind::Deploy { .. })));
    app.confirm_cancel();

    // Disabled action rows reflect dry-run/running state.
    app.disabled = Some("dry-run");
    app.selection = Selection::Node(alpha.clone());
    app.expanded.insert(alpha.clone(), true);
    app.actions_expanded.insert(alpha.clone(), true);
    let text = buffer_text(&draw_at(&mut app, 120, 40));
    assert!(text.contains("(disabled: dry-run)"), "{text}");

    // Help text lists all eight verbs and both confirm-gated actions.
    let help = help_content().join("\n");
    assert!(help.contains("Configure/Build/Test/Pack/Run/Clean/Install/Deploy"));
    assert!(help.contains("clean and deploy require confirmation"));
}

#[test]
fn custom_action_selection_and_row_do_not_mutate_status() {
    let mut app = sample_app();
    let alpha = NodeKey::new(NodeKind::Target, "alpha");
    app.capabilities.insert(
        alpha.clone(),
        TargetCapability::known(vec!["build".to_string(), "custom".to_string()]),
    );
    app.status = "kept".to_string();
    app.set_selection(
        Selection::TargetAction {
            target: alpha,
            action_id: "target.test".to_string(),
        },
        &Flags::default(),
    );
    assert_eq!(app.status, "kept");
}

fn all_target_verbs_app() -> App {
    let mut app = sample_app();
    let alpha = NodeKey::new(NodeKind::Target, "alpha");
    app.capabilities.insert(
        alpha.clone(),
        TargetCapability::known(
            [
                "configure",
                "build",
                "test",
                "pack",
                "run",
                "clean",
                "install",
                "deploy",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
        ),
    );
    app.disabled = None;
    app.expanded.insert(alpha.clone(), true);
    app.actions_expanded.insert(alpha, true);
    app
}

fn structured_event(value: Value) -> Value {
    serde_json::json!(value)
}

#[test]
fn action_state_transition_matrix_and_event_correlation() {
    let mut app = all_target_verbs_app();
    // Queued -> Running -> Ok with duration.
    app.mark_action_ref(
        "target:alpha#configure",
        Some("configure"),
        ActionState::Queued,
        None,
    );
    assert_eq!(
        app.action_states.get("target:alpha#configure"),
        Some(&ActionState::Queued)
    );
    assert_eq!(
        app.target_last_action
            .get(&NodeKey::new(NodeKind::Target, "alpha"))
            .map(|last| last.state),
        Some(ActionState::Queued)
    );
    app.apply_structured_event(&structured_event(serde_json::json!({
        "type": "taskStarted",
        "taskId": "alpha",
        "kind": "native",
        "ref": "target:alpha#configure",
        "verb": "configure"
    })));
    assert_eq!(
        app.action_states.get("target:alpha#configure"),
        Some(&ActionState::Running)
    );
    app.apply_structured_event(&structured_event(serde_json::json!({
        "type": "taskLog",
        "taskId": "alpha",
        "ref": "target:alpha#configure",
        "verb": "configure",
        "stream": "stdout",
        "text": "hello"
    })));
    app.apply_structured_event(&structured_event(serde_json::json!({
        "type": "taskDiagnostic",
        "taskId": "alpha",
        "ref": "target:alpha#configure",
        "verb": "configure",
        "diagnostic": {"code": "X", "severity": "warning", "message": "w"}
    })));
    app.apply_structured_event(&structured_event(serde_json::json!({
        "type": "taskArtifact",
        "taskId": "alpha",
        "ref": "target:alpha#configure",
        "verb": "configure",
        "artifact": {"id": "artifact:alpha/x", "kind": "file", "classification": "core-computed"}
    })));
    let summary = app
        .action_events
        .get("target:alpha#configure")
        .expect("event summary");
    assert_eq!(summary.logs, 1);
    assert_eq!(summary.diagnostics, 1);
    assert_eq!(summary.artifacts, 1);
    app.apply_structured_event(&structured_event(serde_json::json!({
        "type": "taskFinished",
        "taskId": "alpha",
        "ref": "target:alpha#configure",
        "verb": "configure",
        "status": "success",
        "durationMs": 12
    })));
    assert_eq!(
        app.action_states.get("target:alpha#configure"),
        Some(&ActionState::Ok)
    );
    assert_eq!(
        app.action_durations.get("target:alpha#configure"),
        Some(&12)
    );

    // Every terminal status maps distinctly, isolated by canonical ref.
    for (verb, status, expected) in [
        ("build", "success", ActionState::Ok),
        ("test", "failed", ActionState::Failed),
        ("pack", "skipped", ActionState::Skipped),
        ("run", "cancelled", ActionState::Cancelled),
        ("install", "timed_out", ActionState::TimedOut),
    ] {
        let ref_ = format!("target:alpha#{verb}");
        app.apply_structured_event(&structured_event(serde_json::json!({
            "type": "taskStarted",
            "taskId": "alpha",
            "ref": ref_,
            "verb": verb
        })));
        app.apply_structured_event(&structured_event(serde_json::json!({
            "type": "taskFinished",
            "taskId": "alpha",
            "ref": ref_,
            "verb": verb,
            "status": status,
            "durationMs": 7
        })));
        assert_eq!(
            app.action_states.get(&ref_),
            Some(&expected),
            "{verb} -> {expected:?}"
        );
    }
    assert_eq!(
        app.action_states.get("target:alpha#configure"),
        Some(&ActionState::Ok),
        "events must not collide across actions"
    );
}

#[test]
fn action_and_target_rendering_badges_details_and_selection_stability() {
    let mut app = all_target_verbs_app();
    let alpha = NodeKey::new(NodeKind::Target, "alpha");
    app.apply_structured_event(&structured_event(serde_json::json!({
        "type": "taskStarted",
        "taskId": "alpha",
        "ref": "target:alpha#configure",
        "verb": "configure"
    })));
    app.apply_structured_event(&structured_event(serde_json::json!({
        "type": "taskFinished",
        "taskId": "alpha",
        "ref": "target:alpha#configure",
        "verb": "configure",
        "status": "success",
        "durationMs": 21
    })));
    app.selection = Selection::Node(alpha.clone());
    let text = buffer_text(&draw_at(&mut app, 120, 40));
    assert!(text.contains("[ok configure]"), "{text}");
    assert!(text.contains("Configure C [ok 21ms]"), "{text}");
    let details = details_action_ids(&app);
    assert!(details.iter().any(|id| id == "target.configure"));
    app.set_selection(
        Selection::TargetAction {
            target: alpha.clone(),
            action_id: "target.configure".to_string(),
        },
        &Flags::default(),
    );
    let lines = app.detail_lines();
    assert!(
        lines.contains(&"action configure: ok (21ms)".to_string()),
        "{lines:?}"
    );

    // Selection movement and status text must not overwrite action state/status.
    app.status = "custom status".to_string();
    app.set_selection(Selection::Node(alpha.clone()), &Flags::default());
    let _ = handle_key(&mut app, key(KeyCode::Char('j')), &Flags::default(), 0);
    let _ = handle_key(&mut app, key(KeyCode::Char('k')), &Flags::default(), 0);
    assert_eq!(app.status, "custom status");
    assert_eq!(
        app.action_states.get("target:alpha#configure"),
        Some(&ActionState::Ok)
    );

    // Running summary replaces the previous completed badge.
    app.apply_structured_event(&structured_event(serde_json::json!({
        "type": "taskStarted",
        "taskId": "alpha",
        "ref": "target:alpha#build",
        "verb": "build"
    })));
    assert_eq!(
        app.target_last_action.get(&alpha).map(|last| last.state),
        Some(ActionState::Running)
    );
    let text = buffer_text(&draw_at(&mut app, 120, 40));
    assert!(text.contains("[running build]"), "{text}");
    // Narrow pane still renders deterministic wrapped/truncated output.
    let narrow = buffer_text(&draw_at(&mut app, 44, 18));
    assert!(!narrow.is_empty());
}

#[test]
fn prerequisite_rerun_env_switch_refresh_and_exit_invalidation() {
    let mut app = all_target_verbs_app();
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
            env: None,
            exec: None,
            deps: None,
            action_prereqs: HashMap::from([
                ("build".to_string(), vec!["configure".to_string()]),
                ("test".to_string(), vec!["build".to_string()]),
                ("pack".to_string(), vec!["build".to_string()]),
                ("run".to_string(), vec!["build".to_string()]),
                ("install".to_string(), vec!["pack".to_string()]),
                ("deploy".to_string(), vec!["pack".to_string()]),
            ]),
            disabled_actions: HashMap::new(),
            install_prefix: None,
            install_mode: None,
            destructive_reset: false,
        }),
    );
    for verb in [
        "configure",
        "build",
        "test",
        "pack",
        "run",
        "install",
        "deploy",
    ] {
        app.mark_action_ref(
            &format!("target:alpha#{verb}"),
            Some(verb),
            ActionState::Ok,
            Some(3),
        );
    }
    app.apply_structured_event(&structured_event(serde_json::json!({
        "type": "taskStarted",
        "taskId": "alpha",
        "ref": "target:alpha#configure",
        "verb": "configure"
    })));
    assert_eq!(
        app.action_states.get("target:alpha#configure"),
        Some(&ActionState::Running)
    );
    for verb in ["build", "test", "pack", "run", "install", "deploy"] {
        assert_eq!(
            app.action_states.get(&format!("target:alpha#{verb}")),
            Some(&ActionState::Stale),
            "{verb} should be stale after configure rerun"
        );
    }
    assert_eq!(app.action_states.get("target:alpha#clean"), None);
    app.apply_structured_event(&structured_event(serde_json::json!({
        "type": "taskFinished",
        "taskId": "alpha",
        "ref": "target:alpha#configure",
        "verb": "configure",
        "status": "success",
        "durationMs": 5
    })));
    assert_eq!(
        app.action_states.get("target:alpha#configure"),
        Some(&ActionState::Ok)
    );
    assert_eq!(
        app.action_states.get("target:alpha#build"),
        Some(&ActionState::Stale)
    );

    // Env/session override switch invalidates all cached action states.
    app.mark_action_ref(
        "target:alpha#configure",
        Some("configure"),
        ActionState::Ok,
        Some(9),
    );
    app.activate_env_id("alt");
    assert_eq!(
        app.action_states.get("target:alpha#configure"),
        Some(&ActionState::Stale)
    );
    assert_eq!(
        app.target_last_action.get(&alpha).map(|last| last.state),
        Some(ActionState::Stale)
    );

    // Config refresh marks prior states stale.
    app.mark_action_ref(
        "target:alpha#configure",
        Some("configure"),
        ActionState::Ok,
        Some(4),
    );
    let list = serde_json::json!({"targets": ["alpha", "beta"], "tasks": [], "envs": [], "deps": [], "exec": []});
    app.refresh_from_queries(Ok(list), Ok(sample_graph()), &Flags::default());
    assert_eq!(
        app.action_states.get("target:alpha#configure"),
        Some(&ActionState::Stale)
    );

    // A fresh app (restart/exit) has no transient action state.
    let fresh = all_target_verbs_app();
    assert!(fresh.action_states.is_empty());
    assert!(fresh.target_last_action.is_empty());
}

#[test]
fn completed_action_row_keeps_selection_highlight() {
    let mut app = all_target_verbs_app();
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
            env: None,
            exec: None,
            deps: None,
            action_prereqs: HashMap::new(),
            disabled_actions: HashMap::new(),
            install_prefix: None,
            install_mode: None,
            destructive_reset: false,
        }),
    );
    let flags = Flags::default();
    app.selection = Selection::Node(alpha.clone());
    // Navigate onto the Action row using the same keyboard path users use.
    let _ = handle_key(&mut app, key(KeyCode::Char('j')), &flags, 0);
    assert_eq!(
        app.selection,
        Selection::ActionGroup {
            target: alpha.clone()
        }
    );
    let _ = handle_key(&mut app, key(KeyCode::Char('j')), &flags, 0);
    let expected_selection = Selection::TargetAction {
        target: alpha.clone(),
        action_id: "target.configure".to_string(),
    };
    assert_eq!(app.selection, expected_selection);

    // Every non-idle action state must keep the selected row's reverse+bold highlight.
    for state in [
        ActionState::Queued,
        ActionState::Running,
        ActionState::Ok,
        ActionState::Failed,
        ActionState::Skipped,
        ActionState::Cancelled,
        ActionState::TimedOut,
        ActionState::Stale,
    ] {
        let duration = if state == ActionState::Ok {
            Some(23)
        } else {
            None
        };
        app.mark_action_ref("target:alpha#configure", Some("configure"), state, duration);
        assert_eq!(
            app.selection, expected_selection,
            "state transitions must not move selection"
        );
        let terminal = draw_at(&mut app, 120, 40);
        let buffer = terminal.backend().buffer();
        let mut found = false;
        for y in 0..buffer.area.height {
            let text: String = (0..buffer.area.width)
                .filter_map(|x| buffer.cell((x, y)).map(|cell| cell.symbol()))
                .collect();
            if !text.contains("Configure C ") {
                continue;
            }
            found = true;
            let highlighted = (0..buffer.area.width).any(|x| {
                buffer
                    .cell((x, y))
                    .map(|cell| {
                        cell.modifier.contains(Modifier::REVERSED)
                            && cell.modifier.contains(Modifier::BOLD)
                    })
                    .unwrap_or(false)
            });
            assert!(
                highlighted,
                "selected action row in state {} lost highlight: {text}",
                state.label()
            );
        }
        assert!(
            found,
            "expected Configure action row for state {}",
            state.label()
        );
    }

    // Also verify no-color terminals preserve the selection modifiers.
    app.color = false;
    let terminal = draw_at(&mut app, 120, 40);
    let buffer = terminal.backend().buffer();
    let has_selected = (0..buffer.area.height).any(|y| {
        let text: String = (0..buffer.area.width)
            .filter_map(|x| buffer.cell((x, y)).map(|cell| cell.symbol()))
            .collect();
        text.contains("Configure C ")
            && (0..buffer.area.width).any(|x| {
                buffer
                    .cell((x, y))
                    .map(|cell| cell.modifier.contains(Modifier::REVERSED))
                    .unwrap_or(false)
            })
    });
    assert!(has_selected, "no-color selected action row lost highlight");

    // The row remains logically enabled and executable after completion.
    app.mark_action_ref(
        "target:alpha#configure",
        Some("configure"),
        ActionState::Ok,
        Some(23),
    );
    assert_eq!(app.palette_action_enabled("target.configure"), Ok(()));
    let plan = app
        .exec_plan_for_selection("configure")
        .expect("completed action must remain executable");
    assert_eq!(plan.verb, "configure");
    assert_eq!(plan.selector, "target:alpha");
}

#[test]
fn install_prefix_capability_disabled_reason_shared_by_surfaces() {
    let mut app = all_target_verbs_app();
    let alpha = NodeKey::new(NodeKind::Target, "alpha");
    let reason = crate::tui_action::INSTALL_PREFIX_REQUIRED_REASON.to_string();
    app.capabilities.insert(
        alpha.clone(),
        TargetCapability::Known {
            verbs: [
                "configure",
                "build",
                "test",
                "pack",
                "run",
                "clean",
                "deploy",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            disabled: std::collections::BTreeMap::from([("install".to_string(), reason.clone())]),
        },
    );
    let flags = Flags::default();
    app.focus = PaneId::Workspace;
    app.expanded.insert(alpha.clone(), true);
    app.actions_expanded.insert(alpha.clone(), true);
    app.selection = Selection::Node(alpha.clone());

    assert_eq!(
        app.palette_action_enabled("target.install"),
        Err(reason.clone())
    );
    assert_eq!(app.exec_plan_for_selection("install").unwrap_err(), reason);
    let text = buffer_text(&draw_at(&mut app, 120, 40));
    assert!(text.contains("Install i (disabled:"), "{text}");
    let _ = handle_key(&mut app, key(KeyCode::Char('i')), &flags, 0);
    assert!(app.running.is_none());
    assert_eq!(app.status, format!("action disabled: {reason}"));

    // Describe parsing removes a supported-but-disabled verb and keeps its reason.
    let info = DescribeInfo::from_value(
        &serde_json::json!({
            "selector": "target:alpha",
            "kind": "target",
            "id": "alpha",
            "adapter": "cmake",
            "verbs": ["build", "install"],
            "actions": [
                {"id": "build", "enabled": true, "reason": null, "prerequisites": ["configure"]},
                {"id": "install", "enabled": false, "reason": reason, "prerequisites": ["pack"]}
            ]
        }),
        "target:alpha",
    );
    assert_eq!(info.verbs, Some(vec!["build".to_string()]));
    assert_eq!(info.disabled_actions.get("install"), Some(&reason));
}

#[test]
fn prerequisite_failure_skipped_state_survives_done_fallback() {
    let mut app = all_target_verbs_app();
    let alpha = NodeKey::new(NodeKind::Target, "alpha");
    let (tx, rx) = mpsc::sync_channel::<UiEvent>(16);
    let event = |value: Value| UiEvent::Event(structured_event(value));
    tx.send(event(serde_json::json!({
        "type": "taskStarted",
        "taskId": "alpha",
        "ref": "target:alpha#pack",
        "verb": "pack"
    })))
    .unwrap();
    tx.send(event(serde_json::json!({
        "type": "taskFinished",
        "taskId": "alpha",
        "ref": "target:alpha#pack",
        "verb": "pack",
        "status": "failed",
        "durationMs": 3
    })))
    .unwrap();
    tx.send(event(serde_json::json!({
        "type": "taskStarted",
        "taskId": "alpha",
        "ref": "target:alpha#install",
        "verb": "install"
    })))
    .unwrap();
    tx.send(event(serde_json::json!({
        "type": "taskFinished",
        "taskId": "alpha",
        "ref": "target:alpha#install",
        "verb": "install",
        "status": "skipped",
        "durationMs": 0
    })))
    .unwrap();
    tx.send(UiEvent::Done {
        verb: "install".to_string(),
        selector: "target:alpha".into(),
        code: 1,
    })
    .unwrap();
    app.running = Some(RunningJob {
        verb: "install".to_string(),
        selector: "target:alpha".into(),
        node_key: Some(alpha.clone()),
        rx: Some(rx),
        cancel: CancelState::default(),
        retry_signal: None,
        handle: None,
        task_finished_event: false,
    });
    assert_eq!(service_running(&mut app, 0), None);
    assert!(app.running.is_none());
    assert_eq!(
        app.action_states.get("target:alpha#install"),
        Some(&ActionState::Skipped),
        "job Done fallback must not turn a structured skipped action into failed"
    );
    assert_eq!(
        app.action_states.get("target:alpha#pack"),
        Some(&ActionState::Failed)
    );
    assert_eq!(app.states.get(&alpha), Some(&NodeState::Failed));

    // A pre-task failure (no structured task event) still falls back to failed.
    let (tx, rx) = mpsc::sync_channel::<UiEvent>(4);
    tx.send(UiEvent::Done {
        verb: "install".to_string(),
        selector: "target:alpha".into(),
        code: 1,
    })
    .unwrap();
    app.running = Some(RunningJob {
        verb: "install".to_string(),
        selector: "target:alpha".into(),
        node_key: Some(alpha.clone()),
        rx: Some(rx),
        cancel: CancelState::default(),
        retry_signal: None,
        handle: None,
        task_finished_event: false,
    });
    assert_eq!(service_running(&mut app, 0), None);
    assert_eq!(
        app.action_states.get("target:alpha#install"),
        Some(&ActionState::Failed)
    );
}

fn push_event(app: &mut App, event: Value) {
    for record in project_event(&event) {
        app.logs.push_record(record);
    }
}

fn workspace_dir(flags: &Flags) -> std::path::PathBuf {
    std::path::PathBuf::from(flags.manifest.as_ref().expect("manifest"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn links_app(tag: &str) -> (Flags, std::path::PathBuf, App) {
    let flags = workspace_flags(tag, "");
    let dir = workspace_dir(&flags);
    let mut app = App::from_queries(
        &flags,
        &list_json(&["alpha", "beta"], &[]),
        Ok(sample_graph()),
    );
    app.orca_file_link_guard = false;
    (flags, dir, app)
}

fn write_nested(path: &std::path::Path, text: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, text).unwrap();
}

#[test]
fn warning_diagnostic_renders_yellow_and_error_red() {
    let mut app = sample_app();
    app.color = true;
    push_event(
        &mut app,
        serde_json::json!({"type":"taskDiagnostic","timestamp":"2026-12-27T12:27:15Z","taskId":"t","diagnostic":{"code":"W1","severity":"warning","message":"warn-msg"}}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskDiagnostic","timestamp":"2026-12-27T12:27:15Z","taskId":"t","diagnostic":{"code":"E1","severity":"error","message":"err-msg"}}),
    );
    let terminal = draw_at(&mut app, 140, 40);
    let text = buffer_text(&terminal);
    assert!(text.contains("diagnostic warning t W1: warn-msg"), "{text}");
    assert!(text.contains("diagnostic error t E1: err-msg"), "{text}");
    let warning = row_styles(&terminal, "diagnostic warning");
    assert!(warning.iter().any(|(fg, _)| *fg == Color::Yellow));
    assert!(!warning.iter().any(|(fg, _)| *fg == Color::Red));
    let error = row_styles(&terminal, "diagnostic error");
    assert!(error.iter().any(|(fg, _)| *fg == Color::Red));

    app.color = false;
    let terminal = draw_at(&mut app, 140, 40);
    assert!(all_cells_no_fg(&terminal));
    let text = buffer_text(&terminal);
    assert!(text.contains("diagnostic warning t W1: warn-msg"));
    assert!(text.contains("diagnostic error t E1: err-msg"));
    let error = row_styles(&terminal, "diagnostic error");
    assert!(error
        .iter()
        .any(|(_, modifier)| modifier.contains(Modifier::BOLD)));
    let warning = row_styles(&terminal, "diagnostic warning");
    assert!(!warning
        .iter()
        .any(|(_, modifier)| modifier.contains(Modifier::BOLD)));
}

#[test]
fn run_finished_release_guard_warnings_stay_warning_not_error() {
    let mut app = sample_app();
    app.color = true;
    let diagnostic = |code: &str| serde_json::json!({"code": code, "severity": "warning", "message": format!("warning {code}")});
    push_event(
        &mut app,
        serde_json::json!({
            "type":"runFinished","timestamp":"2026-12-27T12:27:15Z",
            "status":"success_with_skips","exitCode":0,
            "counts":{"tasks":1,"succeeded":1},
            "runDir":".polyorch/runs/r","provenancePath":".polyorch/runs/r/provenance.json",
            "diagnostics":[
                diagnostic("POLYORCH_RELEASE_UNTRACKED_FILE"),
                diagnostic("POLYORCH_RELEASE_DIRTY_WORKTREE"),
                diagnostic("POLYORCH_RELEASE_NO_GIT")
            ]
        }),
    );
    let terminal = draw_at(&mut app, 160, 40);
    for code in [
        "POLYORCH_RELEASE_UNTRACKED_FILE",
        "POLYORCH_RELEASE_DIRTY_WORKTREE",
        "POLYORCH_RELEASE_NO_GIT",
    ] {
        let styles = row_styles(&terminal, code);
        assert!(
            styles.iter().any(|(fg, _)| *fg == Color::Yellow),
            "{code} not yellow"
        );
        assert!(
            !styles.iter().any(|(fg, _)| *fg == Color::Red),
            "{code} rendered red"
        );
        assert!(buffer_text(&terminal).contains("diagnostic warning"));
    }
    let run_styles = row_styles(&terminal, "run success_with_skips");
    assert!(run_styles.iter().any(|(fg, _)| *fg == Color::Green));

    let dir = std::env::temp_dir().join(format!(
        "polyorch-release-nogit-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let warnings = polyorch_core::release::ReleaseGuard::new(&dir)
        .check_start()
        .unwrap();
    let no_git = warnings
        .iter()
        .find(|diag| diag.code == "POLYORCH_RELEASE_NO_GIT")
        .expect("non-git workspace must warn NO_GIT");
    assert_eq!(no_git.severity, polyorch_core::Severity::Warning);
    let diagnostics = warnings
        .iter()
        .map(|diag| serde_json::to_value(diag).unwrap())
        .collect::<Vec<_>>();
    let mut real = sample_app();
    real.color = true;
    push_event(
        &mut real,
        serde_json::json!({
            "type":"runFinished","timestamp":"2026-12-27T12:27:15Z",
            "status":"success","exitCode":0,"counts":{"tasks":1},
            "runDir":".polyorch/runs/r","provenancePath":".polyorch/runs/r/provenance.json",
            "diagnostics": diagnostics
        }),
    );
    let terminal = draw_at(&mut real, 160, 40);
    let styles = row_styles(&terminal, "POLYORCH_RELEASE_NO_GIT");
    assert!(styles.iter().any(|(fg, _)| *fg == Color::Yellow));
    assert!(!styles.iter().any(|(fg, _)| *fg == Color::Red));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn task_log_stderr_stream_and_success_substring_style() {
    let mut app = sample_app();
    app.color = true;
    push_event(
        &mut app,
        serde_json::json!({"type":"taskLog","timestamp":"2026-12-27T12:27:15Z","taskId":"t","stream":"stdout","text":"build success failed error"}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskLog","timestamp":"2026-12-27T12:27:15Z","taskId":"t","stream":"stderr","text":"warning stream success failed"}),
    );
    let terminal = draw_at(&mut app, 140, 40);
    let text = buffer_text(&terminal);
    assert!(
        text.contains("log t stdout: build success failed error"),
        "{text}"
    );
    assert!(
        text.contains("log t stderr: warning stream success failed"),
        "{text}"
    );
    let stdout = row_styles(&terminal, "log t stdout");
    assert!(stdout
        .iter()
        .all(|(fg, _)| !matches!(fg, Color::Yellow | Color::Red | Color::Green)));
    let stderr = row_styles(&terminal, "log t stderr");
    assert!(stderr.iter().any(|(fg, _)| *fg == Color::Yellow));
    assert!(!stderr.iter().any(|(fg, _)| *fg == Color::Red));
    assert!(!stderr.iter().any(|(fg, _)| *fg == Color::Green));
}

#[test]
fn no_color_keeps_textual_severity_and_no_ansi() {
    let mut app = sample_app();
    app.color = false;
    push_event(
        &mut app,
        serde_json::json!({"type":"taskDiagnostic","timestamp":"2026-12-27T12:27:15Z","taskId":"t","diagnostic":{"code":"W1","severity":"warning","message":"warn\u{1b}]8;;https://x\u{7}"}}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskDiagnostic","timestamp":"2026-12-27T12:27:15Z","taskId":"t","diagnostic":{"code":"E1","severity":"error","message":"err"}}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskLog","timestamp":"2026-12-27T12:27:15Z","taskId":"t","stream":"stderr","text":"stderr-msg"}),
    );
    app.logs.push_ui(
        LogSeverity::Warning,
        LogStream::None,
        "warning ui status".to_string(),
    );
    let terminal = draw_at(&mut app, 140, 40);
    assert!(all_cells_no_fg(&terminal), "no-color emitted fg colors");
    let text = buffer_text(&terminal);
    assert!(text.contains("diagnostic warning t W1: warn"), "{text}");
    assert!(text.contains("\\x1b]8;;https://x\\x07"), "{text}");
    assert!(!text.contains('\x1b'));
    assert!(text.contains("diagnostic error t E1: err"), "{text}");
    assert!(text.contains("log t stderr: stderr-msg"), "{text}");
    assert!(text.contains("warning ui status"), "{text}");
    let error = row_styles(&terminal, "diagnostic error");
    assert!(error
        .iter()
        .any(|(_, modifier)| modifier.contains(Modifier::BOLD)));
    assert!(!app
        .logs
        .all_links()
        .iter()
        .any(|link| link.label.contains("https://x")));
}

#[test]
fn ui_status_lines_use_explicit_records() {
    let mut app = sample_app();
    app.logs.push_ui(
        LogSeverity::Warning,
        LogStream::None,
        "warning status line".to_string(),
    );
    app.logs.push_ui(
        LogSeverity::Error,
        LogStream::None,
        "error status line".to_string(),
    );
    app.logs.push_ui(
        LogSeverity::Info,
        LogStream::None,
        "failed success plain child words".to_string(),
    );
    assert_eq!(app.logs.entries[0].text, "- warning status line");
    assert_eq!(app.logs.entries[0].tone, LogTone::Warning);
    assert_eq!(app.logs.entries[1].text, "- error status line");
    assert_eq!(app.logs.entries[1].tone, LogTone::Error);
    assert_eq!(
        app.logs.entries[2].text,
        "- failed success plain child words"
    );
    assert_eq!(app.logs.entries[2].tone, LogTone::Normal);
    assert!(app
        .logs
        .entries
        .iter()
        .all(|entry| entry.text.starts_with("- ")));
    app.color = true;
    let terminal = draw_at(&mut app, 140, 40);
    let plain = row_styles(&terminal, "failed success plain child words");
    assert!(plain.iter().all(|(fg, _)| *fg == Color::Reset));
}

#[test]
fn timestamp_prefix_renders_utc_full_date() {
    let mut app = sample_app();
    push_event(
        &mut app,
        serde_json::json!({"type":"runStarted","timestamp":"2026-12-27T12:27:15Z","command":"build","mode":"default","platform":"linux-x64","runId":"r1"}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"runStarted","command":"build","mode":"default","platform":"linux-x64","runId":"r2"}),
    );
    app.logs.push_ui(
        LogSeverity::Info,
        LogStream::None,
        "status line".to_string(),
    );
    let terminal = draw_at(&mut app, 140, 40);
    let text = buffer_text(&terminal);
    assert!(
        text.contains("2026-12-27T12:27:15Z run start command=build"),
        "{text}"
    );
    assert!(text.contains("- run start command=build"), "{text}");
    assert!(text.contains("- status line"), "{text}");
}

#[test]
fn log_links_mouse_and_keyboard_jump_ref_artifact_log_and_provenance() {
    let (flags, dir, mut app) = links_app("links-jump");
    write_nested(&dir.join("dist/lib.a"), "artifact-canary");
    write_nested(
        &dir.join(".polyorch/runs/r/logs/t.stdout.log"),
        "log-canary",
    );
    write_nested(&dir.join(".polyorch/runs/r/provenance.json"), "prov-canary");
    write_nested(&dir.join(".polyorch/runs/r/events.ndjson"), "{}\n");
    push_event(
        &mut app,
        serde_json::json!({"type":"taskStarted","timestamp":"2026-12-27T12:27:15Z","taskId":"t","kind":"native","ref":"target:alpha","verb":"build"}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskArtifact","timestamp":"2026-12-27T12:27:15Z","taskId":"t","artifact":{"id":"artifact:alpha/lib","kind":"file","classification":"core-computed","locator":"dist/lib.a"}}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskFinished","timestamp":"2026-12-27T12:27:15Z","taskId":"t","status":"success","exitCode":0,"durationMs":1,"logPaths":[".polyorch/runs/r/logs/t.stdout.log"]}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"runFinished","timestamp":"2026-12-27T12:27:15Z","status":"success","exitCode":0,"counts":{"tasks":1},"runDir":".polyorch/runs/r","provenancePath":".polyorch/runs/r/provenance.json","diagnostics":[]}),
    );
    let kinds: Vec<LogLinkKind> = app.logs.all_links().iter().map(|l| l.kind).collect();
    assert_eq!(
        kinds,
        vec![
            LogLinkKind::Ref,
            LogLinkKind::Artifact,
            LogLinkKind::Log,
            LogLinkKind::Run,
            LogLinkKind::Provenance
        ]
    );
    app.focus_pane(PaneId::Logs);
    let _ = draw_at(&mut app, 160, 45);
    assert!(
        !app.log_link_hits.is_empty(),
        "no clickable link hit regions"
    );

    // Keyboard: ref selects Workspace target/action.
    for _ in 0..10 {
        if app.focused_log_link().map(|l| l.kind) == Some(LogLinkKind::Ref) {
            break;
        }
        let _ = handle_key(&mut app, key(KeyCode::Char('n')), &flags, 0);
    }
    assert_eq!(app.focused_log_link().unwrap().kind, LogLinkKind::Ref);
    let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
    assert_eq!(app.focus, PaneId::Workspace);
    match &app.selection {
        Selection::TargetAction { target, action_id } => {
            assert_eq!(target, &NodeKey::new(NodeKind::Target, "alpha"));
            assert_eq!(action_id, "target.build");
        }
        other => panic!("expected target action selection, got {other:?}"),
    }

    // Keyboard: artifact preview in read-only Main.
    app.focus_pane(PaneId::Logs);
    app.log_link_focus = None;
    for _ in 0..10 {
        if app.focused_log_link().map(|l| l.kind) == Some(LogLinkKind::Artifact) {
            break;
        }
        let _ = handle_key(&mut app, key(KeyCode::Char('n')), &flags, 0);
    }
    assert_eq!(app.focused_log_link().unwrap().kind, LogLinkKind::Artifact);
    let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
    assert_eq!(app.focus, PaneId::Main);
    assert_eq!(app.main_view, MainView::File("dist/lib.a".into()));
    let text = buffer_text(&draw_at(&mut app, 160, 45));
    assert!(text.contains("artifact-canary"), "{text}");
    assert!(app.edit.is_none(), "preview must be read-only");

    // Mouse: log link opens read-only preview.
    app.focus_pane(PaneId::Logs);
    let _ = draw_at(&mut app, 160, 45);
    let log_hit = app
        .log_link_hits
        .iter()
        .find(|hit| hit.link.kind == LogLinkKind::Log)
        .cloned()
        .expect("log link hit");
    handle_mouse_at(
        &mut app,
        mouse_event(
            MouseEventKind::Down(MouseButton::Left),
            log_hit.rect.x + log_hit.rect.width.saturating_sub(1),
            log_hit.rect.y,
        ),
        &flags,
        0,
    );
    assert_eq!(app.focus, PaneId::Main);
    assert_eq!(
        app.main_view,
        MainView::File(".polyorch/runs/r/logs/t.stdout.log".into())
    );
    let text = buffer_text(&draw_at(&mut app, 160, 45));
    assert!(text.contains("log-canary"), "{text}");

    // Mouse: run directory preview and provenance preview.
    app.focus_pane(PaneId::Logs);
    let _ = draw_at(&mut app, 160, 45);
    let run_hit = app
        .log_link_hits
        .iter()
        .find(|hit| hit.link.kind == LogLinkKind::Run)
        .cloned()
        .expect("run link hit");
    handle_mouse_at(
        &mut app,
        mouse_event(
            MouseEventKind::Down(MouseButton::Left),
            run_hit.rect.x + run_hit.rect.width.saturating_sub(1),
            run_hit.rect.y,
        ),
        &flags,
        0,
    );
    assert_eq!(app.main_view, MainView::File(".polyorch/runs/r".into()));
    let text = buffer_text(&draw_at(&mut app, 160, 45));
    assert!(text.contains("events.ndjson"), "{text}");

    app.focus_pane(PaneId::Logs);
    let _ = draw_at(&mut app, 160, 45);
    let prov_hit = app
        .log_link_hits
        .iter()
        .find(|hit| hit.link.kind == LogLinkKind::Provenance)
        .cloned()
        .expect("provenance link hit");
    handle_mouse_at(
        &mut app,
        mouse_event(
            MouseEventKind::Down(MouseButton::Left),
            prov_hit.rect.x + prov_hit.rect.width.saturating_sub(1),
            prov_hit.rect.y,
        ),
        &flags,
        0,
    );
    let text = buffer_text(&draw_at(&mut app, 160, 45));
    assert!(text.contains("prov-canary"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn log_link_code_jump_opens_readonly_preview_and_respects_edit_gate() {
    let (flags, dir, mut app) = links_app("links-code");
    let mut source = String::new();
    for i in 1..=30 {
        if i == 20 {
            source.push_str("int line-20-canary = 1;\n");
        } else {
            source.push_str(&format!("int line-{i} = {i};\n"));
        }
    }
    write_nested(&dir.join("src/main.cpp"), &source);
    push_event(
        &mut app,
        serde_json::json!({
            "type":"taskDiagnostic","timestamp":"2026-12-27T12:27:15Z","taskId":"t",
            "diagnostic":{"code":"POLYORCH_ADAPTER_CARGO_BUILD_FAILED","severity":"error","message":"compile failed",
            "detail":{"location":{"path":"src/main.cpp","line":20,"column":5,"endLine":20,"endColumn":9}}}
        }),
    );
    app.focus_pane(PaneId::Logs);
    let _ = draw_at(&mut app, 100, 30);
    let hit = app
        .log_link_hits
        .iter()
        .find(|hit| hit.link.kind == LogLinkKind::Code)
        .cloned()
        .expect("code link hit");
    assert!(hit.link.label.contains("src/main.cpp:20:5"));
    app.log_link_focus = None;
    let _ = handle_key(&mut app, key(KeyCode::Char('n')), &flags, 0);
    assert_eq!(app.focused_log_link().unwrap().kind, LogLinkKind::Code);
    let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
    assert_eq!(app.focus, PaneId::Main);
    assert_eq!(app.main_view, MainView::File("src/main.cpp".into()));
    assert!(app.edit.is_none());
    let width = app.main_viewport().width.max(1) as usize;
    let expected_row = code_link_scroll_row(
        &app.cached_preview("src/main.cpp").unwrap().lines,
        width,
        app.main_wrap,
        20,
        5,
    );
    let total = main_preview_rows(&mut app, width).len();
    let viewport = app.main_viewport().height.max(1) as usize;
    assert_eq!(
        app.main_scroll,
        expected_row.min(total.saturating_sub(viewport))
    );
    let terminal = draw_at(&mut app, 100, 30);
    let text = buffer_text(&terminal);
    assert!(text.contains("line-20-canary"), "{text}");

    // Edit stays gated off: 'e' refuses and never opens an edit session.
    let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
    assert!(app.edit.is_none());
    assert!(
        app.status.contains("editing is off (Ctrl-E)"),
        "{}",
        app.status
    );
    // Ctrl-E explicitly enables editing, then 'e' may edit the previewed file.
    let ctrl_e = KeyEvent::new(KeyCode::Char('e'), KeyModifiers::CONTROL);
    let _ = handle_key(&mut app, ctrl_e, &flags, 0);
    assert!(app.edit_enabled);
    let _ = handle_key(&mut app, key(KeyCode::Char('e')), &flags, 0);
    assert!(app.edit.is_some(), "edit session must open after Ctrl-E");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn log_link_hit_regions_survive_wrap_scroll_and_resize() {
    let (flags, dir, mut app) = links_app("links-wrap");
    write_nested(
        &dir.join("dist/a-very-long-artifact-path-for-wrap-testing/lib.a"),
        "wrapped-artifact-canary",
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskArtifact","timestamp":"2026-12-27T12:27:15Z","taskId":"t","artifact":{"id":"artifact:alpha/lib","kind":"file","classification":"core-computed","locator":"dist/a-very-long-artifact-path-for-wrap-testing/lib.a"}}),
    );
    for i in 0..80 {
        app.logs.push_ui(
            LogSeverity::Info,
            LogStream::None,
            format!("filler line {i}"),
        );
    }
    app.focus_pane(PaneId::Logs);
    let _ = draw_at(&mut app, 100, 30);
    assert!(
        app.log_link_hits.is_empty(),
        "scrolled past link should have no visible hits"
    );
    let _ = handle_key(&mut app, key(KeyCode::Char('g')), &flags, 0);
    let terminal = draw_at(&mut app, 100, 30);
    assert!(
        !app.log_link_hits.is_empty(),
        "link row should be visible at top"
    );
    let layout = app.last_layout.clone().unwrap();
    let content = logs_content_inner(layout.inner_pane(PaneId::Logs));
    let check_bounds = |hits: &[LogLinkHit], content: Rect| {
        assert!(!hits.is_empty());
        for hit in hits {
            assert!(hit.rect.x >= content.x, "{hit:?} outside {content:?}");
            assert!(hit.rect.y >= content.y, "{hit:?} outside {content:?}");
            assert!(
                hit.rect.x + hit.rect.width <= content.x + content.width,
                "{hit:?} outside {content:?}"
            );
            assert!(
                hit.rect.y < content.y + content.height,
                "{hit:?} outside {content:?}"
            );
        }
    };
    check_bounds(&app.log_link_hits, content);
    let _ = buffer_text(&terminal);

    // Narrower resize rewraps the link across rows; hits stay in bounds and clickable.
    let terminal = draw_at(&mut app, 80, 24);
    let layout = app.last_layout.clone().unwrap();
    let content = logs_content_inner(layout.inner_pane(PaneId::Logs));
    check_bounds(&app.log_link_hits, content);
    assert!(
        app.log_link_hits
            .iter()
            .all(|hit| point_in(hit.rect, hit.rect.x, hit.rect.y)),
        "invalid hit rect"
    );
    let hit = app.log_link_hits[0].clone();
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
    assert_eq!(
        app.main_view,
        MainView::File("dist/a-very-long-artifact-path-for-wrap-testing/lib.a".into())
    );
    let text = buffer_text(&terminal);
    assert!(
        text.contains("wrapped-artifact") || text.contains("artifact"),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn log_links_reject_escape_control_and_osc_payloads() {
    let (_flags, dir, mut app) = links_app("links-escape");
    push_event(
        &mut app,
        serde_json::json!({"type":"taskLog","timestamp":"2026-12-27T12:27:15Z","taskId":"t","stream":"stdout","text":"\u{1b}]8;;file:///etc/passwd\u{7}click\u{1b}]8;;\u{7}"}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskArtifact","timestamp":"2026-12-27T12:27:15Z","taskId":"t","artifact":{"id":"artifact:alpha/lib","kind":"file","classification":"core-computed","locator":"../escape"}}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskDiagnostic","timestamp":"2026-12-27T12:27:15Z","taskId":"t","diagnostic":{"code":"C","severity":"error","message":"bad","detail":{"location":{"path":"../outside.c","line":1,"column":1}}}}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskDiagnostic","timestamp":"2026-12-27T12:27:15Z","taskId":"t","diagnostic":{"code":"C","severity":"error","message":"bad","detail":{"location":{"path":"/etc/passwd","line":1,"column":1}}}}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskDiagnostic","timestamp":"2026-12-27T12:27:15Z","taskId":"t","diagnostic":{"code":"C","severity":"error","message":"bad","detail":{"location":{"path":"src/\u{1b}]8;;https://x\u{7}.c","line":1,"column":1}}}}),
    );
    assert!(
        app.logs.all_links().is_empty(),
        "{:?}",
        app.logs.all_links()
    );
    app.focus_pane(PaneId::Logs);
    let terminal = draw_at(&mut app, 100, 30);
    let text = buffer_text(&terminal);
    assert!(!text.contains('\x1b'), "raw ESC leaked into screen");
    assert!(text.contains("\\x1b]8;;file:///etc/passwd"), "{text}");
    assert!(app.log_link_hits.is_empty());
    assert_eq!(app.main_view, MainView::Details);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn log_link_activation_rejects_missing_symlink_and_outside_file() {
    let (flags, dir, mut app) = links_app("links-reject");
    let outside_dir = dir.parent().unwrap().join(format!(
        "outside-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&outside_dir).unwrap();
    write_nested(&outside_dir.join("secret.txt"), "outside-secret-canary");
    std::os::unix::fs::symlink(outside_dir.join("secret.txt"), dir.join("link-outside.txt"))
        .unwrap();
    write_nested(&dir.join("real.txt"), "real-canary");
    for rel in ["missing.txt", "link-outside.txt"] {
        push_event(
            &mut app,
            serde_json::json!({"type":"taskArtifact","timestamp":"2026-12-27T12:27:15Z","taskId":"t","artifact":{"id":"artifact:alpha/lib","kind":"file","classification":"core-computed","locator":rel}}),
        );
    }
    app.focus_pane(PaneId::Logs);
    let _ = draw_at(&mut app, 140, 40);
    for (rel, expected) in [
        ("missing.txt", "link rejected"),
        ("link-outside.txt", "link rejected"),
    ] {
        let hit = app
            .log_link_hits
            .iter()
            .find(|hit| matches!(&hit.link.target, LogLinkTarget::Artifact { rel: r } if r == rel))
            .cloned()
            .unwrap_or_else(|| panic!("missing hit for {rel}"));
        app.activate_log_link(&hit.link, &flags, 0);
        assert!(app.status.contains(expected), "{}", app.status);
        assert_eq!(app.main_view, MainView::Details);
        assert!(!app.logs.all_links().is_empty());
    }
    let text = buffer_text(&draw_at(&mut app, 140, 40));
    assert!(!text.contains("outside-secret-canary"), "{text}");
    assert!(app.edit.is_none());
    // A real file still opens.
    write_nested(&dir.join("real.txt"), "real-canary");
    push_event(
        &mut app,
        serde_json::json!({"type":"taskArtifact","timestamp":"2026-12-27T12:27:15Z","taskId":"t","artifact":{"id":"artifact:alpha/real","kind":"file","classification":"core-computed","locator":"real.txt"}}),
    );
    let _ = draw_at(&mut app, 140, 40);
    let hit = app
        .log_link_hits
        .iter()
        .find(
            |hit| matches!(&hit.link.target, LogLinkTarget::Artifact { rel } if rel == "real.txt"),
        )
        .cloned()
        .expect("real file hit");
    app.activate_log_link(&hit.link, &flags, 0);
    assert_eq!(app.main_view, MainView::File("real.txt".into()));
    let text = buffer_text(&draw_at(&mut app, 140, 40));
    assert!(text.contains("real-canary"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&outside_dir);
}

#[test]
fn log_links_follow_redacted_sanitized_text() {
    let (flags, dir, mut app) = links_app("links-redacted");
    write_nested(&dir.join("src/main.cpp"), "int x = 1;\nint y = 2;\n");
    push_event(
        &mut app,
        serde_json::json!({
            "type":"taskDiagnostic","timestamp":"2026-12-27T12:27:15Z","taskId":"t",
            "diagnostic":{"code":"C","severity":"warning","message":"token <redacted:TOKEN> \u{1b}[31m noisy","detail":{"location":{"path":"src/main.cpp","line":2,"column":5}}}
        }),
    );
    app.focus_pane(PaneId::Logs);
    let _ = draw_at(&mut app, 160, 45);
    let hit = app
        .log_link_hits
        .iter()
        .find(|hit| hit.link.kind == LogLinkKind::Code)
        .cloned()
        .expect("code hit after sanitized text");
    assert!(!app.logs.entries[0].text.contains('\x1b'));
    assert!(app.logs.entries[0].text.contains("<redacted:TOKEN>"));
    assert!(app.logs.entries[0].text.contains("\\x1b[31m"));
    let terminal = draw_at(&mut app, 160, 45);
    let layout = app.last_layout.clone().unwrap();
    let content = logs_content_inner(layout.inner_pane(PaneId::Logs));
    assert!(hit.rect.x >= content.x && hit.rect.y >= content.y);
    assert!(
        hit.rect.x + hit.rect.width <= content.x + content.width,
        "link hit shifted after sanitization: {hit:?} vs {content:?}"
    );
    let row = buffer_text(&terminal);
    assert!(row.contains("src/main.cpp:2:5"), "{row}");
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
    assert_eq!(app.main_view, MainView::File("src/main.cpp".into()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn log_link_keyboard_help_and_footer_documented() {
    let help = help_content();
    assert!(
        help.iter()
            .any(|line| line.contains("Log links: n/p next/previous link")
                && line.contains("Ctrl-E")),
        "help missing link keys"
    );
    let mut app = sample_app();
    app.focus_pane(PaneId::Logs);
    let terminal = draw_at(&mut app, 200, 40);
    let footer = row_text(&terminal, 39);
    assert!(footer.contains("n/p links"), "{footer:?}");
    app.open_help();
    let rows = help_wrapped_rows(240);
    let link_row = rows
        .iter()
        .position(|row| row.contains("Log links:"))
        .expect("help row for log links");
    app.help_scroll = link_row.saturating_sub(1);
    let terminal = draw_at(&mut app, 240, 40);
    let text = buffer_text(&terminal);
    assert!(text.contains("Log links:"), "{text}");
    assert!(text.contains("n/p next/previous link"), "{text}");
}

#[test]
fn cargo_compiler_span_maps_to_failure_diagnostic_detail_location() {
    let (_flags, _dir, mut app) = links_app("links-cargo-location");
    push_event(
        &mut app,
        serde_json::json!({
            "type":"taskDiagnostic","timestamp":"2026-12-27T12:27:15Z","taskId":"t",
            "diagnostic":{"code":"POLYORCH_ADAPTER_CARGO_BUILD_FAILED","severity":"error","message":"cargo build failed",
            "detail":{"location":{"path":"src/lib.rs","line":7,"column":3}}}
        }),
    );
    let rec = project_event(&serde_json::json!({
        "type":"taskLog","timestamp":"2026-12-27T12:27:15Z","taskId":"t","stream":"stdout",
        "text":"warning: unused variable\n  --> src/lib.rs:7:3\n"
    }));
    assert_eq!(rec.len(), 2);
    assert!(rec[1].plain_text().contains("--> src/lib.rs:7:3"));
    app.focus_pane(PaneId::Logs);
    let _ = draw_at(&mut app, 140, 40);
    assert!(app
        .log_link_hits
        .iter()
        .any(|h| h.link.kind == LogLinkKind::Code));
}

#[test]
fn task_blocks_indent_output_artifacts_diagnostics_and_close() {
    let mut app = sample_app();
    push_event(
        &mut app,
        serde_json::json!({"type":"taskStarted","timestamp":"2026-12-27T12:27:15Z","taskId":"cpp","kind":"native","ref":"target:cpp#build","verb":"build"}),
    );
    assert!(app.logs.open_blocks.contains_key("cpp"));
    push_event(
        &mut app,
        serde_json::json!({"type":"taskLog","timestamp":"2026-12-27T12:27:15Z","taskId":"cpp","stream":"stdout","ref":"target:cpp#build","verb":"build","text":"hello"}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskArtifact","timestamp":"2026-12-27T12:27:15Z","taskId":"cpp","ref":"target:cpp#build","verb":"build","artifact":{"id":"artifact:cpp/out","kind":"file","classification":"core-computed","locator":"dist/out"}}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskDiagnostic","timestamp":"2026-12-27T12:27:15Z","taskId":"cpp","ref":"target:cpp#build","verb":"build","diagnostic":{"code":"D","severity":"warning","message":"msg"}}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskFinished","timestamp":"2026-12-27T12:27:15Z","taskId":"cpp","ref":"target:cpp#build","verb":"build","status":"success","exitCode":0,"durationMs":1,"logPaths":[".polyorch/runs/r/logs/cpp-build.stdout.log"]}),
    );
    assert!(app.logs.open_blocks.is_empty());
    let terminal = draw_at(&mut app, 170, 40);
    let text = buffer_text(&terminal);
    for expected in [
        "2026-12-27T12:27:15Z ┌ task cpp#build start kind=native",
        "2026-12-27T12:27:15Z │ log cpp stdout: hello",
        "2026-12-27T12:27:15Z ├─ artifact cpp#build artifact:cpp/out",
        "2026-12-27T12:27:15Z ├─ diagnostic warning cpp#build D: msg",
        "2026-12-27T12:27:15Z └ task cpp#build success exit=0 duration=1  ↗ stdout",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
    }
    assert_eq!(text.matches("↗ stdout").count(), 1, "{text}");
    assert!(!text.contains("  ↗ ref"), "{text}");
    assert!(!text.contains("ref=target:cpp#build"), "{text}");
}

#[test]
fn task_blocks_parallel_keyed_by_task_id() {
    let mut app = sample_app();
    push_event(
        &mut app,
        serde_json::json!({"type":"taskStarted","timestamp":"2026-12-27T12:27:15Z","taskId":"a","kind":"native","ref":"target:a#build","verb":"build"}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskStarted","timestamp":"2026-12-27T12:27:15Z","taskId":"b","kind":"native","ref":"target:b#build","verb":"build"}),
    );
    assert!(app.logs.open_blocks.contains_key("a") && app.logs.open_blocks.contains_key("b"));
    push_event(
        &mut app,
        serde_json::json!({"type":"taskLog","timestamp":"2026-12-27T12:27:15Z","taskId":"a","stream":"stdout","text":"from-a"}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskLog","timestamp":"2026-12-27T12:27:15Z","taskId":"b","stream":"stderr","text":"from-b"}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskFinished","timestamp":"2026-12-27T12:27:15Z","taskId":"a","ref":"target:a#build","verb":"build","status":"success","exitCode":0,"durationMs":1}),
    );
    assert!(app.logs.open_blocks.contains_key("b") && !app.logs.open_blocks.contains_key("a"));
    push_event(
        &mut app,
        serde_json::json!({"type":"taskLog","timestamp":"2026-12-27T12:27:15Z","taskId":"b","stream":"stdout","text":"still-open-b"}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskFinished","timestamp":"2026-12-27T12:27:15Z","taskId":"b","ref":"target:b#build","verb":"build","status":"success","exitCode":0,"durationMs":1}),
    );
    assert!(app.logs.open_blocks.is_empty());
    let texts: Vec<String> = app.logs.entries.iter().map(|e| e.text.clone()).collect();
    assert_eq!(
        texts,
        vec![
            "2026-12-27T12:27:15Z ┌ task a#build start kind=native",
            "2026-12-27T12:27:15Z ┌ task b#build start kind=native",
            "2026-12-27T12:27:15Z │ log a stdout: from-a",
            "2026-12-27T12:27:15Z │ log b stderr: from-b",
            "2026-12-27T12:27:15Z └ task a#build success exit=0 duration=1",
            "2026-12-27T12:27:15Z │ log b stdout: still-open-b",
            "2026-12-27T12:27:15Z └ task b#build success exit=0 duration=1",
        ]
    );
}

#[test]
fn task_block_wrap_hit_regions_survive_scroll_resize_and_eviction() {
    let (flags, dir, mut app) = links_app("blocks-wrap");
    let rel = "dist/a-very-long-artifact-path-for-block-wrap/lib.a";
    write_nested(&dir.join(rel), "block-artifact-canary");
    push_event(
        &mut app,
        serde_json::json!({"type":"taskStarted","timestamp":"2026-12-27T12:27:15Z","taskId":"t","kind":"native","ref":"target:alpha#build","verb":"build"}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskArtifact","timestamp":"2026-12-27T12:27:15Z","taskId":"t","artifact":{"id":"artifact:alpha/lib","kind":"file","classification":"core-computed","locator":rel}}),
    );
    for i in 0..80 {
        app.logs
            .push_ui(LogSeverity::Info, LogStream::None, format!("filler {i}"));
    }
    app.focus_pane(PaneId::Logs);
    let _ = draw_at(&mut app, 100, 30);
    assert!(
        app.log_link_hits.is_empty(),
        "scrolled past link has no hits"
    );
    let _ = handle_key(&mut app, key(KeyCode::Char('g')), &flags, 0);
    let terminal = draw_at(&mut app, 100, 30);
    assert!(!app.log_link_hits.is_empty());
    let layout = app.last_layout.clone().unwrap();
    let content = logs_content_inner(layout.inner_pane(PaneId::Logs));
    for hit in &app.log_link_hits {
        assert!(hit.rect.x >= content.x && hit.rect.y >= content.y);
        assert!(hit.rect.x + hit.rect.width <= content.x + content.width);
        assert!(hit.rect.y < content.y + content.height);
    }
    let text = buffer_text(&terminal);
    assert!(text.contains("├─ artifact"), "{text}");
    let resized = draw_at(&mut app, 80, 24);
    for hit in &app.log_link_hits {
        assert!(hit.rect.width > 0 && hit.rect.height == 1);
    }
    let hit = app
        .log_link_hits
        .iter()
        .find(|hit| hit.link.kind == LogLinkKind::Artifact)
        .cloned()
        .expect("artifact block hit");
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
    assert_eq!(app.main_view, MainView::File(rel.into()));
    let _ = buffer_text(&resized);
    for i in 0..(MAX_LOG_LINES + 20) {
        app.logs
            .push_ui(LogSeverity::Info, LogStream::None, format!("evict-{i}"));
    }
    assert!(app.logs.len() <= MAX_LOG_LINES);
    app.focus_pane(PaneId::Logs);
    let _ = draw_at(&mut app, 100, 30);
    assert!(
        app.log_link_hits.is_empty(),
        "evicted link entries must not leave stale hit regions"
    );
    assert!(app.logs.open_blocks.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn task_block_state_bounded_after_eviction() {
    let mut buffer = LogBuffer::default();
    for i in 0..(MAX_LOG_LINES / 2 + 40) {
        let started = project_event(&serde_json::json!({
            "type":"taskStarted","timestamp":"2026-12-27T12:27:15Z","taskId":format!("t{i}"),"kind":"native","ref":format!("target:t{i}#build"),"verb":"build"
        }));
        let finished = project_event(&serde_json::json!({
            "type":"taskFinished","timestamp":"2026-12-27T12:27:15Z","taskId":format!("t{i}"),"kind":"native","ref":format!("target:t{i}#build"),"verb":"build","status":"success","exitCode":0,"durationMs":1
        }));
        for record in started {
            buffer.push_record(record);
        }
        for record in finished {
            buffer.push_record(record);
        }
    }
    assert!(buffer.open_blocks.is_empty());
    assert!(buffer.entries.len() <= MAX_LOG_LINES);
    let started = project_event(&serde_json::json!({
        "type":"taskStarted","timestamp":"2026-12-27T12:27:15Z","taskId":"lone","kind":"native","ref":"target:lone#build","verb":"build"
    }));
    for record in started {
        buffer.push_record(record);
    }
    assert!(buffer.open_blocks.contains_key("lone"));
    for i in 0..(MAX_LOG_LINES + 10) {
        buffer.push(format!("evict-{i}"));
    }
    assert!(
        buffer.open_blocks.is_empty(),
        "open block state must be pruned once its entries are evicted"
    );
    let started = project_event(&serde_json::json!({
        "type":"taskStarted","timestamp":"2026-12-27T12:27:15Z","taskId":"clear","kind":"native","ref":"target:clear#build","verb":"build"
    }));
    for record in started {
        buffer.push_record(record);
    }
    buffer.clear();
    assert!(buffer.open_blocks.is_empty());
}

#[test]
fn task_block_no_color_tokens_and_release_warning_visible() {
    let mut app = sample_app();
    app.color = false;
    push_event(
        &mut app,
        serde_json::json!({"type":"taskStarted","timestamp":"2026-12-27T12:27:15Z","taskId":"t","kind":"native","ref":"target:alpha#build","verb":"build"}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskLog","timestamp":"2026-12-27T12:27:15Z","taskId":"t","stream":"stderr","text":"stderr-msg"}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskFinished","timestamp":"2026-12-27T12:27:15Z","taskId":"t","ref":"target:alpha#build","verb":"build","status":"success","exitCode":0,"durationMs":1}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"runFinished","timestamp":"2026-12-27T12:27:15Z","status":"success","exitCode":0,"counts":{"tasks":1},"runDir":".polyorch/runs/r","provenancePath":".polyorch/runs/r/provenance.json","diagnostics":[{"code":"POLYORCH_RELEASE_NO_GIT","severity":"warning","message":"no git"}]}),
    );
    let terminal = draw_at(&mut app, 170, 40);
    assert!(all_cells_no_fg(&terminal), "no-color emitted fg colors");
    let text = buffer_text(&terminal);
    for expected in [
        "┌ task alpha#build start",
        "│ log t stderr: stderr-msg",
        "└ task alpha#build success",
        "diagnostic warning POLYORCH_RELEASE_NO_GIT: no git",
        "runDir",
        "provenance",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
    }
    assert!(!text.contains('\x1b'));
}

#[test]
fn ui_final_status_not_duplicated_in_logs() {
    let (tx, rx) = mpsc::sync_channel::<UiEvent>(8);
    tx.send(UiEvent::Event(serde_json::json!({
        "type":"runFinished","timestamp":"2026-12-27T12:27:15Z","status":"success","exitCode":0,
        "counts":{"tasks":1},"runDir":".polyorch/runs/r","provenancePath":".polyorch/runs/r/provenance.json","diagnostics":[]
    })))
    .unwrap();
    tx.send(UiEvent::Done {
        verb: "build".to_string(),
        selector: "target:alpha".into(),
        code: 0,
    })
    .unwrap();
    let mut app = sample_app();
    let alpha = NodeKey::new(NodeKind::Target, "alpha");
    app.running = Some(RunningJob {
        verb: "build".to_string(),
        selector: "target:alpha".into(),
        node_key: Some(alpha),
        rx: Some(rx),
        cancel: CancelState::default(),
        retry_signal: None,
        task_finished_event: false,
        handle: None,
    });
    assert_eq!(service_running(&mut app, 0), None);
    assert_eq!(app.status, "build target:alpha exited 0");
    let logs: String = app
        .logs
        .entries
        .iter()
        .map(|entry| entry.text.clone())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(logs.contains("run success exitCode=0 tasks=1"), "{logs}");
    assert!(!logs.contains("build target:alpha exited 0"), "{logs}");
    let terminal = draw_at(&mut app, 160, 40);
    let screen = buffer_text(&terminal);
    assert!(screen.contains("build target:alpha exited 0"), "{screen}");
}

#[test]
fn no_color_inline_links_keep_tokens() {
    let (_flags, dir, mut app) = links_app("no-color-inline-links");
    write_nested(&dir.join("dist/out"), "canary");
    write_nested(&dir.join("src/main.cpp"), "int x;\n");
    app.color = false;
    push_event(
        &mut app,
        serde_json::json!({"type":"taskStarted","timestamp":"2026-12-27T12:27:15Z","taskId":"cpp","kind":"native","ref":"target:cpp#build","verb":"build"}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskArtifact","timestamp":"2026-12-27T12:27:15Z","taskId":"cpp","artifact":{"id":"artifact:cpp/out","kind":"file","classification":"core-computed","locator":"dist/out"}}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskDiagnostic","timestamp":"2026-12-27T12:27:15Z","taskId":"cpp","diagnostic":{"code":"D","severity":"error","message":"m","detail":{"location":{"path":"src/main.cpp","line":1,"column":1}}}}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskFinished","timestamp":"2026-12-27T12:27:15Z","taskId":"cpp","status":"success","exitCode":0,"durationMs":1,"logPaths":[".polyorch/runs/r/logs/cpp.stdout.log"]}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"runFinished","timestamp":"2026-12-27T12:27:15Z","status":"success","exitCode":0,"counts":{"tasks":1},"runDir":".polyorch/runs/r","provenancePath":".polyorch/runs/r/provenance.json","diagnostics":[]}),
    );
    let terminal = draw_at(&mut app, 170, 40);
    assert!(all_cells_no_fg(&terminal));
    let text = buffer_text(&terminal);
    for token in [
        "cpp#build",
        "artifact:cpp/out",
        "src/main.cpp:1:1",
        "↗ stdout",
        "runDir",
        "provenance",
    ] {
        assert!(text.contains(token), "missing {token:?} in:\n{text}");
    }
    assert!(!text.contains('\x1b'));
    assert!(!app.log_link_hits.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn inline_links_security_reject_missing_symlink_outside() {
    let (flags, dir, mut app) = links_app("inline-security");
    let outside_dir = dir.parent().unwrap().join(format!(
        "inline-outside-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&outside_dir).unwrap();
    write_nested(&outside_dir.join("secret.txt"), "outside-secret");
    std::os::unix::fs::symlink(outside_dir.join("secret.txt"), dir.join("link-outside.txt"))
        .unwrap();
    for rel in ["missing.txt", "link-outside.txt"] {
        push_event(
            &mut app,
            serde_json::json!({"type":"taskArtifact","timestamp":"2026-12-27T12:27:15Z","taskId":"t","artifact":{"id":"artifact:t/out","kind":"file","classification":"core-computed","locator":rel}}),
        );
    }
    app.focus_pane(PaneId::Logs);
    let _ = draw_at(&mut app, 140, 40);
    for rel in ["missing.txt", "link-outside.txt"] {
        let hit = app
            .log_link_hits
            .iter()
            .find(|hit| matches!(&hit.link.target, LogLinkTarget::Artifact { rel: r } if r == rel))
            .cloned()
            .unwrap_or_else(|| panic!("missing hit for {rel}"));
        app.activate_log_link(&hit.link, &flags, 0);
        assert!(app.status.contains("link rejected"), "{}", app.status);
        assert_eq!(app.main_view, MainView::Details);
        assert!(app.edit.is_none());
        assert!(app.logs.all_links().len() == 2);
    }
    let text = buffer_text(&draw_at(&mut app, 140, 40));
    assert!(!text.contains("outside-secret"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&outside_dir);
}

#[test]
fn inline_links_after_redaction_sanitization_and_long_path_wrap() {
    let (flags, dir, mut app) = links_app("inline-redacted-wrap");
    let rel = "dist/a-very-long-artifact-path-for-inline-wrap/lib.a";
    write_nested(&dir.join(rel), "wrapped-inline-canary");
    write_nested(&dir.join("src/main.cpp"), "int a;\nint b;\n");
    push_event(
        &mut app,
        serde_json::json!({"type":"taskStarted","timestamp":"2026-12-27T12:27:15Z","taskId":"t","kind":"native","ref":"target:alpha#build","verb":"build"}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskArtifact","timestamp":"2026-12-27T12:27:15Z","taskId":"t","artifact":{"id":"artifact:alpha/lib","kind":"file","classification":"core-computed","locator":rel}}),
    );
    push_event(
        &mut app,
        serde_json::json!({"type":"taskDiagnostic","timestamp":"2026-12-27T12:27:15Z","taskId":"t","diagnostic":{"code":"D","severity":"warning","message":"token <redacted:TOKEN> \u{1b}[31m noisy","detail":{"location":{"path":"src/main.cpp","line":2,"column":1}}}}),
    );
    app.focus_pane(PaneId::Logs);
    let terminal = draw_at(&mut app, 90, 30);
    let layout = app.last_layout.clone().unwrap();
    let content = logs_content_inner(layout.inner_pane(PaneId::Logs));
    let hits = app.log_link_hits.clone();
    assert!(hits
        .iter()
        .any(|hit| hit.link.kind == LogLinkKind::Artifact));
    assert!(hits.iter().any(|hit| hit.link.kind == LogLinkKind::Code));
    for hit in &hits {
        assert!(hit.rect.x >= content.x && hit.rect.y >= content.y);
        assert!(hit.rect.x + hit.rect.width <= content.x + content.width);
        assert!(hit.rect.width <= hit.link.label.len().max(1) as u16 + 2);
    }
    let text = buffer_text(&terminal);
    assert!(text.contains("<redacted:TOKEN>"), "{text}");
    assert!(text.contains("x1b[31m"), "{text}");
    assert!(!text.contains('\x1b'));
    let code_hit = hits
        .iter()
        .find(|hit| hit.link.kind == LogLinkKind::Code)
        .unwrap()
        .clone();
    handle_mouse_at(
        &mut app,
        mouse_event(
            MouseEventKind::Down(MouseButton::Left),
            code_hit.rect.x,
            code_hit.rect.y,
        ),
        &flags,
        0,
    );
    assert_eq!(app.main_view, MainView::File("src/main.cpp".into()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn live_tasklog_high_volume_channel_backpressure_never_drops_lifecycle_or_logs() {
    let (tx, rx) = mpsc::sync_channel::<UiEvent>(2000);
    let ts = "2026-12-27T12:27:15Z";
    tx.send(UiEvent::Event(serde_json::json!({
        "type":"taskStarted","timestamp":ts,"taskId":"hv","kind":"native",
        "ref":"target:alpha#build","verb":"build"
    })))
    .unwrap();
    for i in 0..1200 {
        tx.send(UiEvent::Event(serde_json::json!({
            "type":"taskLog","timestamp":ts,"taskId":"hv","stream":"stdout",
            "text":format!("hv-line-{i}\\n")
        })))
        .unwrap();
    }
    tx.send(UiEvent::Event(serde_json::json!({
        "type":"taskFinished","timestamp":ts,"taskId":"hv","ref":"target:alpha#build",
        "verb":"build","status":"success","exitCode":0,"durationMs":1
    })))
    .unwrap();
    tx.send(UiEvent::Event(serde_json::json!({
        "type":"runFinished","timestamp":ts,"status":"success","exitCode":0,
        "counts":{"tasks":1},"runDir":".polyorch/runs/r",
        "provenancePath":".polyorch/runs/r/provenance.json","diagnostics":[
            {"code":"POLYORCH_RELEASE_NO_GIT","severity":"warning","message":"no git"}
        ]
    })))
    .unwrap();
    tx.send(UiEvent::Done {
        verb: "build".to_string(),
        selector: "target:alpha".into(),
        code: 0,
    })
    .unwrap();
    let mut app = sample_app();
    let alpha = NodeKey::new(NodeKind::Target, "alpha");
    app.running = Some(RunningJob {
        verb: "build".to_string(),
        selector: "target:alpha".into(),
        node_key: Some(alpha),
        rx: Some(rx),
        cancel: CancelState::default(),
        retry_signal: None,
        task_finished_event: false,
        handle: None,
    });
    let mut ticks = 0;
    while app.running.is_some() {
        assert_eq!(service_running(&mut app, 0), None);
        ticks += 1;
        assert!(ticks < 100, "channel did not drain");
    }
    assert!(ticks > 1, "test did not exercise multiple drain ticks");
    let texts: Vec<String> = app.logs.entries.iter().map(|e| e.text.clone()).collect();
    assert!(texts.iter().any(|t| t.contains("┌ task alpha#build start")));
    assert!(texts
        .iter()
        .any(|t| t.contains("└ task alpha#build success")));
    assert!(texts
        .iter()
        .any(|t| t.contains("run success exitCode=0 tasks=1")));
    assert!(texts.iter().any(|t| t.contains("POLYORCH_RELEASE_NO_GIT")));
    for i in 0..1200 {
        assert!(
            texts.iter().any(|t| t.contains(&format!("hv-line-{i}"))),
            "missing live log line {i}"
        );
    }
    assert!(app.logs.open_blocks.is_empty());
}

#[test]
fn live_tasklog_buffered_boundary_and_eviction_preserve_follow() {
    let mut app = sample_app();
    app.log_follow = true;
    push_event(
        &mut app,
        serde_json::json!({"type":"taskStarted","timestamp":"2026-12-27T12:27:15Z","taskId":"hv","kind":"native","ref":"target:alpha#build","verb":"build"}),
    );
    for i in 0..(MAX_LOG_LINES + 100) {
        push_event(
            &mut app,
            serde_json::json!({"type":"taskLog","timestamp":"2026-12-27T12:27:15Z","taskId":"hv","stream":"stdout","text":format!("evict-line-{i}\\n")}),
        );
    }
    assert!(app.logs.len() <= MAX_LOG_LINES);
    assert_eq!(app.logs.open_blocks.len(), 1);
    let last = app.logs.entries.back().unwrap().text.clone();
    assert!(last.contains(&format!("evict-line-{}", MAX_LOG_LINES + 99)));
    let terminal = draw_at(&mut app, 160, 40);
    let text = buffer_text(&terminal);
    assert!(text.contains(&format!("evict-line-{}", MAX_LOG_LINES + 99)));
    push_event(
        &mut app,
        serde_json::json!({"type":"taskFinished","timestamp":"2026-12-27T12:27:15Z","taskId":"hv","ref":"target:alpha#build","verb":"build","status":"success","exitCode":0,"durationMs":1}),
    );
    assert!(app.logs.open_blocks.is_empty());
    let finished = app.logs.entries.back().unwrap().text.clone();
    assert!(
        finished.contains("└ task alpha#build success"),
        "{finished}"
    );
    assert!(finished.contains("duration=1"));
}

#[test]
fn staging_cleanup_action_modal_defaults_to_cancel_on_enter() {
    let mut app = all_target_verbs_app();
    assert!(crate::tui_action::action_def("staging.clean").is_some());
    assert_eq!(app.palette_action_enabled("staging.clean"), Ok(()));
    app.confirm = Some(ConfirmKind::CleanStaging {
        entries: vec!["bindings".into(), "cpp-util".into()],
    });
    let prompt = modal_prompt(&app).unwrap();
    assert!(
        prompt.contains("bindings") && prompt.contains("cpp-util"),
        "{prompt}"
    );
    assert!(prompt.contains("Enter/N/Esc cancel"), "{prompt}");
    let flags = Flags::default();
    let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
    assert!(
        app.confirm.is_none(),
        "Enter must cancel clean-staging modal"
    );
    assert!(app.status.contains("cancelled"), "{}", app.status);
}

#[test]
fn describe_install_metadata_renders_in_tui_details() {
    let info = DescribeInfo::from_value(
        &serde_json::json!({
            "selector": "target:python_binding",
            "kind": "target",
            "id": "python_binding",
            "adapter": "python",
            "needs": [],
            "actions": [
                {
                    "id": "install",
                    "actionId": "target.install",
                    "enabled": true,
                    "reason": null,
                    "prerequisites": ["pack"],
                    "prefix": "dist/install/bindings/python_binding",
                    "installMode": "custom",
                    "destructiveReset": true
                }
            ]
        }),
        "target:python_binding",
    );
    assert_eq!(
        info.install_prefix.as_deref(),
        Some("dist/install/bindings/python_binding")
    );
    assert_eq!(info.install_mode.as_deref(), Some("custom"));
    assert!(info.destructive_reset);
    let mut app = all_target_verbs_app();
    let key = NodeKey::new(NodeKind::Target, "python_binding");
    app.details.insert(key.clone(), Ok(info));
    let lines = detail_lines_for_node(&key, app.details.get(&key), &app.model);
    assert!(
        lines.contains(&"install prefix: dist/install/bindings/python_binding".to_string()),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.contains("install mode: custom")),
        "{lines:?}"
    );
}

#[test]
fn parallel_status_and_details_render() {
    let flags = workspace_flags("parallel-status", "");
    let app = App::from_queries(
        &flags,
        &list_json(&["alpha", "beta"], &[]),
        Ok(sample_graph()),
    );
    assert!(
        app.parallel_status.starts_with("parallel:"),
        "{}",
        app.parallel_status
    );
    let lines = app.detail_lines();
    assert!(
        lines.iter().any(|line| line.starts_with("parallel:")),
        "{lines:?}"
    );
    let mut app = app;
    let terminal = draw_at(&mut app, 100, 30);
    let text = buffer_text(&terminal);
    assert!(text.contains("P:") || text.contains("parallel:"), "{text}");
    let mut app = all_target_verbs_app();
    let terminal = draw_at(&mut app, 40, 20);
    let text = buffer_text(&terminal);
    assert!(text.contains("P:") || text.contains("parallel:"), "{text}");
}

#[test]
fn parallel_settings_modal_cancel_reset_errors_and_worker_args() {
    let flags = workspace_flags("parallel-modal", "");
    let manifest = flags.manifest.clone().unwrap();
    let before = std::fs::read(&manifest).unwrap();
    let mut app = App::from_queries(
        &flags,
        &list_json(&["alpha", "beta"], &[]),
        Ok(sample_graph()),
    );
    app.disabled = None;
    let _ = app.dispatch_action("parallel.settings", &flags, 0);
    assert!(app.parallel_modal);
    assert!(modal_prompt(&app).unwrap().contains("parallel settings"));

    // Esc cancels without changing override or config bytes.
    let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);
    assert!(!app.parallel_modal);
    assert!(app.parallel_override.is_none());
    assert_eq!(std::fs::read(&manifest).unwrap(), before);

    // Invalid value stays in modal with an error.
    let _ = app.dispatch_action("parallel.settings", &flags, 0);
    type_text(&mut app, &flags, "x");
    let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
    assert!(app.parallel_modal, "invalid input closed modal");
    assert!(app.modal_error.is_some());
    let _ = handle_key(&mut app, key(KeyCode::Esc), &flags, 0);

    // Valid session override: jobs=4, workers=2; worker args carry the flags.
    let _ = app.dispatch_action("parallel.settings", &flags, 0);
    let ctrl_u = KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL);
    let _ = handle_key(&mut app, ctrl_u, &flags, 0);
    type_text(&mut app, &flags, "4");
    let _ = handle_key(
        &mut app,
        key_event(KeyCode::Tab, KeyModifiers::NONE),
        &flags,
        0,
    );
    let _ = handle_key(&mut app, ctrl_u, &flags, 0);
    type_text(&mut app, &flags, "2");
    let _ = handle_key(&mut app, key(KeyCode::Enter), &flags, 0);
    assert!(!app.parallel_modal, "valid input did not close modal");
    assert_eq!(
        app.parallel_override,
        Some((
            polyorch_config::ParallelSetting::Fixed(4),
            polyorch_config::ParallelSetting::Fixed(2)
        ))
    );
    assert!(
        app.parallel_status.contains("4 jobs / 2 workers"),
        "{}",
        app.parallel_status
    );
    assert!(
        app.parallel_status.contains("session"),
        "{}",
        app.parallel_status
    );
    assert_eq!(std::fs::read(&manifest).unwrap(), before);
    let effective = app.effective_flags(&flags);
    assert_eq!(
        effective.jobs,
        Some(polyorch_config::ParallelSetting::Fixed(4))
    );
    assert_eq!(
        effective.workers,
        Some(polyorch_config::ParallelSetting::Fixed(2))
    );
    let request = crate::tui_exec::TuiExecRequest {
        verb: "build".into(),
        selector: "target:alpha".into(),
        device: None,
        confirm: false,
    };
    let args = crate::tui_exec::child_args(&request, &effective).unwrap();
    assert!(args.windows(2).any(|w| w == ["--jobs", "4"]), "{args:?}");
    assert!(args.windows(2).any(|w| w == ["--workers", "2"]), "{args:?}");

    // Session override resets to inherited via Ctrl-R; config stays untouched.
    let _ = app.dispatch_action("parallel.settings", &flags, 0);
    let ctrl_r = KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL);
    let _ = handle_key(&mut app, ctrl_r, &flags, 0);
    assert!(app.parallel_override.is_none());
    assert!(!app.parallel_modal);
    assert_eq!(std::fs::read(&manifest).unwrap(), before);
}

fn device_manifest_text(devices: &str, bindings: &str) -> String {
    format!(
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
{devices}
{bindings}
"#
    )
}

fn device_flags(tag: &str, devices: &str, bindings: &str) -> Flags {
    let flags = workspace_flags(tag, "");
    let manifest = std::path::PathBuf::from(flags.manifest.clone().unwrap());
    std::fs::write(&manifest, device_manifest_text(devices, bindings)).unwrap();
    flags
}

fn device_manifest_path(flags: &Flags) -> std::path::PathBuf {
    std::path::PathBuf::from(flags.manifest.clone().unwrap())
}

#[test]
fn device_section_details_session_override_lifecycle_and_plain() {
    let devices = r#"
[devices.pixel_avd]
provider = "android"
kind = "emulator"
selector = { avd = "Pixel_8_API_35" }

[devices.tablet_avd]
provider = "android"
kind = "emulator"
selector = { avd = "Tablet_API_35" }

[devices.iphone_sim]
provider = "ios"
kind = "simulator"
selector = { match = { name = "iPhone 15", runtime = "iOS-17" } }
"#;
    let bindings = r#"
[targets.alpha.device]
artifact = { kind = "apk", verb = "build", ref = "artifact:alpha/app.apk" }
app_id = "com.example.app"
activity = ".MainActivity"

[targets.beta.device]
artifact = { kind = "app", verb = "build", ref = "artifact:beta/App.app" }
app_id = "com.example.ios"
"#;
    let flags = device_flags("device-ui", devices, bindings);
    let manifest = device_manifest_path(&flags);
    let before = std::fs::read(&manifest).unwrap();
    let mut app = App::from_queries(
        &flags,
        &list_json(&["alpha", "beta"], &[]),
        Ok(sample_graph()),
    );
    assert_eq!(
        app.model.device_ids,
        vec!["iphone_sim", "pixel_avd", "tablet_avd"]
    );
    let text = buffer_text(&draw_at(&mut app, 100, 30));
    assert!(text.contains("Devices (3)"), "{text}");
    assert!(text.contains("pixel_avd"), "{text}");
    assert!(text.contains("device:(not selected)"), "{text}");
    assert!(text.contains("device:(not selected)"), "{text}");
    let details = app.detail_lines().join("\n");
    assert!(details.contains("Device"), "{details}");
    assert!(details.contains("device    (not selected)"), "{details}");
    assert!(details.contains("app_id    com.example.app"), "{details}");
    assert!(
        details.contains("artifact  apk: artifact:alpha/app.apk"),
        "{details}"
    );
    assert_eq!(app.palette_action_enabled("device.run"), Ok(()));
    assert_eq!(app.palette_action_enabled("device.change"), Ok(()));

    // Selecting a profile updates only that target and never writes config.
    let alpha = NodeKey::new(NodeKind::Target, "alpha");
    app.selection = Selection::Node(alpha.clone());
    app.session_devices
        .insert("alpha".to_string(), "pixel_avd".to_string());
    let text = buffer_text(&draw_at(&mut app, 100, 30));
    assert!(text.contains("device:pixel_avd (session)"), "{text}");
    let details = app.detail_lines().join("\n");
    assert!(
        details.contains("device    pixel_avd (session)"),
        "{details}"
    );
    assert_eq!(std::fs::read(&manifest).unwrap(), before);

    // Target isolation: beta keeps its own default/none.
    assert_eq!(app.effective_device_for_target("beta"), None);
    assert_eq!(
        app.effective_device_for_target("alpha"),
        Some(("pixel_avd".to_string(), true))
    );

    // Default change never overrides a live session selection.
    let defaulted = device_manifest_text(
        devices,
        &bindings.replace(
            "[targets.alpha.device]\nartifact",
            "[targets.alpha.device]\ndevice = \"pixel_avd\"\nartifact",
        ),
    );
    std::fs::write(&manifest, &defaulted).unwrap();
    app.refresh_from_queries(
        Ok(list_json(&["alpha", "beta"], &[])),
        Ok(sample_graph()),
        &flags,
    );
    assert_eq!(
        app.effective_device_for_target("alpha"),
        Some(("pixel_avd".to_string(), true))
    );
    app.session_devices
        .insert("alpha".to_string(), "tablet_avd".to_string());
    app.refresh_from_queries(
        Ok(list_json(&["alpha", "beta"], &[])),
        Ok(sample_graph()),
        &flags,
    );
    assert_eq!(
        app.effective_device_for_target("alpha"),
        Some(("tablet_avd".to_string(), true))
    );

    // A profile edit making the live session override incompatible retains it
    // (disabled with reason) instead of silently switching devices.
    let incompatible = device_manifest_text(
        devices,
        &bindings.replace(
            r#"artifact = { kind = "apk", verb = "build", ref = "artifact:alpha/app.apk" }"#,
            r#"artifact = { kind = "app", verb = "build", ref = "artifact:alpha/app.app" }"#,
        ),
    );
    std::fs::write(&manifest, incompatible).unwrap();
    app.refresh_from_queries(
        Ok(list_json(&["alpha", "beta"], &[])),
        Ok(sample_graph()),
        &flags,
    );
    assert_eq!(
        app.effective_device_for_target("alpha"),
        Some(("tablet_avd".to_string(), true))
    );
    assert_eq!(
        app.palette_action_enabled("device.run"),
        Err("artifact mismatch".to_string())
    );
    let details = app.detail_lines().join("\n");
    assert!(
        details.contains("(disabled: artifact mismatch)"),
        "{details}"
    );

    // Removing a profile clears its stale session override.
    let without_tablet = device_manifest_text(
        devices.replace(
            "[devices.tablet_avd]\nprovider = \"android\"\nkind = \"emulator\"\nselector = { avd = \"Tablet_API_35\" }\n",
            "",
        )
        .as_str(),
        &bindings.replace(
            "[targets.alpha.device]\nartifact",
            "[targets.alpha.device]\ndevice = \"pixel_avd\"\nartifact",
        ),
    );
    std::fs::write(&manifest, without_tablet).unwrap();
    app.refresh_from_queries(
        Ok(list_json(&["alpha", "beta"], &[])),
        Ok(sample_graph()),
        &flags,
    );
    assert!(!app.session_devices.contains_key("alpha"));
    assert_eq!(
        app.effective_device_for_target("alpha"),
        Some(("pixel_avd".to_string(), false))
    );

    // --plain hides the Devices section.
    let plain_flags = Flags {
        plain: true,
        ..flags.clone()
    };
    let plain = App::from_queries(
        &plain_flags,
        &list_json(&["alpha", "beta"], &[]),
        Ok(sample_graph()),
    );
    let plain_text = buffer_text(&draw_at(&mut { plain }, 100, 30));
    assert!(!plain_text.contains("Devices ("), "{plain_text}");
}

#[test]
fn device_chooser_filters_static_compat_and_skips_disabled() {
    let devices = r#"
[devices.pixel_avd]
provider = "android"
kind = "emulator"
selector = { avd = "Pixel_8_API_35" }

[devices.tablet_avd]
provider = "android"
kind = "emulator"
selector = { avd = "Tablet_API_35" }

[devices.iphone_sim]
provider = "ios"
kind = "simulator"
selector = { match = { name = "iPhone 15", runtime = "iOS-17" } }
"#;
    let bindings = r#"
[targets.alpha.device]
artifact = { kind = "apk", verb = "build", ref = "artifact:alpha/app.apk" }
app_id = "com.example.app"

[targets.beta.device]
artifact = { kind = "app", verb = "build", ref = "artifact:beta/App.app" }
app_id = "com.example.ios"
"#;
    let flags = device_flags("device-chooser", devices, bindings);
    let mut app = App::from_queries(
        &flags,
        &list_json(&["alpha", "beta"], &[]),
        Ok(sample_graph()),
    );
    app.selection = Selection::Node(NodeKey::new(NodeKind::Target, "alpha"));
    app.open_device_chooser("alpha", None, &flags);
    let rows = app.device_chooser_rows();
    assert_eq!(
        rows,
        vec![
            (
                "iphone_sim".to_string(),
                Some("artifact mismatch".to_string())
            ),
            ("pixel_avd".to_string(), None),
            ("tablet_avd".to_string(), None),
        ]
    );
    assert_eq!(app.device_chooser.as_ref().unwrap().selected, 1);
    app.move_device_chooser(1);
    assert_eq!(app.device_chooser.as_ref().unwrap().selected, 2);
    app.move_device_chooser(1);
    assert_eq!(app.device_chooser.as_ref().unwrap().selected, 1);
    app.move_device_chooser(-1);
    assert_eq!(app.device_chooser.as_ref().unwrap().selected, 2);

    let iphone_reason = app.device_static_disabled_reason("beta", "iphone_sim");
    if polyorch_core::platform::host_platform_id().starts_with("macos") {
        assert_eq!(iphone_reason, None);
    } else {
        assert_eq!(iphone_reason.as_deref(), Some("unsupported host"));
    }

    let text = buffer_text(&draw_at(&mut app, 100, 30));
    assert!(text.contains("Select device for alpha"), "{text}");
    assert!(
        text.contains("iphone_sim") && text.contains("(disabled: artifact mismatch)"),
        "{text}"
    );
    assert!(text.contains("[Refresh devices F5]"), "{text}");

    // Accept moves selection to the session override only.
    app.device_chooser.as_mut().unwrap().selected = 2;
    let outcome = app.accept_device_chooser(&flags, 0);
    assert_eq!(outcome, KeyOutcome::Continue);
    assert!(app.device_chooser.is_none());
    assert_eq!(
        app.effective_device_for_target("alpha"),
        Some(("tablet_avd".to_string(), true))
    );
    assert!(app.status.contains("(session)"), "{}", app.status);

    // Frozen disables all device actions.
    let frozen_flags = Flags {
        frozen: true,
        ..flags.clone()
    };
    let frozen = App::from_queries(
        &frozen_flags,
        &list_json(&["alpha", "beta"], &[]),
        Ok(sample_graph()),
    );
    assert_eq!(
        frozen.palette_action_enabled("device.run"),
        Err("frozen".to_string())
    );
    assert_eq!(
        frozen.palette_action_enabled("device.refresh"),
        Err("frozen".to_string())
    );
    let mut frozen = frozen;
    frozen.set_selection(
        Selection::Node(NodeKey::new(NodeKind::Target, "alpha")),
        &frozen_flags,
    );
    let details = frozen.detail_lines().join("\n");
    assert!(details.contains("(disabled: frozen)"), "{details}");
    frozen.open_palette();
    frozen.palette_query = "Run on device".to_string();
    let frozen_text = buffer_text(&draw_at(&mut frozen, 100, 30));
    assert!(frozen_text.contains("(disabled: frozen)"), "{frozen_text}");
}

#[test]
fn device_confirm_revalidates_and_cancels_without_spawning() {
    let devices = r#"
[devices.pixel_avd]
provider = "android"
kind = "emulator"
selector = { avd = "Pixel_8_API_35" }
"#;
    let bindings = r#"
[targets.alpha.device]
device = "pixel_avd"
artifact = { kind = "apk", verb = "build", ref = "artifact:alpha/app.apk" }
app_id = "com.example.app"
"#;
    let flags = device_flags("device-confirm", devices, bindings);
    let manifest = device_manifest_path(&flags);
    let mut app = App::from_queries(
        &flags,
        &list_json(&["alpha", "beta"], &[]),
        Ok(sample_graph()),
    );
    app.selection = Selection::Node(NodeKey::new(NodeKind::Device, "pixel_avd"));
    let _ = app.dispatch_action("device.stop", &flags, 0);
    let prompt = modal_prompt(&app).unwrap_or_default();
    assert!(prompt.contains("Confirm device stop"), "{prompt}");
    assert!(prompt.contains("Y/Enter confirm"), "{prompt}");
    assert!(app.running.is_none());
    // Cancel spawns nothing.
    let _ = handle_key(
        &mut app,
        key_event(KeyCode::Char('n'), KeyModifiers::NONE),
        &flags,
        0,
    );
    assert!(app.confirm.is_none());
    assert!(
        app.status.contains("device action cancelled"),
        "{}",
        app.status
    );
    assert!(app.running.is_none());

    // Config change between prompt and confirm invalidates the action.
    let _ = app.dispatch_action("device.stop", &flags, 0);
    assert!(app.confirm.is_some());
    std::fs::write(&manifest, device_manifest_text("", "")).unwrap();
    let _ = app.confirm_accept(&flags, 0);
    assert!(app.confirm.is_none());
    assert!(app.running.is_none());
    assert!(
        app.status.contains("device confirmation invalidated"),
        "{}",
        app.status
    );

    // Target-scoped uninstall also requires confirmation.
    std::fs::write(&manifest, device_manifest_text(devices, bindings)).unwrap();
    app.refresh_from_queries(
        Ok(list_json(&["alpha", "beta"], &[])),
        Ok(sample_graph()),
        &flags,
    );
    app.selection = Selection::Node(NodeKey::new(NodeKind::Target, "alpha"));
    app.details.insert(
        NodeKey::new(NodeKind::Target, "alpha"),
        Ok(DescribeInfo::from_value(
            &serde_json::json!({"selector":"target:alpha","kind":"target","id":"alpha","adapter":"process","verbs":["build"],"needs":[]}),
            "target:alpha",
        )),
    );
    app.capabilities.insert(
        NodeKey::new(NodeKind::Target, "alpha"),
        crate::tui_action::TargetCapability::known(vec!["build".to_string()]),
    );
    let _ = app.dispatch_action("device.uninstall", &flags, 0);
    let prompt = modal_prompt(&app).unwrap_or_default();
    assert!(prompt.contains("Confirm device uninstall"), "{prompt}");
    assert!(prompt.contains("com.example.app"), "{prompt}");
    assert!(app.running.is_none());
    let plan = app
        .revalidate_device_confirm("device.uninstall", Some("alpha"), "pixel_avd", &flags)
        .expect("valid target-scoped confirm revalidation");
    assert_eq!(plan.verb, "device-uninstall");
    assert_eq!(plan.selector, "target:alpha");
    assert_eq!(plan.device.as_deref(), Some("pixel_avd"));
    assert!(plan.confirm);
    let _ = app.confirm_cancel();
    std::fs::write(&manifest, device_manifest_text(devices, "")).unwrap();
    assert_eq!(
        app.revalidate_device_confirm("device.uninstall", Some("alpha"), "pixel_avd", &flags)
            .unwrap_err(),
        "device binding removed"
    );
}
