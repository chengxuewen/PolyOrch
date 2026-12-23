//! D78 self-hosting dogfood contract: root polyorch.toml validates and plans
//! target:self through the existing Cargo adapter without executing builds.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn snapshot_dir(path: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(path)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn run_json(args: &[&str]) -> (i32, Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_polyorch"))
        .current_dir(repo())
        .args(args)
        .output()
        .unwrap();
    let code = out.status.code().unwrap_or(-1);
    let text = String::from_utf8_lossy(&out.stdout);
    let value: Value = serde_json::from_str(text.trim()).unwrap_or_else(|error| {
        panic!(
            "invalid json {error}: {text}\nstderr={}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (code, value)
}

#[test]
fn root_dogfood_lists_and_plans_self_target() {
    let manifest = repo().join("polyorch.toml");
    let manifest = manifest.to_string_lossy().into_owned();
    let root = repo();
    let pixi_lock_before = fs::read(root.join("pixi.lock")).unwrap();
    let lock_file = root.join("polyorch.lock");
    let lock_before = fs::read(&lock_file).ok();
    let state_before = snapshot_dir(&root.join(".polyorch"));

    let (code, list) = run_json(&["--manifest", &manifest, "list", "--json"]);
    assert_eq!(code, 0, "{list}");
    assert_eq!(list["schemaVersion"], 1);
    assert_eq!(list["command"], "list");
    assert_eq!(list["data"]["targets"], serde_json::json!(["self"]));
    assert!(list["diagnostics"].is_array());

    let (code, plan) = run_json(&["--manifest", &manifest, "plan", "target:self", "--json"]);
    assert_eq!(code, 0, "{plan}");
    assert_eq!(plan["command"], "plan");
    assert_eq!(plan["data"]["selector"], "target:self");
    let steps = plan["data"]["steps"].as_array().unwrap();
    assert!(
        steps.iter().any(|step| step == "target:self#build"),
        "missing build step: {plan}"
    );

    let (code, doctor) = run_json(&["--manifest", &manifest, "doctor", "--json"]);
    assert_eq!(code, 0, "{doctor}");
    assert_eq!(doctor["command"], "doctor");

    let (code, list_again) = run_json(&["--manifest", &manifest, "list", "--json"]);
    assert_eq!(code, 0, "{list_again}");
    assert_eq!(list_again["data"]["targets"], list["data"]["targets"]);
    assert_eq!(fs::read(root.join("pixi.lock")).unwrap(), pixi_lock_before);
    assert_eq!(fs::read(&lock_file).ok(), lock_before);
    assert_eq!(snapshot_dir(&root.join(".polyorch")), state_before);
}
