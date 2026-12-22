//! T2A2-7 additive CI exporters: SARIF/JUnit mappings from stable schemas,
//! runDir artifacts, NDJSON remains canonical.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_polyorch")
}

fn ws(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "polyorch-export-{tag}-{}-{}",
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
name = "export-ws"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[tasks.ok]
kind = "copy"
from = "src.txt"
to = "out.txt"
replace = true
env_binding = "dev"
exec_binding = "host"

[tasks.fail]
kind = "exec"
command = ["/bin/sh", "-c", "echo exported-failure >&2; exit 7"]
env_binding = "dev"
exec_binding = "host"
"#,
    )
    .unwrap();
    dir
}

fn run(dir: &Path, args: &[&str]) -> (i32, Vec<Value>, String) {
    let out = Command::new(binary())
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let events: Vec<Value> = stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    (
        out.status.code().unwrap_or(-1),
        events,
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn run_writes_sarif_and_junit_exports_and_keeps_ndjson_canonical() {
    let dir = ws("ok");
    let (code, events, _) = run(
        &dir,
        &[
            "run",
            "task:ok",
            "--json",
            "--diagnostics-format",
            "sarif",
            "--test-report",
            "junit",
        ],
    );
    assert_eq!(code, 0, "{events:?}");
    let finished = events.last().unwrap();
    assert_eq!(finished["type"], "runFinished");
    let run_dir_rel = finished["runDir"].as_str().unwrap().to_string();
    assert!(run_dir_rel.starts_with(".polyorch/runs/r-"));
    let run_dir = dir.join(&run_dir_rel);
    assert!(run_dir.join("events.ndjson").is_file());
    assert!(run_dir.join("diagnostics.sarif").is_file());
    assert!(run_dir.join("test-report.xml").is_file());

    let sarif: Value =
        serde_json::from_str(&fs::read_to_string(run_dir.join("diagnostics.sarif")).unwrap())
            .unwrap();
    assert_eq!(sarif["version"], "2.1.0");
    assert_eq!(sarif["runs"][0]["tool"]["driver"]["name"], "PolyOrch");
    assert!(sarif["runs"][0]["results"].is_array());

    let junit = fs::read_to_string(run_dir.join("test-report.xml")).unwrap();
    assert!(junit.contains(
        "<testsuites name=\"PolyOrch\" tests=\"1\" failures=\"0\" skipped=\"0\" errors=\"0\""
    ));
    assert!(junit.contains("<testcase name=\"ok\" classname=\"copy\""));
    assert!(junit.contains("runId=\"r-") && junit.contains("platform=\"linux-x64\""));

    // Failure exporter carries the diagnostic rule and a JUnit failure element.
    let (code, events, _) = run(
        &dir,
        &[
            "run",
            "task:fail",
            "--json",
            "--diagnostics-format",
            "sarif",
            "--test-report",
            "junit",
        ],
    );
    assert_eq!(code, 1, "{events:?}");
    let finished = events.last().unwrap();
    let fail_run = finished["runDir"].as_str().unwrap().to_string();
    let fail_dir = dir.join(&fail_run);
    let sarif: Value =
        serde_json::from_str(&fs::read_to_string(fail_dir.join("diagnostics.sarif")).unwrap())
            .unwrap();
    let results = sarif["runs"][0]["results"].as_array().unwrap();
    assert!(
        results.iter().any(|r| {
            r["ruleId"] == "POLYORCH_TASK_FAILED"
                && r["level"] == "error"
                && r["message"]["text"].as_str().unwrap().contains("fail")
        }),
        "{results:?}"
    );
    let rules = sarif["runs"][0]["tool"]["driver"]["rules"]
        .as_array()
        .unwrap();
    assert!(rules.iter().any(|r| r["id"] == "POLYORCH_TASK_FAILED"));
    let junit = fs::read_to_string(fail_dir.join("test-report.xml")).unwrap();
    assert!(junit.contains("tests=\"1\" failures=\"1\" skipped=\"0\" errors=\"0\""));
    assert!(junit.contains("<failure "));
    assert!(junit.contains("classname=\"exec\""));

    // Unknown format is rejected before execution with a usage diagnostic.
    let out = Command::new(binary())
        .current_dir(&dir)
        .args(["run", "task:ok", "--json", "--diagnostics-format", "xml"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("POLYORCH_USAGE_INVALID_ARGUMENT"), "{text}");
    let _ = fs::remove_dir_all(&dir);
}
