//! Thin IDE CLI/JSON adapter over the stable read-only query contracts.
//! No LSP/DAP server, no execution engine, no subprocess launches, and no
//! credential ownership; `polyorch ide <query>` always emits one query JSON
//! document with doctor subprocess probes disabled.

use std::io::{self, Write};

use serde_json::{json, Value};

use crate::{diagnostic_json, query_data, usage_err, Flags};

const READ_ONLY_QUERIES: &[&str] = &[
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

fn selector_query(cmd: &str) -> bool {
    matches!(cmd, "plan" | "describe" | "explain" | "dependents")
}

fn print_envelope(command: &str, data: Value, diagnostics: &[Value]) {
    let envelope = json!({
        "schemaVersion": 1,
        "command": command,
        "data": data,
        "diagnostics": diagnostics,
    });
    println!(
        "{}",
        serde_json::to_string(&envelope).unwrap_or_else(|_| "{}".into())
    );
}

pub(crate) fn serve(flags: &Flags) -> i32 {
    let mut safe_flags = flags.clone();
    safe_flags.json = true;
    safe_flags.no_subprocess_probes = true;
    let args = &safe_flags.args;
    let command = match args.get(1) {
        Some(command) => command.as_str(),
        None => {
            let error = usage_err("missing ide query");
            print_envelope("ide", Value::Null, &[diagnostic_json(&error.diagnostic)]);
            return error.exit_code;
        }
    };
    if !READ_ONLY_QUERIES.contains(&command) {
        let error = usage_err(format!("unsupported ide query {command}"));
        print_envelope(command, Value::Null, &[diagnostic_json(&error.diagnostic)]);
        return error.exit_code;
    }
    if args.len() > 3 {
        let error = usage_err("ide query accepts at most one selector argument");
        print_envelope(command, Value::Null, &[diagnostic_json(&error.diagnostic)]);
        return error.exit_code;
    }
    let selector = args.get(2).map(String::as_str);
    if selector_query(command) && selector.is_none() {
        let error = usage_err("missing selector/argument");
        print_envelope(command, Value::Null, &[diagnostic_json(&error.diagnostic)]);
        return error.exit_code;
    }
    if !selector_query(command) && selector.is_some() {
        let error = usage_err("unexpected argument");
        print_envelope(command, Value::Null, &[diagnostic_json(&error.diagnostic)]);
        return error.exit_code;
    }
    match query_data(command, selector, &safe_flags) {
        Ok(data) => {
            print_envelope(command, data, &[]);
            let _ = io::stdout().flush();
            0
        }
        Err(error) => {
            print_envelope(command, Value::Null, &[diagnostic_json(&error.diagnostic)]);
            error.exit_code
        }
    }
}
