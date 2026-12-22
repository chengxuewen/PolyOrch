//! Thin line-oriented TUI over the stable read-only JSON query contracts.
//! No execution engine, no subprocess launches, and no credential ownership.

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

fn selector_command(cmd: &str) -> bool {
    matches!(cmd, "plan" | "describe" | "explain" | "dependents")
}

fn join_strings(value: &Value, pointer: &str) -> String {
    value
        .pointer(pointer)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| match item {
                    Value::String(text) => Some(text.clone()),
                    Value::Object(map) if map.get("id").is_some() => {
                        map.get("id").and_then(Value::as_str).map(str::to_string)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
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
        "list" => format!(
            "targets: {}\ntasks: {}\nenvs: {}",
            join_strings(data, "/targets"),
            join_strings(data, "/tasks"),
            join_strings(data, "/envs"),
        ),
        "graph" => {
            let nodes = join_strings(data, "/nodes");
            let edges = data["edges"]
                .as_array()
                .map(|items| items.len())
                .unwrap_or(0);
            format!(
                "graph nodes={} edges={}\n{}",
                nodes.split(", ").filter(|s| !s.is_empty()).count(),
                edges,
                nodes
            )
        }
        "plan" => format!(
            "plan selector={} steps={}\n{}",
            data["selector"].as_str().unwrap_or("?"),
            data["steps"].as_array().map(|s| s.len()).unwrap_or(0),
            join_strings(data, "/steps")
        ),
        "describe" => format!(
            "describe selector={} kind={} id={} adapter={}",
            data["selector"].as_str().unwrap_or("?"),
            data["kind"].as_str().unwrap_or("?"),
            data["id"].as_str().unwrap_or("?"),
            data["adapter"].as_str().unwrap_or("-")
        ),
        "doctor" => {
            let checks = data["checks"].as_array().cloned().unwrap_or_default();
            let mut lines = vec![format!("doctor checks={}", checks.len())];
            for check in checks {
                lines.push(format!(
                    "  {}: {}",
                    check["name"].as_str().unwrap_or("?"),
                    check["status"].as_str().unwrap_or("?")
                ));
            }
            lines.join("\n")
        }
        "artifacts" => format!("artifacts: {}", join_strings(data, "/artifacts")),
        "explain" => format!(
            "explain selector={} dependencies={}",
            data["selector"].as_str().unwrap_or("?"),
            join_strings(data, "/dependencies")
        ),
        "dependents" => format!(
            "dependents selector={} dependents={}",
            data["selector"].as_str().unwrap_or("?"),
            join_strings(data, "/dependents")
        ),
        _ => format!("{cmd}: {}", data),
    }
}

fn render_error(cmd: &str, error: &PolyError) -> String {
    format!(
        "error {}: {}: {}",
        cmd,
        error.code(),
        error.diagnostic.message
    )
}

fn render_dashboard(flags: &Flags) -> String {
    let mut lines = vec![
        "PolyOrch TUI (thin read-only client; read queries only; no execution engine)".to_string(),
    ];
    match query_data("schema", None, flags) {
        Ok(data) => lines.push(render_query("schema", &data)),
        Err(error) => lines.push(render_error("schema", &error)),
    }
    match query_data("list", None, flags) {
        Ok(data) => lines.push(render_query("list", &data)),
        Err(error) => lines.push(render_error("list", &error)),
    }
    lines.push(format!(
        "commands: {} | help | quit",
        READ_ONLY_COMMANDS.join(" ")
    ));
    lines.join("\n")
}

pub(crate) fn execute_line(line: &str, flags: &Flags) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if matches!(trimmed, "q" | "quit" | "exit") {
        return Some("bye".into());
    }
    if trimmed == "help" {
        return Some(format!(
            "read-only commands: {}; plan/describe/explain/dependents take one selector; quit exits",
            READ_ONLY_COMMANDS.join(", ")
        ));
    }
    let (cmd, selector) = match trimmed.split_once(char::is_whitespace) {
        Some((cmd, rest)) => (cmd, Some(rest.trim()).filter(|value| !value.is_empty())),
        None => (trimmed, None),
    };
    if !READ_ONLY_COMMANDS.contains(&cmd) {
        return Some(format!(
            "error {cmd}: unknown TUI command; type help for read-only commands"
        ));
    }
    if selector_command(cmd) && selector.is_none() {
        return Some(format!("error {cmd}: selector is required"));
    }
    if !selector_command(cmd) && selector.is_some() {
        return Some(format!("error {cmd}: unexpected argument"));
    }
    match query_data(cmd, selector, flags) {
        Ok(data) => Some(render_query(cmd, &data)),
        Err(error) => Some(render_error(cmd, &error)),
    }
}

pub(crate) fn serve(flags: &Flags) -> i32 {
    let mut safe_flags = flags.clone();
    safe_flags.no_subprocess_probes = true;
    let flags = &safe_flags;
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    if writeln!(stdout, "{}", render_dashboard(flags)).is_err() || stdout.flush().is_err() {
        return 1;
    }
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(line) => line,
            Err(_) => return 1,
        };
        let Some(output) = execute_line(&line, flags) else {
            continue;
        };
        if writeln!(stdout, "{output}").is_err() || stdout.flush().is_err() {
            return 1;
        }
        if output == "bye" {
            break;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn renders_stable_contract_fields_without_duplicate_engine() {
        let list = json!({"targets": ["a"], "tasks": ["t"], "envs": ["dev"]});
        assert_eq!(
            render_query("list", &list),
            "targets: a\ntasks: t\nenvs: dev"
        );
        let plan = json!({"selector": "target:a", "steps": ["target:a#build"]});
        assert!(render_query("plan", &plan).contains("target:a#build"));
        let described = json!({
            "selector": "target:a", "kind": "target", "id": "a", "adapter": "cargo"
        });
        assert!(render_query("describe", &described).contains("adapter=cargo"));
    }

    #[test]
    fn unknown_and_missing_selector_commands_are_rejected() {
        let flags = Flags::default();
        let unknown = execute_line("build target:a", &flags).unwrap();
        assert!(unknown.contains("unknown TUI command"));
        let missing = execute_line("plan", &flags).unwrap();
        assert!(missing.contains("selector is required"));
        assert_eq!(execute_line("quit", &flags).as_deref(), Some("bye"));
    }
}
