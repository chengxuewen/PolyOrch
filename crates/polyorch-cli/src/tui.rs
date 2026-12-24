//! Thin line-oriented TUI over the stable JSON query contracts and CLI
//! execution engine. Read-only views never launch native tools.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufRead, Write};

use polyorch_core::diag::PolyError;
use serde_json::Value;

use crate::{query_data, Flags};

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

/// Escape terminal control characters in every user-visible string field.
pub(crate) fn sanitize_terminal_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\r' => out.push_str("\\r"),
            '\x1b' => out.push_str("\\x1b"),
            '\t' => out.push('\t'),
            c if (c as u32) < 0x20 || c == '\x7f' => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c if ('\u{80}'..='\u{9f}').contains(&c)
                || c == '\u{00ad}'
                || c == '\u{061c}'
                || c == '\u{180e}'
                || ('\u{200b}'..='\u{200f}').contains(&c)
                || c == '\u{2028}'
                || c == '\u{2029}'
                || ('\u{202a}'..='\u{202e}').contains(&c)
                || c == '\u{2060}'
                || ('\u{2066}'..='\u{2069}').contains(&c)
                || ('\u{fe00}'..='\u{fe0f}').contains(&c)
                || c == '\u{feff}'
                || ('\u{fff9}'..='\u{fffb}').contains(&c)
                || c == '\u{e0001}'
                || ('\u{e0020}'..='\u{e007f}').contains(&c)
                || ('\u{e0100}'..='\u{e01ef}').contains(&c) =>
            {
                out.push_str(&format!("\\u{{{:04X}}}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

fn clean(text: &str) -> String {
    sanitize_terminal_text(text)
}

fn item_id(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Object(map) => map.get("id").and_then(Value::as_str).map(str::to_string),
        _ => None,
    }
}

fn collect_ids(value: Option<&Value>) -> Vec<String> {
    let mut ids: Vec<String> = value
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(item_id).collect())
        .unwrap_or_default();
    ids.sort();
    ids.dedup();
    ids
}

fn join_raw(ids: &[String]) -> String {
    ids.iter()
        .map(|id| clean(id))
        .collect::<Vec<_>>()
        .join(", ")
}

fn join_strings(value: &Value, pointer: &str) -> String {
    let ids = collect_ids(value.pointer(pointer));
    join_raw(&ids)
}

fn join_or_dash(ids: &[String]) -> String {
    if ids.is_empty() {
        "-".to_string()
    } else {
        join_raw(ids)
    }
}

fn render_array_or_dash(data: &Value, key: &str) -> String {
    let mut ids = collect_ids(data.get(key));
    ids.sort();
    ids.dedup();
    join_or_dash(&ids)
}

fn resolve_target_need(raw: &str) -> Option<String> {
    let rest = raw.strip_prefix("target:")?;
    let id = rest.split('#').next().unwrap_or(rest);
    if id.is_empty() {
        None
    } else {
        Some(id.to_string())
    }
}

fn parse_target_graph(graph: &Value) -> Option<BTreeMap<String, Vec<String>>> {
    let nodes = graph.get("nodes")?.as_array()?;
    let mut needs_map = BTreeMap::new();
    for node in nodes {
        let obj = node.as_object()?;
        if let Some(kind) = obj.get("kind").and_then(Value::as_str) {
            if kind != "target" {
                continue;
            }
        }
        let id = obj.get("id")?.as_str()?.to_string();
        let needs_values = obj.get("needs")?.as_array()?;
        let mut needs = Vec::new();
        for need in needs_values {
            needs.push(need.as_str()?.to_string());
        }
        needs_map.insert(id, needs);
    }
    Some(needs_map)
}

fn render_flat_tree(
    target_ids: &[String],
    needs_map: Option<&BTreeMap<String, Vec<String>>>,
    adapters: &BTreeMap<String, String>,
) -> Vec<String> {
    let mut lines = Vec::new();
    for id in target_ids {
        let needs = needs_map
            .and_then(|map| map.get(id))
            .map(|items| {
                let mut sorted = items.clone();
                sorted.sort();
                sorted.dedup();
                sorted
            })
            .unwrap_or_default();
        let adapter = adapters
            .get(id)
            .map(|value| clean(value))
            .unwrap_or_else(|| "?".to_string());
        lines.push(format!(
            "{} [{}] needs={}",
            clean(id),
            adapter,
            join_or_dash(&needs)
        ));
    }
    lines
}

/// Render a dependency tree where a target with no resolvable target needs is a
/// root and its dependents are children.
pub(crate) fn render_target_tree(
    targets: &Value,
    graph: &Value,
    adapters: &BTreeMap<String, String>,
) -> String {
    let target_ids = collect_ids(Some(targets));
    let mut lines = vec![format!("Targets ({})", target_ids.len())];
    if target_ids.is_empty() {
        return lines.join("\n");
    }
    let target_set: BTreeSet<String> = target_ids.iter().cloned().collect();
    let needs_map = parse_target_graph(graph);
    let malformed = needs_map
        .as_ref()
        .map(|map| target_ids.iter().any(|id| !map.contains_key(id)))
        .unwrap_or(true);
    if malformed {
        lines.extend(render_flat_tree(&target_ids, needs_map.as_ref(), adapters));
        return lines.join("\n");
    }
    let needs_map = needs_map.unwrap();

    let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut parent: BTreeMap<String, String> = BTreeMap::new();
    for id in &target_ids {
        let mut deps: Vec<String> = needs_map
            .get(id)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|raw| resolve_target_need(raw))
                    .filter(|dep| target_set.contains(dep))
                    .collect()
            })
            .unwrap_or_default();
        deps.sort();
        deps.dedup();
        if deps.iter().any(|dep| dep == id) {
            lines.extend(render_flat_tree(&target_ids, Some(&needs_map), adapters));
            return lines.join("\n");
        }
        if let Some(dep) = deps.into_iter().find(|dep| dep != id) {
            parent.insert(id.clone(), dep.clone());
            children.entry(dep).or_default().push(id.clone());
        }
    }
    for vals in children.values_mut() {
        vals.sort();
        vals.dedup();
    }
    let roots: Vec<String> = target_ids
        .iter()
        .filter(|id| !parent.contains_key(*id))
        .cloned()
        .collect();

    // A node left unvisited from the roots is in a cycle; fall back flat.
    let mut visited = BTreeSet::new();
    #[allow(clippy::too_many_arguments)]
    fn visit(
        id: &str,
        prefix: &str,
        is_root: bool,
        is_last: bool,
        lines: &mut Vec<String>,
        children: &BTreeMap<String, Vec<String>>,
        needs_map: &BTreeMap<String, Vec<String>>,
        adapters: &BTreeMap<String, String>,
        visited: &mut BTreeSet<String>,
    ) {
        if !visited.insert(id.to_string()) {
            return;
        }
        let branch = if is_root {
            String::new()
        } else {
            format!("{}{}", prefix, if is_last { "└─ " } else { "├─ " })
        };
        let mut needs = needs_map.get(id).cloned().unwrap_or_default();
        needs.sort();
        needs.dedup();
        let adapter = adapters
            .get(id)
            .map(|value| clean(value))
            .unwrap_or_else(|| "?".to_string());
        lines.push(format!(
            "{}{} [{}] needs={}",
            branch,
            clean(id),
            adapter,
            join_or_dash(&needs)
        ));
        let next_prefix = if is_root {
            String::new()
        } else {
            format!("{}{}", prefix, if is_last { "   " } else { "│  " })
        };
        if let Some(kids) = children.get(id) {
            for (index, child) in kids.iter().enumerate() {
                let child_last = index + 1 == kids.len();
                visit(
                    child,
                    &next_prefix,
                    false,
                    child_last,
                    lines,
                    children,
                    needs_map,
                    adapters,
                    visited,
                );
            }
        }
    }
    for root in &roots {
        visit(
            root,
            "",
            true,
            true,
            &mut lines,
            &children,
            &needs_map,
            adapters,
            &mut visited,
        );
    }
    if visited.len() != target_ids.len() {
        let mut flat = vec![format!("Targets ({})", target_ids.len())];
        flat.extend(render_flat_tree(&target_ids, Some(&needs_map), adapters));
        return flat.join("\n");
    }
    lines.join("\n")
}

pub(crate) fn render_query(cmd: &str, data: &Value) -> String {
    match cmd {
        "schema" => {
            let versions = &data["versionTable"];
            format!(
                "schema config={} lock={} machine={} provenance={} protocol={} cli={} quickjs={}",
                versions["configSchema"],
                versions["lockSchema"],
                versions["machineSchema"],
                versions["provenanceSchema"],
                versions["externalProtocol"].as_str().unwrap_or("?"),
                versions["cli"].as_str().unwrap_or("?"),
                versions["quickjs"].as_str().unwrap_or("?"),
            )
        }
        "list" => {
            let targets = collect_ids(data.get("targets"));
            let tasks = collect_ids(data.get("tasks"));
            let envs = collect_ids(data.get("envs"));
            let deps = collect_ids(data.get("deps"));
            let exec = collect_ids(data.get("exec"));
            format!(
                "targets ({}): {}\ntasks ({}): {}\nenvs ({}): {}\ndeps ({}): {}\nexec ({}): {}",
                targets.len(),
                join_or_dash(&targets),
                tasks.len(),
                join_or_dash(&tasks),
                envs.len(),
                join_or_dash(&envs),
                deps.len(),
                join_or_dash(&deps),
                exec.len(),
                join_or_dash(&exec)
            )
        }
        "graph" => {
            let nodes = join_strings(data, "/nodes");
            let edges = data["edges"]
                .as_array()
                .map(|items| items.len())
                .unwrap_or(0);
            format!(
                "graph nodes={} edges={}\n{}",
                collect_ids(data.get("nodes")).len(),
                edges,
                nodes
            )
        }
        "plan" => format!(
            "plan selector={} steps={}\n{}",
            clean(data["selector"].as_str().unwrap_or("?")),
            data["steps"].as_array().map(|s| s.len()).unwrap_or(0),
            join_strings(data, "/steps")
        ),
        "describe" => {
            let defaulted: Vec<&str> = data
                .get("defaulted")
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let mark_default = |field: &str, value: String| -> String {
                if defaulted.contains(&field) && value != "-" {
                    format!("{value} (default)")
                } else {
                    value
                }
            };
            format!(
                "describe selector={} kind={} id={} adapter={} verbs={} needs={} platforms={} platformSet={} env={} exec={} deps={}",
                clean(data["selector"].as_str().unwrap_or("?")),
                clean(data["kind"].as_str().unwrap_or("?")),
                clean(data["id"].as_str().unwrap_or("?")),
                clean(data["adapter"].as_str().unwrap_or("-")),
                render_array_or_dash(data, "verbs"),
                render_array_or_dash(data, "needs"),
                mark_default("platforms", render_array_or_dash(data, "platforms")),
                mark_default(
                    "platformSet",
                    data.get("platformSet")
                        .and_then(Value::as_str)
                        .filter(|value| !value.is_empty())
                        .map(clean)
                        .unwrap_or_else(|| "-".to_string()),
                ),
                mark_default(
                    "env",
                    data.get("env")
                        .and_then(Value::as_str)
                        .filter(|value| !value.is_empty())
                        .map(clean)
                        .unwrap_or_else(|| "-".to_string()),
                ),
                mark_default(
                    "exec",
                    data.get("exec")
                        .and_then(Value::as_str)
                        .filter(|value| !value.is_empty())
                        .map(clean)
                        .unwrap_or_else(|| "-".to_string()),
                ),
                mark_default(
                    "deps",
                    data.get("deps")
                        .and_then(Value::as_str)
                        .filter(|value| !value.is_empty())
                        .map(clean)
                        .unwrap_or_else(|| "-".to_string()),
                ),
            )
        }
        "doctor" => {
            let checks = data["checks"].as_array().cloned().unwrap_or_default();
            let mut lines = vec![format!("doctor checks={}", checks.len())];
            for check in checks {
                lines.push(format!(
                    "  {}: {}",
                    clean(check["name"].as_str().unwrap_or("?")),
                    clean(check["status"].as_str().unwrap_or("?"))
                ));
            }
            lines.join("\n")
        }
        "artifacts" => format!("artifacts: {}", join_strings(data, "/artifacts")),
        "explain" => format!(
            "explain selector={} dependencies={}",
            clean(data["selector"].as_str().unwrap_or("?")),
            join_strings(data, "/dependencies")
        ),
        "dependents" => format!(
            "dependents selector={} dependents={}",
            clean(data["selector"].as_str().unwrap_or("?")),
            join_strings(data, "/dependents")
        ),
        _ => format!("{}: {}", clean(cmd), clean(&data.to_string())),
    }
}

pub(crate) fn render_error(cmd: &str, error: &PolyError) -> String {
    format!(
        "error {}: {}: {}",
        clean(cmd),
        clean(error.code()),
        clean(&error.diagnostic.message)
    )
}

fn execution_status(disabled: Option<&str>) -> String {
    match disabled {
        Some(reason) => format!("execution: disabled ({})", clean(reason)),
        None => "execution: enabled".to_string(),
    }
}

pub(crate) fn render_help(disabled: Option<&str>) -> String {
    [
        format!(
            "read-only commands: {}; plan/describe/explain/dependents take one selector",
            READ_ONLY_COMMANDS.join(", ")
        ),
        "execution commands: build|test|pack|clean <target-selector>; run <target-or-task-selector>"
            .to_string(),
        execution_status(disabled),
        "quit exits".to_string(),
    ]
    .join("\n")
}

fn render_dashboard_with_disabled(flags: &Flags, disabled: Option<&str>) -> String {
    let mut lines = vec![
        "PolyOrch TUI (thin frontend)".to_string(),
        execution_status(disabled),
    ];
    match query_data("schema", None, flags) {
        Ok(data) => lines.push(render_query("schema", &data)),
        Err(error) => lines.push(render_error("schema", &error)),
    }
    match query_data("list", None, flags) {
        Ok(data) => {
            let targets = collect_ids(data.get("targets"));
            let tasks = collect_ids(data.get("tasks"));
            let envs = collect_ids(data.get("envs"));
            lines.push(format!(
                "targets: {}  tasks: {}  envs: {}",
                targets.len(),
                tasks.len(),
                envs.len()
            ));
            let graph = match query_data("graph", None, flags) {
                Ok(data) => data,
                Err(error) => {
                    lines.push(render_error("graph", &error));
                    Value::Null
                }
            };
            let mut adapters = BTreeMap::new();
            for id in &targets {
                let selector = format!("target:{id}");
                if let Ok(described) = query_data("describe", Some(&selector), flags) {
                    if let Some(adapter) = described["adapter"].as_str() {
                        adapters.insert(id.clone(), adapter.to_string());
                    }
                }
            }
            let tree = render_target_tree(&data["targets"], &graph, &adapters);
            lines.extend(tree.split('\n').map(str::to_string));
        }
        Err(error) => lines.push(render_error("list", &error)),
    }
    lines.push(format!(
        "commands: {} | build|test|pack|clean <target-selector> | run <target-or-task-selector> | help | quit",
        READ_ONLY_COMMANDS.join(" ")
    ));
    lines.join("\n")
}

pub(crate) fn serve(flags: &Flags) -> i32 {
    let mut safe_flags = flags.clone();
    safe_flags.no_subprocess_probes = true;
    let flags = &safe_flags;
    let disabled = crate::tui_exec::disabled_reason(flags);
    if !flags.plain && disabled.is_none() {
        return crate::tui_fullscreen::run(flags);
    }
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    if writeln!(
        stdout,
        "{}",
        render_dashboard_with_disabled(flags, disabled)
    )
    .is_err()
        || stdout.flush().is_err()
    {
        return 1;
    }
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(line) => line,
            Err(_) => return 1,
        };
        match crate::tui_exec::classify_line(&line, flags, disabled) {
            crate::tui_exec::TuiAction::None => {}
            crate::tui_exec::TuiAction::Quit => {
                if writeln!(stdout, "bye").is_err() || stdout.flush().is_err() {
                    return 1;
                }
                break;
            }
            crate::tui_exec::TuiAction::Print(output) => {
                if writeln!(stdout, "{output}").is_err() || stdout.flush().is_err() {
                    return 1;
                }
            }
            crate::tui_exec::TuiAction::Exec(request) => {
                let _code = crate::tui_exec::run(flags, &request, &mut stdout);
                if stdout.flush().is_err() {
                    return 1;
                }
            }
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn adapters(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn target_needs_graph(entries: &[(&str, &[&str])]) -> Value {
        json!({
            "nodes": entries.iter().map(|(id, needs)| json!({
                "id": id, "kind": "target", "needs": needs
            })).collect::<Vec<_>>()
        })
    }

    #[test]
    fn terminal_sanitizer_escapes_format_and_bidi_controls_exactly() {
        let input = "a\u{061c}b\u{200b}c\u{200f}d\u{2028}e\u{2029}f\u{feff}g\u{e0001}h\u{e007f}i";
        let escaped = sanitize_terminal_text(input);
        for expected in [
            "\\u{061C}",
            "\\u{200B}",
            "\\u{200F}",
            "\\u{2028}",
            "\\u{2029}",
            "\\u{FEFF}",
            "\\u{E0001}",
            "\\u{E007F}",
        ] {
            assert!(
                escaped.contains(expected),
                "missing {expected:?} in {escaped:?}"
            );
        }
        assert_eq!(sanitize_terminal_text("x\ty"), "x\ty");
        assert_eq!(sanitize_terminal_text("a\r\x1b"), "a\\r\\x1b");
    }

    #[test]
    fn sanitize_escapes_extended_invisible_format_chars() {
        let input = "a\u{00ad}b\u{180e}c\u{2060}d\u{fff9}e\u{fffa}f\u{fffb}g\u{fe00}h\u{fe0f}i\u{e0100}j\u{e01ef}k\x1b\u{009b}\u{202e}\u{2066}\u{feff}\u{e0001}\u{e007f}";
        let escaped = sanitize_terminal_text(input);
        for expected in [
            "\\u{00AD}",
            "\\u{180E}",
            "\\u{2060}",
            "\\u{FFF9}",
            "\\u{FFFA}",
            "\\u{FFFB}",
            "\\u{FE00}",
            "\\u{FE0F}",
            "\\u{E0100}",
            "\\u{E01EF}",
            "\\x1b",
            "\\u{009B}",
            "\\u{202E}",
            "\\u{2066}",
            "\\u{FEFF}",
            "\\u{E0001}",
            "\\u{E007F}",
        ] {
            assert!(
                escaped.contains(expected),
                "missing {expected:?} in {escaped:?}"
            );
        }
        assert_eq!(sanitize_terminal_text("x\ty"), "x\ty");
        assert_eq!(sanitize_terminal_text("ok"), "ok");
    }

    #[test]
    fn renders_stable_contract_fields_without_duplicate_engine() {
        let list = json!({
            "targets": ["a"], "tasks": ["t"], "envs": ["dev"], "deps": ["dv"], "exec": ["host"]
        });
        assert_eq!(
            render_query("list", &list),
            "targets (1): a\ntasks (1): t\nenvs (1): dev\ndeps (1): dv\nexec (1): host"
        );
        let empty = json!({"targets": [], "tasks": [], "envs": [], "deps": [], "exec": []});
        assert_eq!(
            render_query("list", &empty),
            "targets (0): -\ntasks (0): -\nenvs (0): -\ndeps (0): -\nexec (0): -"
        );
        let plan = json!({"selector": "target:a", "steps": ["target:a#build"]});
        assert!(render_query("plan", &plan).contains("target:a#build"));
        let described = json!({
            "selector": "target:a", "kind": "target", "id": "a", "adapter": "cargo",
            "needs": ["task:t"], "platforms": ["linux-x64"], "platformSet": "linux",
            "defaulted": ["platforms", "platformSet"]
        });
        let line = render_query("describe", &described);
        assert!(line.contains("adapter=cargo"));
        assert!(line.contains("verbs=-"), "{line}");
        assert!(line.contains("needs=task:t"), "{line}");
        assert!(line.contains("platforms=linux-x64 (default)"), "{line}");
        assert!(line.contains("platformSet=linux (default)"), "{line}");
        let missing = json!({"selector": "target:a", "kind": "target", "id": "a"});
        let line = render_query("describe", &missing);
        assert!(
            line.contains("verbs=- needs=- platforms=- platformSet=-"),
            "{line}"
        );
    }

    #[test]
    fn target_tree_renders_branching_roots_and_needs() {
        let targets = json!(["a", "b", "c"]);
        let graph = target_needs_graph(&[
            ("a", &[]),
            ("b", &["target:a", "task:build", "task:build"]),
            ("c", &["target:a#build", "target:unknown", "artifact:a/lib"]),
        ]);
        let tree = render_target_tree(
            &targets,
            &graph,
            &adapters(&[("a", "cmake"), ("b", "cargo"), ("c", "python")]),
        );
        let lines: Vec<&str> = tree.lines().collect();
        assert_eq!(lines[0], "Targets (3)");
        assert_eq!(lines[1], "a [cmake] needs=-");
        assert_eq!(lines[2], "├─ b [cargo] needs=target:a, task:build");
        assert_eq!(
            lines[3],
            "└─ c [python] needs=artifact:a/lib, target:a#build, target:unknown"
        );

        let multi = render_target_tree(
            &json!(["root_a", "root_b", "child"]),
            &target_needs_graph(&[
                ("child", &["target:root_a"]),
                ("root_b", &[]),
                ("root_a", &[]),
            ]),
            &adapters(&[("root_a", "a"), ("child", "c")]),
        );
        let lines: Vec<&str> = multi.lines().collect();
        assert_eq!(lines[1], "root_a [a] needs=-");
        assert_eq!(lines[2], "└─ child [c] needs=target:root_a");
        assert_eq!(lines[3], "root_b [?] needs=-");

        let deeper = render_target_tree(
            &json!(["a", "b", "c", "d"]),
            &target_needs_graph(&[
                ("a", &[]),
                ("b", &["target:a"]),
                ("c", &["target:a"]),
                ("d", &["target:b"]),
            ]),
            &adapters(&[]),
        );
        let lines: Vec<&str> = deeper.lines().collect();
        assert_eq!(lines[1], "a [?] needs=-");
        assert_eq!(lines[2], "├─ b [?] needs=target:a");
        assert_eq!(lines[3], "│  └─ d [?] needs=target:b");
        assert_eq!(lines[4], "└─ c [?] needs=target:a");
    }

    #[test]
    fn target_tree_falls_back_flat_on_cycle_or_malformed_graph() {
        let targets = json!(["a", "b"]);
        let cycle = target_needs_graph(&[("a", &["target:b"]), ("b", &["target:a"])]);
        let tree = render_target_tree(&targets, &cycle, &adapters(&[]));
        assert_eq!(
            tree,
            "Targets (2)\na [?] needs=target:b\nb [?] needs=target:a"
        );
        let malformed = render_target_tree(&targets, &json!({"nodes": "bad"}), &adapters(&[]));
        assert_eq!(malformed, "Targets (2)\na [?] needs=-\nb [?] needs=-");
        let partial =
            render_target_tree(&targets, &target_needs_graph(&[("a", &[])]), &adapters(&[]));
        assert_eq!(partial, malformed);
        let empty = render_target_tree(&json!([]), &json!(null), &adapters(&[]));
        assert_eq!(empty, "Targets (0)");
    }

    #[test]
    fn sanitizer_escapes_controls_and_preserves_tabs() {
        assert_eq!(
            sanitize_terminal_text("a\rb\x1bc\x07\t\u{9b}\u{202e}z"),
            "a\\rb\\x1bc\\x07\t\\u{009B}\\u{202E}z"
        );
    }

    #[test]
    fn unknown_and_missing_selector_commands_are_rejected() {
        let flags = Flags::default();
        let unknown = crate::tui_exec::classify_line("frobnicate", &flags, None);
        assert!(matches!(
            unknown,
            crate::tui_exec::TuiAction::Print(ref text)
                if text.contains("unknown TUI command")
        ));
        let missing = crate::tui_exec::classify_line("plan", &flags, None);
        assert!(matches!(
            missing,
            crate::tui_exec::TuiAction::Print(ref text)
                if text.contains("selector is required")
        ));
        assert_eq!(
            crate::tui_exec::classify_line("quit", &flags, None),
            crate::tui_exec::TuiAction::Quit
        );
    }

    #[test]
    fn help_and_dashboard_render_execution_status() {
        let enabled = render_help(None);
        assert!(
            enabled.contains("build|test|pack|clean <target-selector>"),
            "{enabled}"
        );
        assert!(
            enabled.contains("run <target-or-task-selector>"),
            "{enabled}"
        );
        assert!(enabled.contains("execution: enabled"), "{enabled}");
        let disabled = render_help(Some("non-TTY"));
        assert!(
            disabled.contains("execution: disabled (non-TTY)"),
            "{disabled}"
        );

        let flags = Flags {
            manifest: Some("/definitely/missing/polyorch.toml".into()),
            ..Flags::default()
        };
        let dashboard = render_dashboard_with_disabled(&flags, Some("dry-run"));
        assert!(dashboard.contains("error list:"), "{dashboard}");
        assert!(dashboard.contains("PolyOrch TUI (thin frontend)"));
        assert!(dashboard.contains("execution: disabled (dry-run)"));
        let enabled_dashboard = render_dashboard_with_disabled(&Flags::default(), None);
        assert!(enabled_dashboard.contains("execution: enabled"));
    }
}
