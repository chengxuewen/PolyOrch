//! T2A2-4 parallel scheduler CLI contracts: --jobs, keep-going dependents,
//! conflict/exclusive serialization, log isolation, and flag bounds.

use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_polyorch")
}

fn ws(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "polyorch-sched-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("polyorch.toml"),
        r#"[workspace]
name = "sched-ws"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[tasks.one]
kind = "exec"
command = ["/bin/sh", "-c", "sleep 0.4; printf one > one.txt"]
outputs = ["one.txt"]
env_binding = "dev"
exec_binding = "host"

[tasks.two]
kind = "exec"
command = ["/bin/sh", "-c", "sleep 0.4; printf two > two.txt"]
outputs = ["two.txt"]
env_binding = "dev"
exec_binding = "host"

[tasks.all_parallel]
kind = "group"
needs = ["task:one", "task:two"]

[tasks.serial_a]
kind = "exec"
command = ["/bin/sh", "-c", "sleep 0.2; printf a >> serial.log"]
outputs = ["serial_a.txt"]
exclusive = true
env_binding = "dev"
exec_binding = "host"

[tasks.serial_b]
kind = "exec"
command = ["/bin/sh", "-c", "sleep 0.2; printf b >> serial.log"]
outputs = ["serial_b.txt"]
exclusive = true
env_binding = "dev"
exec_binding = "host"

[tasks.serial_all]
kind = "group"
needs = ["task:serial_a", "task:serial_b"]

[tasks.root_fail]
kind = "exec"
command = ["/bin/sh", "-c", "echo boom >&2; exit 5"]
outputs = ["fail.txt"]
env_binding = "dev"
exec_binding = "host"

[tasks.dependent]
kind = "exec"
command = ["/bin/sh", "-c", "printf dep > dependent.txt"]
outputs = ["dependent.txt"]
needs = ["task:root_fail"]
env_binding = "dev"
exec_binding = "host"

[tasks.independent]
kind = "exec"
command = ["/bin/sh", "-c", "sleep 0.05; printf ok > independent.txt"]
outputs = ["independent.txt"]
env_binding = "dev"
exec_binding = "host"

[tasks.keep_all]
kind = "group"
needs = ["task:root_fail", "task:dependent", "task:independent"]
"#,
    )
    .unwrap();
    dir
}

fn run(ws: &PathBuf, args: &[&str]) -> (i32, String, String, Duration) {
    let started = Instant::now();
    let out = Command::new(binary())
        .current_dir(ws)
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        started.elapsed(),
    )
}

fn events(stdout: &str) -> Vec<Value> {
    stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[test]
fn jobs_parallelizes_independent_tasks_and_serializes_exclusive_tasks() {
    let dir = ws("parallel");
    let (code, stdout, stderr, elapsed) =
        run(&dir, &["run", "task:all_parallel", "--jobs", "2", "--json"]);
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    assert_eq!(fs::read_to_string(dir.join("one.txt")).unwrap(), "one");
    assert_eq!(fs::read_to_string(dir.join("two.txt")).unwrap(), "two");
    assert!(
        elapsed < Duration::from_millis(780),
        "independent tasks did not run concurrently: {elapsed:?}\n{stdout}"
    );

    // Per-task event blocks are contiguous (logs never interleave across tasks).
    let evs = events(&stdout);
    assert_eq!(evs.last().unwrap()["type"], "runFinished");
    let mut seen_tasks = Vec::new();
    let mut open_task: Option<String> = None;
    for ev in &evs {
        let Some(tid) = ev.get("taskId").and_then(Value::as_str) else {
            continue;
        };
        match ev["type"].as_str().unwrap() {
            "taskStarted" => {
                assert!(open_task.is_none(), "interleaved taskStarted before finish");
                open_task = Some(tid.to_string());
                seen_tasks.push(tid.to_string());
            }
            "taskFinished" => {
                assert_eq!(open_task.as_deref(), Some(tid));
                open_task = None;
            }
            _ => {
                assert_eq!(open_task.as_deref(), Some(tid));
            }
        }
    }
    assert!(open_task.is_none());
    assert!(seen_tasks.contains(&"one".to_string()));
    assert!(seen_tasks.contains(&"two".to_string()));

    // Exclusive tasks are serialized even with --jobs 2.
    let (code, stdout, _stderr, elapsed) =
        run(&dir, &["run", "task:serial_all", "--jobs", "2", "--json"]);
    assert_eq!(code, 0, "{stdout}");
    assert_eq!(fs::read_to_string(dir.join("serial.log")).unwrap().len(), 2);
    assert!(
        elapsed >= Duration::from_millis(380),
        "exclusive tasks overlapped: {elapsed:?}"
    );

    // Usage/bound behavior: 0 and >256 rejected, keep-going accepted.
    let (code, stdout, _stderr, _) =
        run(&dir, &["run", "task:all_parallel", "--jobs", "0", "--json"]);
    assert_eq!(code, 2);
    assert!(
        stdout.contains("POLYORCH_USAGE_INVALID_ARGUMENT"),
        "{stdout}"
    );
    let (code, stdout, _stderr, _) = run(
        &dir,
        &["run", "task:all_parallel", "--jobs", "257", "--json"],
    );
    assert_eq!(code, 2);
    assert!(
        stdout.contains("POLYORCH_USAGE_INVALID_ARGUMENT"),
        "{stdout}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn keep_going_continues_independent_and_skips_failed_dependents() {
    let dir = ws("keepgoing");
    let (code, stdout, stderr, _) = run(
        &dir,
        &[
            "run",
            "task:keep_all",
            "--jobs",
            "2",
            "--keep-going",
            "--json",
        ],
    );
    assert_eq!(code, 1, "stdout={stdout} stderr={stderr}");
    assert_eq!(
        fs::read_to_string(dir.join("independent.txt")).unwrap(),
        "ok"
    );
    assert!(!dir.join("dependent.txt").exists());
    let evs = events(&stdout);
    let finished = evs.last().unwrap();
    assert_eq!(finished["type"], "runFinished");
    assert_eq!(finished["status"], "failed");
    assert_eq!(finished["exitCode"], 1);
    assert!(
        finished["counts"]["failed"].as_u64().unwrap() >= 1,
        "{finished}"
    );
    assert!(
        finished["counts"]["skipped"].as_u64().unwrap() >= 1,
        "{finished}"
    );
    let diags = finished["diagnostics"].as_array().unwrap();
    assert!(diags.iter().any(|d| d["code"] == "POLYORCH_TASK_SKIPPED"
        && d["message"].as_str().unwrap().contains("dependent")));
    assert!(evs.iter().any(|e| e["type"] == "taskFinished"
        && e["taskId"] == "dependent"
        && e["status"] == "skipped"));
    assert!(evs.iter().any(|e| e["type"] == "taskFinished"
        && e["taskId"] == "root_fail"
        && e["status"] == "failed"));

    // Without --keep-going, fail-fast stops after the failed root and never runs its dependent.
    let (code, stdout, _stderr, _) = run(&dir, &["run", "task:dependent", "--jobs", "2", "--json"]);
    assert_eq!(code, 1, "{stdout}");
    assert!(!dir.join("dependent.txt").exists());
    let _ = fs::remove_dir_all(&dir);
}
