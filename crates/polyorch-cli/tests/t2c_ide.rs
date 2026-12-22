//! T2C-4 IDE thin CLI/JSON adapter smoke: stable query envelopes, no
//! duplicate engine, no execution commands, no subprocess/credential ownership.

use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn copy_dir(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir(&from, &to);
        } else {
            fs::copy(&from, &to).unwrap();
        }
    }
}

fn setup() -> (PathBuf, PathBuf, PathBuf) {
    let ws = std::env::temp_dir().join(format!(
        "polyorch-ide-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    copy_dir(
        &repo().join("tests/fixtures/languages/python"),
        &ws.join("python"),
    );
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "ide-ws"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[platform_sets.linux]
platforms = ["linux-x64"]

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[targets.python]
adapter = "python"
manifest = "python/pyproject.toml"
"#,
    )
    .unwrap();
    let fakebin = ws.join("fakebin");
    fs::create_dir_all(&fakebin).unwrap();
    let marker = ws.join("uv.spawned");
    let uv = fakebin.join("uv");
    fs::write(
        &uv,
        format!(
            "#!/bin/sh\nprintf spawned > '{}'\nexit 0\n",
            marker.display()
        ),
    )
    .unwrap();
    let mut perms = fs::metadata(&uv).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&uv, perms).unwrap();
    (ws, fakebin, marker)
}

fn run(ws: &Path, fakebin: &Path, args: &[&str]) -> Output {
    let path = format!(
        "{}:{}",
        fakebin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    Command::new(env!("CARGO_BIN_EXE_polyorch"))
        .current_dir(ws)
        .env("PATH", path)
        .args(args)
        .output()
        .unwrap()
}

fn envelope(out: &Output, expected_code: i32) -> Value {
    assert_eq!(
        out.status.code(),
        Some(expected_code),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    let value: Value = serde_json::from_str(text.trim()).unwrap();
    assert_eq!(value["schemaVersion"], 1);
    assert!(value["command"].is_string());
    assert!(value["diagnostics"].is_array());
    value
}

#[test]
fn ide_adapter_emits_identical_read_only_query_envelopes() {
    let (ws, fakebin, marker) = setup();
    let ide_schema = envelope(&run(&ws, &fakebin, &["ide", "schema"]), 0);
    let cli_schema = envelope(&run(&ws, &fakebin, &["schema", "--json"]), 0);
    assert_eq!(ide_schema["command"], "schema");
    assert_eq!(ide_schema["data"], cli_schema["data"]);

    let ide_plan = envelope(&run(&ws, &fakebin, &["ide", "plan", "target:python"]), 0);
    let cli_plan = envelope(&run(&ws, &fakebin, &["plan", "target:python", "--json"]), 0);
    assert_eq!(ide_plan["command"], "plan");
    assert_eq!(ide_plan["data"], cli_plan["data"]);
    assert!(ide_plan["data"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .any(|step| step == "target:python#build"));

    let ide_doctor = envelope(&run(&ws, &fakebin, &["ide", "doctor"]), 0);
    assert_eq!(ide_doctor["command"], "doctor");
    assert!(!marker.exists(), "IDE doctor must not spawn tool probes");

    let denied = envelope(&run(&ws, &fakebin, &["ide", "build", "target:python"]), 2);
    assert_eq!(denied["data"], Value::Null);
    assert_eq!(
        denied["diagnostics"][0]["code"],
        "POLYORCH_USAGE_INVALID_ARGUMENT"
    );
    let missing = envelope(&run(&ws, &fakebin, &["ide"]), 2);
    assert_eq!(
        missing["diagnostics"][0]["code"],
        "POLYORCH_USAGE_INVALID_ARGUMENT"
    );
    assert!(!ws.join("polyorch.lock").exists());
    assert!(!ws.join(".polyorch").exists());

    let docs = fs::read_to_string(repo().join("docs/derived/cli.md")).unwrap();
    let tail = &docs[docs.find("Client ordering").unwrap()..];
    let mcp = tail.find("MCP").unwrap();
    let tui = tail.find("TUI").unwrap();
    let ide = tail.find("IDE").unwrap();
    assert!(mcp < tui && tui < ide, "client ordering docs MCP->TUI->IDE");
    let _ = fs::remove_dir_all(&ws);
}
