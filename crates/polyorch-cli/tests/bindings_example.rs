//! Hermetic CLI contract checks for `examples/bindings` (bindings-example).
//!
//! Uses a minimal fake `cargo` for read-only Cargo metadata probes and does
//! not require real native toolchains.

use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_polyorch")
}

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn temp_dir(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "polyorch-bindings-example-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&path).unwrap();
    path.canonicalize().unwrap_or(path)
}

fn write_executable(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).unwrap();
}

fn copy_filtered(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().into_owned();
        if matches!(
            name.as_str(),
            ".pixi" | ".polyorch" | "dist" | ".git" | "node_modules" | "__pycache__"
        ) {
            continue;
        }
        let from = entry.path();
        let to = dst.join(&name);
        if from.is_dir() {
            copy_filtered(&from, &to);
        } else {
            fs::copy(&from, &to).unwrap();
        }
    }
}

fn prepare_workspace(tag: &str) -> PathBuf {
    let ws = temp_dir(tag);
    copy_filtered(&repo().join("examples/bindings"), &ws);
    let fakebin = ws.join("fakebin");
    fs::create_dir_all(&fakebin).unwrap();
    write_executable(
        &fakebin.join("cargo"),
        r#"#!/bin/sh
if [ "$1" != "metadata" ]; then
  exit 0
fi
mpath=''
prev=''
for arg in "$@"; do
  if [ "$prev" = "--manifest-path" ]; then mpath="$arg"; fi
  prev="$arg"
done
name=$(/usr/bin/grep -m1 '^name = "' "$mpath" 2>/dev/null | /usr/bin/sed 's/.*"\(.*\)".*/\1/')
[ -n "$name" ] || name=polyglot_core
root=$(pwd)
case "$mpath" in
  /*) abs="$mpath" ;;
  *) abs="$root/$mpath" ;;
esac
mdir=$(/usr/bin/dirname "$abs")
printf '{"packages":[{"id":"%s-id","name":"%s","version":"0.1.0","manifest_path":"%s","features":{},"targets":[{"name":"polyglot_core"},{"name":"polyglot_core_demo"},{"name":"build-script-build"}]}],"workspace_members":["%s-id"],"workspace_default_members":["%s-id"],"workspace_root":"%s"}\n' "$name" "$name" "$abs" "$name" "$name" "$mdir"
"#,
    );
    ws
}

fn run_cli(ws: &Path, args: &[&str]) -> (i32, Value, String) {
    let host_path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into());
    let path = format!("{}:{host_path}", ws.join("fakebin").display());
    let out: Output = Command::new(binary())
        .current_dir(ws)
        .args(args)
        .env("PATH", path)
        .env("POLYORCH_CACHE_DIR", ws.join(".cache-polyorch"))
        .env_remove("CI")
        .output()
        .unwrap();
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let value: Value = match serde_json::from_str(stdout.trim()) {
        Ok(value) => value,
        Err(_) => {
            let mut last = Value::Null;
            let mut diagnostics = Vec::new();
            for line in stdout.lines().filter(|line| !line.trim().is_empty()) {
                let event: Value = serde_json::from_str(line)
                    .unwrap_or_else(|error| panic!("invalid NDJSON line: {error}: {line}"));
                if let Some(items) = event["diagnostics"].as_array() {
                    diagnostics.extend(items.iter().cloned());
                }
                last = event;
            }
            if last.is_null() {
                panic!("empty stdout: stderr={stderr}");
            }
            last["diagnostics"] = Value::Array(diagnostics);
            last
        }
    };
    (code, value, stderr)
}

const VERBS: [&str; 8] = [
    "configure",
    "build",
    "test",
    "pack",
    "clean",
    "run",
    "install",
    "deploy",
];

#[test]
fn list_describe_targets_and_action_reasons() {
    let ws = prepare_workspace("describe");
    let (code, list, stderr) = run_cli(&ws, &["list", "--json"]);
    assert_eq!(code, 0, "list failed: {stderr}");
    let mut targets: Vec<String> = list["data"]["targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    targets.sort();
    assert_eq!(
        targets,
        vec![
            "c_binding",
            "cpp_binding",
            "cpp_util",
            "csharp_binding",
            "node_binding",
            "python_binding",
            "rust_core",
            "web_ui",
        ]
    );
    let mut tasks: Vec<String> = list["data"]["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    tasks.sort();
    assert_eq!(
        tasks,
        vec![
            "install_all",
            "install_native",
            "install_native_web",
            "install_python_csharp",
        ]
    );
    for target in targets {
        let selector = format!("target:{target}");
        let (code, described, stderr) = run_cli(&ws, &["describe", &selector, "--json"]);
        assert_eq!(code, 0, "describe {selector} failed: {stderr}");
        let actions = described["data"]["actions"].as_array().unwrap();
        assert_eq!(actions.len(), VERBS.len(), "action rows for {selector}");
        for verb in VERBS {
            let action = actions
                .iter()
                .find(|row| row["id"] == verb)
                .unwrap_or_else(|| panic!("missing {verb} for {selector}"));
            if !action["enabled"].as_bool().unwrap_or(false) {
                let reason = action["reason"].as_str().unwrap_or("");
                assert!(
                    !reason.trim().is_empty(),
                    "disabled action without reason: {selector} {verb}"
                );
            }
        }
        let install = actions
            .iter()
            .find(|row| row["id"] == "install")
            .unwrap_or_else(|| panic!("missing install row for {selector}"));
        assert_eq!(
            install["enabled"], true,
            "install must be enabled for {selector}: {install}"
        );
        assert!(
            install.get("reason").is_none_or(Value::is_null),
            "enabled install must omit reason for {selector}: {install}"
        );
        for field in ["id", "actionId", "enabled", "prerequisites"] {
            assert!(
                install.get(field).is_some(),
                "existing describe field {field} missing for {selector}: {install}"
            );
        }
        let expected_prefix = format!("dist/install/bindings/{target}");
        assert_eq!(
            install["prefix"], expected_prefix,
            "describe install prefix for {selector}: {install}"
        );
        let expected_mode = if matches!(target.as_str(), "cpp_util" | "c_binding" | "cpp_binding") {
            "managed"
        } else {
            "custom"
        };
        assert_eq!(
            install["installMode"], expected_mode,
            "describe installMode for {selector}: {install}"
        );
        assert_eq!(
            install["destructiveReset"],
            expected_mode == "custom",
            "describe destructiveReset for {selector}: {install}"
        );
    }
    assert!(
        !ws.join(".polyorch").exists(),
        "read-only list/describe wrote .polyorch"
    );
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn plan_dependency_order_and_clean_is_independent() {
    let ws = prepare_workspace("plan");
    for (selector, expected) in [
        (
            "target:rust_core",
            vec![
                "target:cpp_util#configure",
                "target:cpp_util#build",
                "target:cpp_util#pack",
                "target:rust_core#build",
            ],
        ),
        (
            "target:web_ui",
            vec![
                "target:cpp_util#configure",
                "target:cpp_util#build",
                "target:cpp_util#pack",
                "target:rust_core#build",
                "target:node_binding#build",
                "target:web_ui#build",
            ],
        ),
    ] {
        let (code, plan, stderr) = run_cli(&ws, &["plan", selector, "--json"]);
        assert_eq!(code, 0, "plan {selector} failed: {stderr}");
        let steps: Vec<String> = plan["data"]["steps"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        assert_eq!(steps, expected, "steps for {selector}");
    }
    for target in [
        "c_binding",
        "cpp_binding",
        "python_binding",
        "csharp_binding",
        "node_binding",
        "web_ui",
    ] {
        let selector = format!("target:{target}");
        let (code, plan, stderr) = run_cli(&ws, &["plan", &selector, "--json"]);
        assert_eq!(code, 0, "plan {selector} failed: {stderr}");
        let steps: Vec<String> = plan["data"]["steps"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        assert!(steps.contains(&"target:rust_core#build".to_string()));
        assert!(steps.contains(&"target:cpp_util#pack".to_string()));
        let order = |needle: &str| {
            steps
                .iter()
                .position(|step| step == needle)
                .unwrap_or_else(|| panic!("missing {needle} in {selector}"))
        };
        assert!(order("target:cpp_util#pack") < order("target:rust_core#build"));
        let root = match target {
            "web_ui" => "target:web_ui#build",
            "c_binding" => "target:c_binding#build",
            "cpp_binding" => "target:cpp_binding#build",
            "python_binding" => "target:python_binding#build",
            "csharp_binding" => "target:csharp_binding#build",
            _ => "target:node_binding#build",
        };
        assert!(order("target:rust_core#build") < order(root));
        let tasks = plan["data"]["tasks"].as_array().unwrap();
        let task_needs = |id: &str| -> Vec<String> {
            tasks
                .iter()
                .find(|task| task["id"] == id)
                .and_then(|task| task["needs"].as_array())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default()
        };
        assert!(
            task_needs(root).contains(&"target:rust_core#build".to_string()) || target == "web_ui"
        );
        if target == "web_ui" {
            assert!(task_needs(root).contains(&"target:node_binding#build".to_string()));
        }
    }
    let plan_task = |selector: &str| -> Vec<String> {
        let (code, plan, stderr) = run_cli(&ws, &["plan", selector, "--json"]);
        assert_eq!(code, 0, "plan {selector} failed: {stderr}");
        plan["data"]["steps"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    };
    let steps = plan_task("target:python_binding#install");
    for need in [
        "target:cpp_util#pack",
        "target:rust_core#build",
        "target:python_binding#pack",
        "target:python_binding#install",
    ] {
        assert!(
            steps.contains(&need.to_string()),
            "install python_binding missing {need}: {steps:?}"
        );
    }
    for unrelated in [
        "target:c_binding#pack",
        "target:cpp_binding#pack",
        "target:csharp_binding#pack",
        "target:node_binding#pack",
        "target:web_ui#pack",
        "target:rust_core#pack",
        "target:csharp_binding#install",
        "target:node_binding#install",
        "target:web_ui#install",
    ] {
        assert!(
            !steps.contains(&unrelated.to_string()),
            "python_binding#install must not include {unrelated}: {steps:?}"
        );
    }
    let steps = plan_task("target:web_ui#install");
    for need in [
        "target:web_ui#build",
        "target:web_ui#pack",
        "target:web_ui#install",
    ] {
        assert!(
            steps.contains(&need.to_string()),
            "web_ui#install missing {need}: {steps:?}"
        );
    }
    for unrelated in ["target:node_binding#install", "target:node_binding#pack"] {
        assert!(
            !steps.contains(&unrelated.to_string()),
            "web_ui#install must be web-only, not include {unrelated}: {steps:?}"
        );
    }
    let steps = plan_task("task:install_native");
    for need in [
        "target:cpp_util#install",
        "target:c_binding#install",
        "target:cpp_binding#install",
        "target:cpp_util#pack",
        "target:c_binding#pack",
        "target:cpp_binding#pack",
    ] {
        assert!(
            steps.contains(&need.to_string()),
            "install_native missing {need}: {steps:?}"
        );
    }
    for unrelated in [
        "target:python_binding#install",
        "target:csharp_binding#install",
        "target:node_binding#install",
        "target:web_ui#install",
        "target:rust_core#pack",
        "task:install_native_web",
    ] {
        assert!(
            !steps.contains(&unrelated.to_string()),
            "install_native must not include {unrelated}: {steps:?}"
        );
    }
    let steps = plan_task("task:install_native_web");
    for need in [
        "target:cpp_util#install",
        "target:c_binding#install",
        "target:cpp_binding#install",
        "target:node_binding#install",
        "target:web_ui#install",
        "target:node_binding#build",
        "target:node_binding#pack",
        "target:web_ui#build",
        "target:web_ui#pack",
    ] {
        assert!(
            steps.contains(&need.to_string()),
            "install_native_web missing {need}: {steps:?}"
        );
    }
    for unrelated in [
        "target:python_binding#install",
        "target:csharp_binding#install",
        "target:rust_core#pack",
    ] {
        assert!(
            !steps.contains(&unrelated.to_string()),
            "install_native_web must not include {unrelated}: {steps:?}"
        );
    }
    let steps = plan_task("task:install_python_csharp");
    for need in [
        "target:python_binding#install",
        "target:csharp_binding#install",
        "target:python_binding#pack",
        "target:csharp_binding#pack",
    ] {
        assert!(
            steps.contains(&need.to_string()),
            "install_python_csharp missing {need}: {steps:?}"
        );
    }
    for unrelated in [
        "target:c_binding#install",
        "target:cpp_binding#install",
        "target:node_binding#install",
        "target:web_ui#install",
        "target:rust_core#pack",
    ] {
        assert!(
            !steps.contains(&unrelated.to_string()),
            "install_python_csharp must not include {unrelated}: {steps:?}"
        );
    }
    let steps = plan_task("task:install_all");
    for need in [
        "target:cpp_util#install",
        "target:c_binding#install",
        "target:cpp_binding#install",
        "target:rust_core#install",
        "target:python_binding#install",
        "target:csharp_binding#install",
        "target:node_binding#install",
        "target:web_ui#install",
        "target:cpp_util#pack",
        "target:rust_core#build",
        "target:rust_core#pack",
        "target:c_binding#pack",
        "target:cpp_binding#pack",
        "target:python_binding#pack",
        "target:csharp_binding#pack",
        "target:node_binding#build",
        "target:node_binding#pack",
        "target:web_ui#build",
        "target:web_ui#pack",
    ] {
        assert!(
            steps.contains(&need.to_string()),
            "install_all missing {need}: {steps:?}"
        );
    }
    assert!(
        steps
            .iter()
            .all(|step| !step.starts_with("task:") || step == "task:install_all"),
        "install_all must only contain target action steps: {steps:?}"
    );
    let (code, clean_plan, stderr) = run_cli(&ws, &["plan", "target:c_binding#clean", "--json"]);
    assert_eq!(code, 0, "clean plan failed: {stderr}");
    assert_eq!(
        clean_plan["data"]["steps"].as_array().unwrap(),
        &vec![Value::from("target:c_binding#clean")]
    );
    assert!(clean_plan["data"]["tasks"][0]["needs"]
        .as_array()
        .unwrap()
        .is_empty());
    let (code, clean_web, stderr) = run_cli(&ws, &["plan", "target:web_ui#clean", "--json"]);
    assert_eq!(code, 0, "web clean plan failed: {stderr}");
    assert_eq!(
        clean_web["data"]["steps"].as_array().unwrap(),
        &vec![Value::from("target:web_ui#clean")]
    );
    assert!(
        !ws.join(".polyorch").exists(),
        "read-only plan wrote .polyorch"
    );
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn clean_locked_accepts_fresh_lock_and_rejects_stale_lock() {
    let ws = prepare_workspace("lock");
    for selector in ["target:cpp_util", "target:c_binding", "target:web_ui"] {
        let (code, out, stderr) = run_cli(&ws, &["clean", selector, "--locked", "--json"]);
        assert_eq!(code, 0, "clean --locked {selector} failed: {out} {stderr}");
    }
    let lock_path = ws.join("polyorch.lock");
    let original = fs::read_to_string(&lock_path).unwrap();
    let mut lock: Value = serde_json::from_str(&original).unwrap();
    lock["inputDigests"]["config"] = Value::from(format!("sha256:{}", "0".repeat(64)));
    fs::write(
        &lock_path,
        serde_json::to_string_pretty(&lock).unwrap() + "\n",
    )
    .unwrap();
    let (code, out, stderr) = run_cli(&ws, &["clean", "target:cpp_util", "--locked", "--json"]);
    assert_eq!(code, 2, "stale lock should fail: {out} {stderr}");
    let diagnostics = out["diagnostics"].as_array().unwrap();
    assert!(
        diagnostics
            .iter()
            .any(|diag| diag["code"] == "POLYORCH_LOCK_INPUT_DIGEST_MISMATCH"),
        "missing stale-lock diagnostic: {out}"
    );
    fs::write(&lock_path, original).unwrap();
    let (code, out, stderr) = run_cli(&ws, &["clean", "target:cpp_util", "--locked", "--json"]);
    assert_eq!(code, 0, "restored lock should pass: {out} {stderr}");
    let script_path = ws.join("packaging/install_member.js");
    let script_original = fs::read_to_string(&script_path).unwrap();
    fs::write(
        &script_path,
        format!("{script_original}\n// stale script digest\n"),
    )
    .unwrap();
    let (code, out, stderr) = run_cli(&ws, &["clean", "target:cpp_util", "--locked", "--json"]);
    assert_eq!(code, 2, "stale script digest should fail: {out} {stderr}");
    assert!(
        out["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|diag| diag["code"] == "POLYORCH_LOCK_INPUT_DIGEST_MISMATCH"),
        "missing stale-script diagnostic: {out}"
    );
    fs::write(&script_path, script_original).unwrap();
    let (code, out, stderr) = run_cli(&ws, &["clean", "target:cpp_util", "--locked", "--json"]);
    assert_eq!(code, 0, "restored script should pass: {out} {stderr}");
    let _ = fs::remove_dir_all(&ws);
}
