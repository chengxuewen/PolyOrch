//! T2A2-8 MCP server adapter smoke/contract tests over stable query schemas.

use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_polyorch")
}

fn ws(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "polyorch-mcp-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("src.txt"), "hello\n").unwrap();
    fs::write(
        dir.join("polyorch.toml"),
        r#"[workspace]
name = "mcp-ws"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[tasks.copy]
kind = "copy"
from = "src.txt"
to = "out.txt"
replace = true
env_binding = "dev"
exec_binding = "host"
"#,
    )
    .unwrap();
    dir
}

fn call_mcp(ws: &Path, requests: &[Value]) -> (i32, Vec<Value>) {
    let mut child = Command::new(binary())
        .current_dir(ws)
        .arg("mcp")
        .env("MCP_SECRET_CANARY", "do-not-leak")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        for req in requests {
            writeln!(stdin, "{}", serde_json::to_string(req).unwrap()).unwrap();
        }
    }
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let responses = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    (out.status.code().unwrap_or(-1), responses)
}

#[test]
fn mcp_initialize_list_call_and_errors_use_stable_query_envelope() {
    let dir = ws("smoke");
    let requests = vec![
        jsonrpc(
            1,
            "initialize",
            serde_json::json!({"protocolVersion": "2026-07-28"}),
        ),
        serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        jsonrpc(2, "tools/list", serde_json::json!({})),
        jsonrpc(
            3,
            "tools/call",
            serde_json::json!({"name": "polyorch_schema", "arguments": {}}),
        ),
        jsonrpc(
            4,
            "tools/call",
            serde_json::json!({"name": "polyorch_plan", "arguments": {"selector": "task:copy"}}),
        ),
        jsonrpc(
            5,
            "tools/call",
            serde_json::json!({"name": "polyorch_describe", "arguments": {"selector": "missing"}}),
        ),
        jsonrpc(6, "unknown/method", serde_json::json!({})),
        jsonrpc(
            7,
            "tools/call",
            serde_json::json!({"name": "not_a_tool", "arguments": {}}),
        ),
        serde_json::json!({"jsonrpc": "2.0", "id": 8, "method": "tools/call", "params": {"name": "polyorch_schema", "arguments": {"unexpected": true}}}),
        serde_json::json!({"jsonrpc": "2.0", "id": 9, "method": "ping"}),
    ];
    let (code, responses) = call_mcp(&dir, &requests);
    assert_eq!(code, 0);
    // Notification gets no response: 10 requests minus 1 notification = 9 responses.
    assert_eq!(responses.len(), 9, "{responses:?}");
    assert_eq!(responses[0]["id"], 1);
    assert_eq!(responses[0]["result"]["protocolVersion"], "2026-07-28");
    assert_eq!(responses[0]["result"]["serverInfo"]["name"], "polyorch");
    assert_eq!(
        responses[0]["result"]["capabilities"]["tools"]["listChanged"],
        false
    );

    let tools = responses[1]["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "polyorch_plan"));
    assert!(tools.iter().any(|t| t["name"] == "polyorch_doctor"));
    let plan_tool = tools.iter().find(|t| t["name"] == "polyorch_plan").unwrap();
    assert_eq!(plan_tool["inputSchema"]["required"][0], "selector");

    let schema_call = &responses[2]["result"];
    assert_eq!(schema_call["isError"], false);
    let schema_env: Value =
        serde_json::from_str(schema_call["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(schema_env["schemaVersion"], 1);
    assert_eq!(schema_env["command"], "schema");
    assert_eq!(schema_env["data"]["versionTable"]["configSchema"], 1);
    assert_eq!(schema_call["structuredContent"], schema_env);

    let plan_call = &responses[3]["result"];
    assert_eq!(plan_call["isError"], false, "{plan_call}");
    let plan_env: Value =
        serde_json::from_str(plan_call["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(plan_env["command"], "plan");
    assert_eq!(plan_env["data"]["steps"][0], "task:copy");
    assert_eq!(plan_env["diagnostics"], serde_json::json!([]));

    let bad_describe = &responses[4]["result"];
    assert_eq!(bad_describe["isError"], true);
    let bad_env: Value =
        serde_json::from_str(bad_describe["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(bad_env["data"], Value::Null);
    assert_eq!(
        bad_env["diagnostics"][0]["code"],
        "POLYORCH_CONFIG_UNKNOWN_REF"
    );

    assert_eq!(responses[5]["error"]["code"], -32601);
    assert_eq!(responses[6]["error"]["code"], -32602);
    assert_eq!(responses[7]["error"]["code"], -32602);
    assert_eq!(responses[8]["result"], serde_json::json!({}));
    for resp in &responses {
        assert!(!resp.to_string().contains("do-not-leak"));
        assert!(!resp.to_string().contains("MCP_SECRET_CANARY"));
    }
    // MCP server never writes run state or executes tasks.
    assert!(!dir.join(".polyorch").exists());
    assert!(!dir.join("out.txt").exists());

    // Envelope from tools/call validates against the query schema via a temp fixture.
    let env_json = dir.join("mcp-envelope.json");
    fs::write(&env_json, serde_json::to_vec(&schema_env).unwrap()).unwrap();
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let validated = Command::new("python3")
        .current_dir(&repo)
        .args([
            "-c",
            "import importlib.util,json,sys; s=importlib.util.spec_from_file_location('v','scripts/ci/validate-schemas.py'); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); schema=json.load(open('schemas/query.schema.json')); doc=json.load(open(sys.argv[1])); errs=m.validate(doc,schema); print(errs); sys.exit(1 if errs else 0)",
            env_json.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        validated.status.success(),
        "MCP envelope violates query schema: {}",
        String::from_utf8_lossy(&validated.stdout)
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mcp_rejects_batches_and_malformed_json_without_stdout_noise() {
    let dir = ws("errors");
    let mut child = Command::new(binary())
        .current_dir(&dir)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "not-json").unwrap();
        writeln!(stdin, "[]").unwrap();
        writeln!(stdin, "{{}}").unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines[0]["error"]["code"], -32700);
    assert_eq!(lines[1]["error"]["code"], -32600);
    // Empty object has no id: treated as notification, no response.
    assert_eq!(lines.len(), 2);
    assert!(String::from_utf8_lossy(&out.stderr).trim().is_empty());
    let _ = fs::remove_dir_all(&dir);
}

fn jsonrpc(id: i64, method: &str, params: Value) -> Value {
    serde_json::json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

#[test]
fn mcp_doctor_never_spawns_tool_probe_subprocesses() {
    let dir = ws("doctor");
    fs::write(
        dir.join("pixi.toml"),
        "[workspace]\nname = \"x\"\nchannels = [\"conda-forge\"]\nplatforms = [\"linux-64\"]\n",
    )
    .unwrap();
    fs::write(
        dir.join("pixi.lock"),
        "version: 6\nenvironments:\n  default:\n    packages: {}\npackages: []\n",
    )
    .unwrap();
    let cfg = fs::read_to_string(dir.join("polyorch.toml")).unwrap().replace(
        "[env.dev]\nprovider = \"system\"",
        "[env.dev]\nprovider = \"pixi\"\nmanifest = \"pixi.toml\"\nlockfile = \"pixi.lock\"\nenvironment = \"default\"",
    );
    fs::write(dir.join("polyorch.toml"), cfg).unwrap();
    let canary = dir.join("fakebin");
    fs::create_dir_all(&canary).unwrap();
    let marker = dir.join("spawned.marker");
    let pixi = canary.join("pixi");
    fs::write(
        &pixi,
        format!("#!/bin/sh\ntouch '{}'\nexit 0\n", marker.display()),
    )
    .unwrap();
    let mut perms = fs::metadata(&pixi).unwrap().permissions();
    use std::os::unix::fs::PermissionsExt;
    perms.set_mode(0o755);
    fs::set_permissions(&pixi, perms).unwrap();
    let path = format!(
        "{}:{}",
        canary.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut child = Command::new(binary())
        .current_dir(&dir)
        .arg("mcp")
        .env("PATH", path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            "{}",
            serde_json::to_string(&jsonrpc(
                1,
                "tools/call",
                serde_json::json!({"name": "polyorch_doctor", "arguments": {}})
            ))
            .unwrap()
        )
        .unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let line = String::from_utf8_lossy(&out.stdout);
    let resp: Value = serde_json::from_str(line.trim()).unwrap();
    assert_eq!(resp["result"]["isError"], false, "{resp}");
    assert!(
        !marker.exists(),
        "MCP doctor spawned a tool probe subprocess"
    );
    let _ = fs::remove_dir_all(&dir);
}
