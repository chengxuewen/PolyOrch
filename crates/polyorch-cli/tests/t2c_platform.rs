//! T2C-1 platform prerequisite foundation: host probe, pre-execution
//! prerequisite diagnostics (exit 2), unsupported host/platform capability
//! (exit 3), and unknown platform (exit 2).

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_polyorch")
}

fn workspace(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "polyorch-t2c-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("process.toml"),
        "[build]\ncommand = [\"/bin/sh\", \"-c\", \"printf ran > marker.txt\"]\n",
    )
    .unwrap();
    fs::write(
        dir.join("polyorch.toml"),
        r#"[workspace]
name = "platform-ws"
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

[targets.demo]
adapter = "process"
manifest = "process.toml"
"#,
    )
    .unwrap();
    dir
}

fn run(ws: &Path, args: &[&str]) -> Output {
    Command::new(binary())
        .current_dir(ws)
        .args(args)
        .output()
        .unwrap()
}

fn terminal_error(out: &Output, code: i32, diagnostic: &str) -> Value {
    assert_eq!(
        out.status.code(),
        Some(code),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    let value: Value = serde_json::from_str(text.trim()).unwrap();
    assert_eq!(value["type"], "runFinished");
    assert_eq!(value["exitCode"], code);
    assert!(
        value["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|diag| diag["code"] == diagnostic),
        "{value}"
    );
    value
}

#[test]
fn incompatible_prerequisites_fail_before_execution_with_exit2() {
    let ws = workspace("prereq");
    let config = fs::read_to_string(ws.join("polyorch.toml")).unwrap();
    let fail_cases = [
        r#"prerequisites = { libc = "glibc", glibc_min = "99.0" }"#,
        r#"prerequisites = { libc = "musl" }"#,
        r#"prerequisites = { libc = "glibc", linux_kernel_min = "99.0" }"#,
        r#"prerequisites = { libc = "glibc", distro_constraint = { id = "not-this-distro", version_min = "1.0" } }"#,
    ];
    for line in fail_cases {
        fs::write(ws.join("polyorch.toml"), format!("{config}{line}\n")).unwrap();
        let _ = fs::remove_file(ws.join("marker.txt"));
        let out = run(&ws, &["build", "target:demo", "--json"]);
        let value = terminal_error(&out, 2, "POLYORCH_PLATFORM_PREREQUISITE_UNSATISFIED");
        assert_eq!(value["status"], "validation_failed", "{value}");
        assert!(value["diagnostics"][0]["detail"].is_object(), "{value}");
        assert!(
            !ws.join("marker.txt").exists(),
            "prerequisite failed after execution"
        );
        assert!(!ws.join("polyorch.lock").exists());
    }

    // Static requirements are compatible with a dynamic host and run normally.
    fs::write(
        ws.join("polyorch.toml"),
        format!("{config}prerequisites = {{ libc = \"static\" }}\n"),
    )
    .unwrap();
    let out = run(&ws, &["build", "target:demo", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(fs::read_to_string(ws.join("marker.txt")).unwrap(), "ran");
}

#[test]
fn requires_host_and_unselected_host_slices_are_exit3() {
    let ws = workspace("unsupported");
    let base = fs::read_to_string(ws.join("polyorch.toml")).unwrap();

    fs::write(
        ws.join("polyorch.toml"),
        format!("{base}requires_host = \"macos-arm64\"\n"),
    )
    .unwrap();
    let out = run(&ws, &["build", "target:demo", "--json"]);
    terminal_error(&out, 3, "POLYORCH_PLATFORM_UNSUPPORTED_CAPABILITY");
    assert!(!ws.join("marker.txt").exists());

    // Target allows arm64, but host is x64: valid platform work is unsupported on this host.
    let with_platform = base.replace(
        "platforms = [\"linux-x64\"]",
        "platforms = [\"linux-x64\", \"linux-arm64\"]",
    );
    fs::remove_file(ws.join("polyorch.toml")).unwrap();
    fs::write(ws.join("polyorch.toml"), with_platform).unwrap();
    let out = run(
        &ws,
        &[
            "build",
            "target:demo",
            "--platform",
            "linux-arm64",
            "--json",
        ],
    );
    let value = terminal_error(&out, 3, "POLYORCH_PLATFORM_UNSUPPORTED_CAPABILITY");
    assert_eq!(value["status"], "failed", "{value}");
    assert!(!ws.join("marker.txt").exists());

    let out = run(
        &ws,
        &["build", "target:demo", "--platform", "nonesuch", "--json"],
    );
    terminal_error(&out, 2, "POLYORCH_CONFIG_UNKNOWN_PLATFORM");
}

#[test]
fn doctor_reports_host_prerequisites_and_target_preflight_failure() {
    let ws = workspace("doctor");
    let base = fs::read_to_string(ws.join("polyorch.toml")).unwrap();
    let out = run(&ws, &["doctor", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    let value: Value = serde_json::from_str(String::from_utf8_lossy(&out.stdout).trim()).unwrap();
    let checks = value["data"]["checks"].as_array().unwrap();
    let host = checks
        .iter()
        .find(|check| check["name"] == "platform-prerequisites")
        .expect("host prerequisite check");
    assert_eq!(host["status"], "ok");
    let detail = host["detail"].as_str().unwrap();
    assert!(detail.contains("libc="), "{detail}");
    assert!(detail.contains("kernel="), "{detail}");

    fs::write(
        ws.join("polyorch.toml"),
        format!("{base}prerequisites = {{ libc = \"glibc\", glibc_min = \"99.0\" }}\n"),
    )
    .unwrap();
    let out = run(&ws, &["doctor", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    let value: Value = serde_json::from_str(String::from_utf8_lossy(&out.stdout).trim()).unwrap();
    let checks = value["data"]["checks"].as_array().unwrap();
    let failed = checks
        .iter()
        .find(|check| check["name"] == "target:demo:prerequisites")
        .expect("target prerequisite doctor check");
    assert_eq!(failed["status"], "fail");
    assert!(failed["hint"].as_str().unwrap().contains("glibc"));
}
