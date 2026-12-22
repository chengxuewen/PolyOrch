//! T1B-1 release/version contract tests.
use serde_json::Value;
use std::fs;
use std::process::Command;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_polyorch")
}

fn temp_ws(tag: &str, requirement: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "polyorch-release-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("polyorch.toml"),
        format!(
            "[workspace]\nname = \"app\"\nschema = 1\npolyorch = \"{requirement}\"\n[defaults]\nenv = \"dev\"\nexec = \"host\"\n[env.dev]\nprovider = \"system\"\n[exec.host]\nprovider = \"host\"\n"
        ),
    )
    .unwrap();
    dir
}

#[test]
fn version_requirement_mismatch_fails_before_query_json() {
    let ws = temp_ws("mismatch", ">=0.2,<0.3");
    let out = Command::new(binary())
        .current_dir(&ws)
        .args(["list", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["schemaVersion"], 1);
    assert_eq!(v["command"], "list");
    assert!(v["data"].is_null());
    assert!(v["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_CONFIG_POLYORCH_VERSION_UNSATISFIED"));
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn version_reports_workspace_version() {
    let out = Command::new(binary()).args(["--version"]).output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let version = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let pinned = fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.polyorch-version"),
    )
    .unwrap();
    assert_eq!(version, pinned.trim());
}
