use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_polyorch")
}

fn base_config(extra: &str) -> String {
    format!(
        r#"[workspace]
name = "parallel-cli-test"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
platform_set = "linux"
env = "dev"
exec = "host"

[platform_sets.linux]
platforms = ["linux-x64"]

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[targets.alpha]
adapter = "process"
manifest = "process.json"

{extra}
"#
    )
}

fn temp_ws(tag: &str, extra: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "polyorch-parallel-policy-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("polyorch.toml"), base_config(extra)).unwrap();
    fs::write(
        dir.join("process.json"),
        "[build]\ncommand = [\"/bin/true\"]\n[clean]\ncommand = [\"/bin/true\"]\n",
    )
    .unwrap();
    dir
}

fn run_env(ws: &Path, args: &[&str], envs: &[(&str, Option<&str>)]) -> (i32, Value, String) {
    let mut cmd = Command::new(binary());
    cmd.current_dir(ws).args(args);
    cmd.env_remove("POLYORCH_JOBS");
    cmd.env_remove("POLYORCH_WORKERS");
    for (k, v) in envs {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    let out: Output = cmd.output().unwrap();
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let value: Value = stdout
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .and_then(|line| serde_json::from_str(line).ok())
        .unwrap_or_else(|| panic!("invalid json: stdout={stdout} stderr={stderr} args={args:?}"));
    (code, value, stderr.to_string())
}

fn diagnostic_codes(v: &Value) -> Vec<String> {
    v["diagnostics"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|d| d["code"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn plan_policy_is_deterministic_and_omits_host_values() {
    let ws = temp_ws("plan", "[parallel]\njobs = 6\nworkers = 3\n");
    let (code, v, _) = run_env(&ws, &["plan", "target:alpha", "--json"], &[]);
    assert_eq!(code, 0, "{v}");
    let parallel = &v["data"]["parallel"];
    assert_eq!(parallel["jobs"], 6);
    assert_eq!(parallel["workers"], 3);
    assert_eq!(parallel["jobsSource"], "config");
    assert_eq!(parallel["workersSource"], "config");
    assert!(parallel.get("effectiveCpus").is_none());
    assert!(parallel.get("memoryGuard").is_none());
    let rendered = v.to_string();
    assert!(!rendered.contains("memoryGuard"));
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn precedence_and_validation_are_enforced_with_exit_two() {
    let ws = temp_ws("precedence", "[parallel]\njobs = 6\nworkers = 1\n");
    let (code, v, _) = run_env(
        &ws,
        &["plan", "target:alpha", "--json"],
        &[("POLYORCH_JOBS", Some("4"))],
    );
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["data"]["parallel"]["jobs"], 4);
    assert_eq!(v["data"]["parallel"]["jobsSource"], "env");
    let (code, v, _) = run_env(
        &ws,
        &["plan", "target:alpha", "--jobs", "2", "--json"],
        &[("POLYORCH_JOBS", Some("4"))],
    );
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["data"]["parallel"]["jobs"], 2);
    assert_eq!(v["data"]["parallel"]["jobsSource"], "cli");

    for args in [
        vec!["plan", "target:alpha", "--jobs", "0", "--json"],
        vec!["plan", "target:alpha", "--jobs", "257", "--json"],
        vec!["plan", "target:alpha", "--jobs", "many", "--json"],
        vec![
            "plan",
            "target:alpha",
            "--jobs",
            "2",
            "--workers",
            "3",
            "--json",
        ],
    ] {
        let (code, v, _) = run_env(&ws, &args, &[]);
        assert_eq!(code, 2, "args={args:?} out={v}");
        assert!(
            diagnostic_codes(&v).contains(&"POLYORCH_USAGE_INVALID_ARGUMENT".to_string()),
            "args={args:?} out={v}"
        );
    }
    let (code, v, _) = run_env(
        &ws,
        &["plan", "target:alpha", "--json"],
        &[("POLYORCH_JOBS", Some("many"))],
    );
    assert_eq!(code, 2, "{v}");
    assert!(diagnostic_codes(&v).contains(&"POLYORCH_USAGE_INVALID_ARGUMENT".to_string()));
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn parallel_section_change_keeps_lock_fresh_but_resolution_change_stales() {
    let ws = temp_ws("lock", "[parallel]\njobs = 2\nworkers = 1\n");
    let (code, v, _) = run_env(&ws, &["clean", "target:alpha", "--json"], &[]);
    assert_eq!(code, 0, "{v}");
    assert!(ws.join("polyorch.lock").is_file());
    let (code, v, _) = run_env(&ws, &["clean", "target:alpha", "--locked", "--json"], &[]);
    assert_eq!(code, 0, "{v}");

    // Changing execution policy must not stale the resolution lock.
    fs::write(
        ws.join("polyorch.toml"),
        base_config("[parallel]\njobs = 4\nworkers = 2\n"),
    )
    .unwrap();
    let (code, v, _) = run_env(&ws, &["clean", "target:alpha", "--locked", "--json"], &[]);
    assert_eq!(code, 0, "{v}");

    // Changing resolution-affecting config still stales the lock.
    let mut changed = base_config("[parallel]\njobs = 4\nworkers = 2\n");
    changed = changed.replace("parallel-cli-test", "parallel-cli-test-renamed");
    fs::write(ws.join("polyorch.toml"), changed).unwrap();
    let (code, v, _) = run_env(&ws, &["clean", "target:alpha", "--locked", "--json"], &[]);
    assert_eq!(code, 2, "{v}");
    assert!(diagnostic_codes(&v).contains(&"POLYORCH_LOCK_INPUT_DIGEST_MISMATCH".to_string()));
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn run_runtime_observation_reaches_events_and_provenance() {
    let ws = temp_ws("runtime", "[parallel]\njobs = 3\nworkers = 1\n");
    // Make the target a real no-op build so runStarted/provenance are emitted.
    fs::write(
        ws.join("process.json"),
        "[build]\ncommand = [\"/bin/true\"]\n[clean]\ncommand = [\"/bin/true\"]\n",
    )
    .unwrap();
    let out = Command::new(binary())
        .current_dir(&ws)
        .args(["build", "target:alpha", "--json"])
        .env_remove("POLYORCH_JOBS")
        .env_remove("POLYORCH_WORKERS")
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let events: Vec<Value> = stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let run_started = events
        .iter()
        .find(|e| e["type"] == "runStarted")
        .expect("runStarted");
    assert_eq!(run_started["parallel"]["jobs"], 3, "{run_started}");
    assert_eq!(run_started["parallel"]["workers"], 1, "{run_started}");
    assert_eq!(
        run_started["parallel"]["jobsSource"], "config",
        "{run_started}"
    );
    assert!(run_started["parallel"]["effectiveCpus"].as_u64().unwrap() >= 1);
    assert!(run_started["parallel"]["memoryGuard"]["status"].is_string());
    let finished = events.last().unwrap();
    assert_eq!(finished["status"], "success", "{finished}");
    let run_dir = finished["runDir"].as_str().unwrap();
    let prov: Value = serde_json::from_str(
        &fs::read_to_string(ws.join(run_dir).join("provenance.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(prov["parallel"]["jobs"], 3, "{prov}");
    assert_eq!(prov["parallel"]["workers"], 1, "{prov}");
    let _ = fs::remove_dir_all(&ws);
}
