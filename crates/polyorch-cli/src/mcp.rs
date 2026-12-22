//! Thin MCP stdio server adapter over the existing JSON query contracts.
//! Read-only query tools only: no execution engine, no subprocess/credential ownership.

use std::io::{self, BufRead, Write};

use polyorch_core::diag::PolyError;
use serde_json::{json, Value};

use crate::{diagnostic_json, query_data, Flags};

const PROTOCOL_VERSION: &str = "2026-07-28";

#[derive(Clone, Copy)]
struct ToolSpec {
    name: &'static str,
    command: &'static str,
    description: &'static str,
    selector: bool,
}

const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "polyorch_schema",
        command: "schema",
        description: "Return PolyOrch contract versions, schema paths, and migration table.",
        selector: false,
    },
    ToolSpec {
        name: "polyorch_list",
        command: "list",
        description: "List workspace targets, tasks, and environment bindings.",
        selector: false,
    },
    ToolSpec {
        name: "polyorch_graph",
        command: "graph",
        description: "Return the explicit dependency graph nodes and edges.",
        selector: false,
    },
    ToolSpec {
        name: "polyorch_plan",
        command: "plan",
        description: "Return the read-only execution plan for a selector.",
        selector: true,
    },
    ToolSpec {
        name: "polyorch_describe",
        command: "describe",
        description: "Describe one target, task, or artifact selector.",
        selector: true,
    },
    ToolSpec {
        name: "polyorch_doctor",
        command: "doctor",
        description: "Run read-only workspace/config/provider health checks.",
        selector: false,
    },
    ToolSpec {
        name: "polyorch_artifacts",
        command: "artifacts",
        description: "List declared canonical artifact references.",
        selector: false,
    },
    ToolSpec {
        name: "polyorch_explain",
        command: "explain",
        description: "Explain dependencies/blockers for a selector (read-only).",
        selector: true,
    },
    ToolSpec {
        name: "polyorch_dependents",
        command: "dependents",
        description: "List dependents of a selector.",
        selector: true,
    },
];

fn tool_list() -> Value {
    let tools: Vec<Value> = TOOLS
        .iter()
        .map(|tool| {
            let schema = if tool.selector {
                json!({
                    "type": "object",
                    "properties": {
                        "selector": {"type": "string", "minLength": 1}
                    },
                    "required": ["selector"],
                    "additionalProperties": false
                })
            } else {
                json!({
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                })
            };
            json!({
                "name": tool.name,
                "description": tool.description,
                "inputSchema": schema,
            })
        })
        .collect();
    json!({"tools": tools})
}

fn error_response(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": code, "message": message.into()}
    })
}

fn query_envelope(command: &str, data: Value, diagnostics: &[Value]) -> Value {
    json!({
        "schemaVersion": 1,
        "command": command,
        "data": data,
        "diagnostics": diagnostics,
    })
}

fn call_tool(params: &Value, flags: &Flags) -> Result<Value, (i64, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or((-32602, "tools/call requires string `name`".to_string()))?;
    let tool = TOOLS
        .iter()
        .find(|tool| tool.name == name)
        .ok_or((-32602, format!("unknown tool `{name}`")))?;
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let object = arguments
        .as_object()
        .ok_or((-32602, "tool arguments must be an object".to_string()))?;
    if let Some(extra) = object.keys().find(|key| key.as_str() != "selector") {
        return Err((-32602, format!("unknown tool argument `{extra}`")));
    }
    let selector = if tool.selector {
        let value = object
            .get("selector")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or((-32602, "tool requires non-empty `selector`".to_string()))?;
        Some(value.to_string())
    } else {
        None
    };
    let result: Result<Value, PolyError> = query_data(tool.command, selector.as_deref(), flags);
    let (envelope, is_error) = match result {
        Ok(data) => (query_envelope(tool.command, data, &[]), false),
        Err(error) => (
            query_envelope(
                tool.command,
                Value::Null,
                &[diagnostic_json(&error.diagnostic)],
            ),
            true,
        ),
    };
    let text = serde_json::to_string(&envelope).unwrap_or_else(|_| "{}".to_string());
    Ok(json!({
        "content": [{"type": "text", "text": text}],
        "structuredContent": envelope,
        "isError": is_error
    }))
}

fn handle_message(message: &Value, flags: &Flags) -> Option<Value> {
    let object = match message.as_object() {
        Some(object) => object,
        None => return Some(error_response(Value::Null, -32600, "invalid request")),
    };
    let id = object.get("id").cloned();
    let method = object.get("method").and_then(Value::as_str).unwrap_or("");
    let params = object.get("params").cloned().unwrap_or_else(|| json!({}));
    if method.is_empty() {
        return id.map(|id| error_response(id, -32600, "missing method"));
    }
    // Notifications (no id) never receive a response.
    let id = id?;
    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": "polyorch", "version": env!("CARGO_PKG_VERSION")}
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(tool_list()),
        "tools/call" => call_tool(&params, flags),
        other => Err((-32601, format!("unknown method `{other}`"))),
    };
    Some(match result {
        Ok(value) => json!({"jsonrpc": "2.0", "id": id, "result": value}),
        Err((code, message)) => error_response(id, code, message),
    })
}

pub(crate) fn serve(flags: &Flags) -> i32 {
    let mut safe_flags = flags.clone();
    safe_flags.no_subprocess_probes = true;
    let flags = &safe_flags;
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(line) => line,
            Err(_) => return 1,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(trimmed) {
            Ok(value) if value.is_array() => Some(error_response(
                Value::Null,
                -32600,
                "batch requests are not supported",
            )),
            Ok(value) => handle_message(&value, flags),
            Err(_) => Some(error_response(Value::Null, -32700, "parse error")),
        };
        if let Some(response) = response {
            let text = serde_json::to_string(&response).unwrap_or_else(|_| "{}".to_string());
            if writeln!(stdout, "{text}").is_err() || stdout.flush().is_err() {
                return 1;
            }
        }
    }
    0
}
