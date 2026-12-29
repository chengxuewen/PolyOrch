//! G1a review regression coverage: providers, lock inputs, skips, native tasks,
//! script timeout, cancel, env precedence, release guard, provenance/events, fs leaf.

use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_polyorch")
}

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn copy_dir(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for e in fs::read_dir(src).unwrap() {
        let e = e.unwrap();
        let from = e.path();
        let to = dst.join(e.file_name());
        if from.is_dir() {
            copy_dir(&from, &to);
        } else {
            fs::copy(&from, &to).unwrap();
        }
    }
}

fn fixture(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!(
        "polyorch-g1a-{tag}-{}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        n
    ));
    copy_dir(&repo().join("tests/fixtures/workspace-min"), &base);
    base
}

fn auto_fake_pixi_path(dir: &Path) -> String {
    let name = dir
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "workspace".into());
    let base = std::env::temp_dir().join(format!("polyorch-autopixi-{name}"));
    let pixi = base.join("pixi");
    write_executable(
        &pixi,
        "#!/bin/sh\nif [ \"$1\" = \"install\" ]; then\n  /bin/mkdir -p .pixi/envs/default/bin\n  if [ -d .env-tools ]; then /bin/cp .env-tools/* .pixi/envs/default/bin/ 2>/dev/null || true; /bin/chmod +x .pixi/envs/default/bin/* 2>/dev/null || true; fi\nfi\nif [ \"$1\" = \"shell-hook\" ]; then\n  printf '{\"environment_variables\":{},\"activation_scripts\":[]}\n'\nfi\nexit 0\n",
    );
    let host_path = std::env::var("PATH").unwrap_or_default();
    format!("{}:{host_path}", base.display())
}

fn host_path_without_pixi() -> String {
    std::env::var("PATH")
        .unwrap_or_default()
        .split(':')
        .filter(|dir| !dir.is_empty() && !Path::new(dir).join("pixi").is_file())
        .collect::<Vec<_>>()
        .join(":")
}

fn run_env(dir: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(binary());
    cmd.current_dir(dir).args(args);
    cmd.env_remove("POLYORCH_DEV_SOURCE");
    if !envs.iter().any(|(k, _)| *k == "PATH") {
        cmd.env("PATH", auto_fake_pixi_path(dir));
    }
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

fn run(dir: &Path, args: &[&str]) -> Output {
    run_env(dir, args, &[])
}

fn json_lines(out: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn query_json(out: &Output) -> Value {
    serde_json::from_str(String::from_utf8_lossy(&out.stdout).trim()).unwrap()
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

fn path_with_fake_pixi(root: &Path) -> (String, PathBuf) {
    let bin = root.join("fakebin");
    let trace = root.join("pixi.trace");
    write_executable(
        &bin.join("pixi"),
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nif [ \"$1\" = \"install\" ]; then\n  mkdir -p .pixi/envs/default/bin\nfi\nif [ \"$1\" = \"shell-hook\" ]; then\n  printf '{{\"environment_variables\":{{}},\"activation_scripts\":[]}}\\n'\nfi\nexit 0\n",
            trace.display()
        ),
    );
    let host_path = std::env::var("PATH").unwrap_or_default();
    (format!("{}:{host_path}", bin.display()), trace)
}

fn append_config(ws: &Path, text: &str) {
    let path = ws.join("polyorch.toml");
    let mut current = fs::read_to_string(&path).unwrap();
    current.push_str(text);
    fs::write(path, current).unwrap();
}

fn replace_config(ws: &Path, from: &str, to: &str) {
    let path = ws.join("polyorch.toml");
    let current = fs::read_to_string(&path).unwrap();
    assert!(current.contains(from), "config missing pattern: {from}");
    fs::write(path, current.replace(from, to)).unwrap();
}

fn assert_event_stream(out: &Output, expect_final: &str) -> Vec<Value> {
    let code = out.status.code().unwrap_or(-1);
    let lines = json_lines(out);
    assert!(!lines.is_empty(), "no events");
    let first = &lines[0];
    if first["type"] == "runFinished" {
        assert_eq!(lines.len(), 1);
    } else {
        assert_eq!(first["type"], "runStarted", "{first}");
    }
    let last = lines.last().unwrap();
    assert_eq!(last["type"], "runFinished", "{last}");
    assert_eq!(last["exitCode"], code, "{last}");
    assert_eq!(last["status"], expect_final, "{last}");
    let mut prev = 0u64;
    for ev in &lines {
        let seq = ev["seq"].as_u64().unwrap();
        assert!(seq > prev, "seq not monotonic: {seq} <= {prev}");
        prev = seq;
        assert!(ev["timestamp"].as_str().unwrap().ends_with('Z'));
    }
    lines
}

fn latest_provenance(ws: &Path) -> Value {
    let runs = ws.join(".polyorch/runs");
    let mut dirs: Vec<PathBuf> = fs::read_dir(&runs)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    dirs.sort();
    let last = dirs.last().unwrap();
    serde_json::from_str(&fs::read_to_string(last.join("provenance.json")).unwrap()).unwrap()
}

#[test]
fn providers_env_install_events_and_lock_modes() {
    let ws = fixture("providers");
    let (path, trace) = path_with_fake_pixi(&ws);
    let path_env = [("PATH", path.as_str())];

    let out = run_env(&ws, &["env", "install", "--json"], &path_env);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let lines = assert_event_stream(&out, "success");
    assert_eq!(lines[0]["type"], "runStarted");
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(trace_text.contains("install --locked --manifest-path pixi.toml --environment default"));
    let run_dir = lines.last().unwrap()["runDir"].as_str().unwrap();
    let events_text = fs::read_to_string(ws.join(run_dir).join("events.ndjson")).unwrap();
    assert_eq!(events_text.trim().lines().count(), lines.len());
    assert!(ws.join("polyorch.lock").is_file());

    // --locked reuses complete state and never rewrites the lock or invokes pixi.
    let lock_before = fs::read(ws.join("polyorch.lock")).unwrap();
    let trace_before_reuse = fs::read_to_string(&trace).unwrap().lines().count();
    let out = run_env(&ws, &["env", "install", "--locked", "--json"], &path_env);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_event_stream(&out, "success");
    assert_eq!(
        fs::read_to_string(&trace).unwrap().lines().count(),
        trace_before_reuse
    );
    assert_eq!(lock_before, fs::read(ws.join("polyorch.lock")).unwrap());

    // --frozen only verifies, never invokes pixi (fresh workspace has no prefix).
    let _ = fs::remove_dir_all(ws.join(".pixi"));
    let trace_lines = fs::read_to_string(&trace).unwrap().lines().count();
    let out = run_env(&ws, &["env", "install", "--frozen", "--json"], &path_env);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let lines = assert_event_stream(&out, "validation_failed");
    let diags = lines.last().unwrap()["diagnostics"].as_array().unwrap();
    assert!(diags
        .iter()
        .any(|d| d["code"] == "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"));
    assert_eq!(
        trace_lines,
        fs::read_to_string(&trace).unwrap().lines().count()
    );

    // An empty recreated prefix is not complete and must fail frozen verification.
    fs::create_dir_all(ws.join(".pixi/envs/default")).unwrap();
    let out = run_env(&ws, &["env", "install", "--frozen", "--json"], &path_env);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert_eq!(
        trace_lines,
        fs::read_to_string(&trace).unwrap().lines().count()
    );
    // Re-materialize via default, then frozen succeeds without invoking pixi.
    fs::remove_dir_all(ws.join(".pixi")).unwrap();
    let out = run_env(&ws, &["env", "install", "--json"], &path_env);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let trace_lines = fs::read_to_string(&trace).unwrap().lines().count();
    let out = run_env(&ws, &["env", "install", "--frozen", "--json"], &path_env);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_event_stream(&out, "success");
    assert_eq!(
        trace_lines,
        fs::read_to_string(&trace).unwrap().lines().count()
    );

    // Corrupt pixi.lock fails validation.
    let lock_copy = fs::read(ws.join("pixi.lock")).unwrap();
    fs::write(ws.join("pixi.lock"), "bad: [").unwrap();
    let out = run_env(&ws, &["env", "install", "--locked", "--json"], &path_env);
    assert_eq!(out.status.code(), Some(2));
    let lines = assert_event_stream(&out, "validation_failed");
    assert!(lines.last().unwrap()["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_PROVIDER_PIXI_LOCK_INVALID"));
    fs::write(ws.join("pixi.lock"), lock_copy).unwrap();

    // Missing polyorch.lock under --locked fails.
    fs::remove_file(ws.join("polyorch.lock")).unwrap();
    let out = run_env(&ws, &["env", "install", "--locked", "--json"], &path_env);
    assert_eq!(out.status.code(), Some(2));
    let lines = assert_event_stream(&out, "validation_failed");
    assert!(lines.last().unwrap()["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_LOCK_MISSING"));

    // System provider is rejected under --frozen.
    let ws2 = fixture("system-frozen");
    replace_config(
        &ws2,
        "[env.dev]\nprovider = \"pixi\"\nmanifest = \"pixi.toml\"\nlockfile = \"pixi.lock\"\nenvironment = \"default\"",
        "[env.dev]\nprovider = \"system\"",
    );
    let out = run(&ws2, &["env", "install", "--frozen", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    let lines = assert_event_stream(&out, "validation_failed");
    assert!(lines.last().unwrap()["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_FROZEN_PROVIDER_NOT_VERIFIABLE"));
}

#[test]
fn lock_native_inputs_multi_platform_and_drift() {
    let ws = fixture("lock");
    let out = run(&ws, &["run", "task:copy_assets", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let lock_before = fs::read(ws.join("polyorch.lock")).unwrap();
    let lock_val: Value = serde_json::from_slice(&lock_before).unwrap();
    assert!(lock_val["inputDigests"]["nativeIdentities"]["cargo"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
    assert!(lock_val["inputDigests"]["nativeIdentities"]["cmake"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
    assert!(lock_val["inputDigests"]["nativeLocks"]["crates/host/Cargo.lock"].is_string());
    assert!(lock_val["inputDigests"]["nativeLocks"]["crates/host/Cargo.toml"].is_string());
    assert!(lock_val["platforms"]["linux-x64"].is_object());

    let _ = fs::remove_dir_all(ws.join("out"));
    let out = run(&ws, &["run", "task:copy_assets", "--locked", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(lock_before, fs::read(ws.join("polyorch.lock")).unwrap());

    // Native manifest drift invalidates locked/frozen.
    let manifest = ws.join("crates/host/Cargo.toml");
    let original_manifest = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, format!("{original_manifest}\n# drift\n")).unwrap();
    for mode in ["--locked", "--frozen"] {
        let out = run(&ws, &["run", "task:copy_assets", mode, "--json"]);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        let lines = assert_event_stream(&out, "validation_failed");
        assert!(lines.last().unwrap()["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "POLYORCH_LOCK_INPUT_DIGEST_MISMATCH"));
    }
    fs::write(&manifest, original_manifest).unwrap();

    // Cargo.lock drift invalidates.
    let cargo_lock = ws.join("crates/host/Cargo.lock");
    let original_cargo_lock = fs::read_to_string(&cargo_lock).unwrap();
    fs::write(&cargo_lock, format!("{original_cargo_lock}\n# drift\n")).unwrap();
    let out = run(&ws, &["run", "task:copy_assets", "--locked", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    fs::write(&cargo_lock, original_cargo_lock).unwrap();

    // CMake preset drift invalidates.
    let presets = ws.join("native/CMakePresets.json");
    let original_presets = fs::read_to_string(&presets).unwrap();
    fs::write(&presets, format!("{original_presets}\n")).unwrap();
    let out = run(&ws, &["run", "task:copy_assets", "--frozen", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    fs::write(&presets, original_presets).unwrap();

    // Declared platform slices are all stored and stable across selectors.
    replace_config(
        &ws,
        "platforms = [\"linux-x64\"]",
        "platforms = [\"linux-x64\", \"linux-arm64\"]",
    );
    append_config(
        &ws,
        "\n[tasks.copy_more]\nkind = \"copy\"\nfrom = [\"frontend/dist/\"]\nto = \"out/more/\"\n",
    );
    let _ = fs::remove_file(ws.join("polyorch.lock"));
    let _ = fs::remove_dir_all(ws.join("out"));
    let out = run(&ws, &["run", "task:copy_assets", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let lock_text = fs::read_to_string(ws.join("polyorch.lock")).unwrap();
    let lock_val: Value = serde_json::from_str(&lock_text).unwrap();
    assert!(lock_val["platforms"]["linux-x64"].is_object());
    assert!(lock_val["platforms"]["linux-arm64"].is_object());
    let _ = fs::remove_dir_all(ws.join("out"));
    let out = run(&ws, &["run", "task:copy_more", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(
        lock_text,
        fs::read_to_string(ws.join("polyorch.lock")).unwrap()
    );
}

#[test]
fn platform_skip_exit_codes_and_native_tasks() {
    let ws = fixture("skip");
    append_config(
        &ws,
        "\n[tasks.platform_only]\nkind = \"copy\"\nfrom = [\"frontend/dist/\"]\nto = \"out/other/\"\nplatforms = [\"macos-arm64\"]\n",
    );
    let out = run(&ws, &["run", "task:platform_only", "--json"]);
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let lines = assert_event_stream(&out, "skipped");
    let last = lines.last().unwrap();
    assert_eq!(last["status"], "skipped");
    assert_eq!(last["exitCode"], 3);
    assert!(last["counts"]["skipped"].as_u64().unwrap() >= 1);
    assert!(last["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_TASK_SKIPPED"));

    let out = run(
        &ws,
        &[
            "run",
            "task:copy_assets",
            "--platform",
            "nonesuch",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(2));
    let lines = assert_event_stream(&out, "validation_failed");
    assert!(lines.last().unwrap()["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_CONFIG_UNKNOWN_PLATFORM"));

    // Partial skip after an executed task => success_with_skips exit 0.
    append_config(
        &ws,
        "\n[tasks.partial]\nkind = \"group\"\nneeds = [\"task:copy_assets\", \"task:platform_only\"]\n",
    );
    let out = run(&ws, &["run", "task:partial", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let lines = assert_event_stream(&out, "success_with_skips");
    assert!(lines.last().unwrap()["counts"]["skipped"].as_u64().unwrap() >= 1);
    assert!(ws.join("out/www/app.js").is_file());

    // Native task dispatches through the target adapter and includes target node in plan.
    let proc = ws.join("proc.toml");
    fs::write(
        &proc,
        "[build]\ncommand = [\"/bin/sh\", \"-c\", \"printf ran > native_marker.txt\"]\n\n[test]\ncommand = [\"/bin/sh\", \"-c\", \"exit 7\"]\n",
    )
    .unwrap();
    append_config(
        &ws,
        "\n[targets.proc]\nadapter = \"process\"\nmanifest = \"proc.toml\"\n\n[tasks.native_run]\nkind = \"native\"\ntarget = \"proc\"\nverb = \"build\"\noutputs = [\"native_marker.txt\"]\n\n[tasks.native_fail]\nkind = \"native\"\ntarget = \"proc\"\nverb = \"test\"\n",
    );
    let out = run(&ws, &["plan", "task:native_run", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let v = query_json(&out);
    let steps = v["data"]["steps"].as_array().unwrap();
    assert!(steps.iter().any(|s| s == "target:proc#build"), "{v}");
    let out = run(&ws, &["run", "task:native_run", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_event_stream(&out, "success");
    assert_eq!(
        fs::read_to_string(ws.join("native_marker.txt")).unwrap(),
        "ran"
    );

    let out = run(&ws, &["run", "task:native_fail", "--json"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let lines = assert_event_stream(&out, "failed");
    assert!(lines
        .iter()
        .any(|e| e["type"] == "taskFinished" && e["status"] == "failed"));
}

#[test]
fn script_timeout_provenance_events_and_logs() {
    let ws = fixture("script");
    fs::write(ws.join("tools/hang.js"), "while (true) {}\n").unwrap();
    append_config(
        &ws,
        "\n[tasks.hang]\nkind = \"exec\"\nscript = \"tools/hang.js\"\nruntime = \"js\"\ntimeout = \"100ms\"\nlimits = { time = \"10s\" }\n",
    );
    let started = Instant::now();
    let out = run(&ws, &["run", "task:hang", "--json"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(started.elapsed() < Duration::from_secs(5));
    let lines = assert_event_stream(&out, "timed_out");
    assert!(lines.iter().any(|e| e["type"] == "taskFinished"
        && e["taskId"] == "hang"
        && e["status"] == "timed_out"));
    assert!(lines.last().unwrap()["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_TASK_TIMEOUT"));

    // Real input/output digests and event/log files.
    let ws = fixture("provenance");
    replace_config(&ws, "needs = [\"target:cpp_core#build\"]\n", "");
    let out = run(&ws, &["run", "task:gen_bindings", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let lines = assert_event_stream(&out, "success");
    assert!(lines.iter().any(|e| e["type"] == "taskLog"
        && e["taskId"] == "gen_bindings"
        && e["text"].as_str().unwrap().contains("generated bindings")));
    let run_dir_rel = lines.last().unwrap()["runDir"].as_str().unwrap();
    let run_dir = ws.join(run_dir_rel);
    let events_file = fs::read_to_string(run_dir.join("events.ndjson")).unwrap();
    assert_eq!(events_file.trim().lines().count(), lines.len());
    let prov = latest_provenance(&ws);
    assert_eq!(prov["schemaVersion"], 1);
    assert_eq!(prov["run"]["status"], "success");
    assert_eq!(prov["source"]["dirty"], false);
    let task = prov["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["taskId"] == "gen_bindings")
        .unwrap();
    let inputs1 = task["inputsDigest"].as_str().unwrap().to_string();
    let outputs1 = task["outputsDigest"].as_str().unwrap().to_string();
    assert!(inputs1.starts_with("sha256:"));
    assert!(outputs1.starts_with("sha256:"));
    assert_eq!(task["artifacts"][0]["classification"], "core-computed");
    assert!(task["artifacts"][0]["digest"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
    assert!(task["script"]["digest"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));

    // Permissions and monotonic events.
    assert_eq!(
        fs::metadata(&run_dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
    for name in ["events.ndjson", "provenance.json"] {
        assert_eq!(
            fs::metadata(run_dir.join(name))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
    for entry in fs::read_dir(run_dir.join("logs")).unwrap() {
        let path = entry.unwrap().path();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    // Changing an input changes input/output digests on the next run.
    fs::write(ws.join("idl/schema.idl"), "struct Bindings { long v2; };\n").unwrap();
    let out = run(&ws, &["run", "task:gen_bindings", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let prov2 = latest_provenance(&ws);
    let task2 = prov2["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["taskId"] == "gen_bindings")
        .unwrap();
    assert_ne!(inputs1, task2["inputsDigest"].as_str().unwrap());
    assert_ne!(outputs1, task2["outputsDigest"].as_str().unwrap());
}

#[test]
fn exec_env_precedence_redaction_missing_and_cancel() {
    let ws = fixture("envprec");
    replace_config(
        &ws,
        "[env.dev]\nprovider = \"pixi\"\nmanifest = \"pixi.toml\"\nlockfile = \"pixi.lock\"\nenvironment = \"default\"",
        "[env.dev]\nprovider = \"system\"",
    );
    append_config(
        &ws,
        "\n[tasks.probe_env]\nkind = \"exec\"\ncommand = [\"/bin/sh\", \"-c\", \"echo \\\"out:$PASS_VAR:$SECRET_VAL:$LITERAL\\\"; echo \\\"$SECRET_VAL\\\"\" ]\npass_env = [\"PASS_VAR\"]\nsecrets = [\"SECRET_VAL\"]\nenv = { PASS_VAR = \"literal-wins\", LITERAL = \"lit\" }\noutputs = [\"out.txt\"]\n\n[tasks.missing_pass]\nkind = \"exec\"\ncommand = [\"/bin/true\"]\npass_env = [\"MISSING_VAR_XYZ\"]\n\n[tasks.missing_secret]\nkind = \"exec\"\ncommand = [\"/bin/true\"]\nsecrets = [\"MISSING_SECRET_XYZ\"]\n",
    );
    let out = run_env(
        &ws,
        &["run", "task:probe_env", "--json"],
        &[
            ("PASS_VAR", "from-pass"),
            ("SECRET_VAL", "supersecret-value"),
        ],
    );
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let lines = assert_event_stream(&out, "success");
    let all_stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(!all_stdout.contains("supersecret-value"));
    assert!(all_stdout.contains("literal-wins:<redacted:SECRET_VAL>:lit"));
    assert!(all_stdout.contains("<redacted:SECRET_VAL>"));
    let run_dir = ws.join(lines.last().unwrap()["runDir"].as_str().unwrap());
    let log_text = fs::read_to_string(run_dir.join("logs/probe_env.stdout.log")).unwrap();
    assert!(!log_text.contains("supersecret-value"));
    assert!(log_text.contains("<redacted:SECRET_VAL>"));
    assert!(log_text.contains("literal-wins"));

    let out = run(&ws, &["run", "task:missing_pass", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let lines = assert_event_stream(&out, "validation_failed");
    assert!(lines.last().unwrap()["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_TASK_PASS_ENV_MISSING"));

    let out = run(&ws, &["run", "task:missing_secret", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let lines = assert_event_stream(&out, "validation_failed");
    assert!(lines.last().unwrap()["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_TASK_SECRET_MISSING"));

    // SIGINT cancellation maps to cancelled exit 1 and kills the task.
    append_config(
        &ws,
        "\n[tasks.sleepy]\nkind = \"exec\"\ncommand = [\"/bin/sh\", \"-c\", \"sleep 30\"]\n",
    );
    let child = Command::new(binary())
        .current_dir(&ws)
        .env_remove("POLYORCH_DEV_SOURCE")
        .args(["run", "task:sleepy", "--json"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(900));
    let pid = child.id().to_string();
    let _ = Command::new("kill").args(["-INT", &pid]).status();
    let started = Instant::now();
    let out = child.wait_with_output().unwrap();
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let lines = assert_event_stream(&out, "cancelled");
    assert!(lines.last().unwrap()["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_TASK_CANCELLED"));
}

#[test]
fn git_release_guard_and_dev_override_matrix() {
    let ws = fixture("git");
    // Generate the lock before initializing git so all inputs are tracked.
    let out = run(&ws, &["run", "task:copy_assets", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let _ = fs::remove_dir_all(ws.join("out"));
    let _ = fs::remove_dir_all(ws.join(".polyorch"));
    let _ = fs::remove_dir_all(ws.join(".pixi"));
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(&ws)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?} failed");
    };
    git(&["init", "-q"]);
    git(&["config", "user.email", "test@example.com"]);
    git(&["config", "user.name", "Test"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "init"]);
    git(&["tag", "v0.1.0"]);

    let out = run(&ws, &["run", "task:copy_assets", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let prov = latest_provenance(&ws);
    assert_eq!(prov["source"]["origin"], "release", "{prov}");
    assert_eq!(prov["source"]["dirty"], false);
    assert_eq!(prov["source"]["commit"].as_str().unwrap().len(), 40);

    // Dirty tracked source warns and downgrades provenance instead of blocking.
    let _ = fs::remove_dir_all(ws.join("out"));
    let readme = ws.join("README.md");
    let original = fs::read_to_string(&readme).unwrap();
    fs::write(&readme, format!("{original}\ndirty\n")).unwrap();
    let out = run(&ws, &["run", "task:copy_assets", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let lines = assert_event_stream(&out, "success");
    assert!(lines.last().unwrap()["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_RELEASE_DIRTY_WORKTREE" && d["severity"] == "warning"));
    let prov = latest_provenance(&ws);
    assert_eq!(prov["source"]["origin"], "dev", "{prov}");
    assert_eq!(prov["source"]["dirty"], true);
    fs::write(&readme, original).unwrap();

    // Untracked non-ignored file also warns and runs.
    let _ = fs::remove_dir_all(ws.join("out"));
    fs::write(ws.join("untracked.txt"), "x").unwrap();
    let out = run(&ws, &["run", "task:copy_assets", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let lines = assert_event_stream(&out, "success");
    assert!(lines.last().unwrap()["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_RELEASE_UNTRACKED_FILE" && d["severity"] == "warning"));
    let prov = latest_provenance(&ws);
    assert_eq!(prov["source"]["origin"], "dev", "{prov}");
    assert_eq!(prov["source"]["dirty"], true);
    fs::remove_file(ws.join("untracked.txt")).unwrap();

    // Dev override is allowed in default mode and marks provenance dev.
    let _ = fs::remove_dir_all(ws.join("out"));
    let out = run(
        &ws,
        &[
            "run",
            "task:copy_assets",
            "--source",
            "/tmp/local-polyorch",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let prov = latest_provenance(&ws);
    assert_eq!(prov["source"]["origin"], "dev", "{prov}");
    assert_eq!(prov["source"]["dirty"], false);
    assert_eq!(prov["source"]["commit"].as_str().unwrap().len(), 40);

    // Local override file precedence + rejection under locked/frozen.
    fs::write(ws.join(".polyorch.local.toml"), "source = \"/tmp/local\"\n").unwrap();
    let out = run(&ws, &["run", "task:copy_assets", "--locked", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let lines = assert_event_stream(&out, "validation_failed");
    assert!(lines.last().unwrap()["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_FROZEN_DEV_OVERRIDE_REJECTED"));
    fs::remove_file(ws.join(".polyorch.local.toml")).unwrap();

    let out = run_env(
        &ws,
        &["run", "task:copy_assets", "--frozen", "--json"],
        &[("POLYORCH_DEV_SOURCE", "/tmp/local")],
    );
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let lines = assert_event_stream(&out, "validation_failed");
    assert!(lines.last().unwrap()["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_FROZEN_DEV_OVERRIDE_REJECTED"));

    // Closed local override schema rejects unknown keys.
    fs::write(
        ws.join(".polyorch.local.toml"),
        "source = \"/tmp/local\"\nextra = 1\n",
    )
    .unwrap();
    let out = run(&ws, &["run", "task:copy_assets", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let lines = assert_event_stream(&out, "validation_failed");
    assert!(lines.last().unwrap()["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_CONFIG_UNKNOWN_KEY"));
}

#[test]
fn leaf_fs_exclude_and_query_schema_shapes() {
    let ws = fixture("query");
    fs::write(ws.join("frontend/dist/app.js.map"), "map").unwrap();
    let out = run(
        &ws,
        &[
            "fs",
            "copy",
            "--from",
            "frontend/dist/",
            "--to",
            "out/leaf/",
            "--exclude",
            "**/*.map",
            "--exclude",
            "*.tmp",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let v = query_json(&out);
    assert_eq!(v["command"], "fs-copy");
    assert!(v["data"]["from"].is_array());
    assert!(v["data"]["to"].is_string());
    assert!(v["data"].get("exclude").is_none());
    assert!(ws.join("out/leaf/app.js").is_file());
    assert!(!ws.join("out/leaf/app.js.map").exists());

    let out = run(
        &ws,
        &[
            "fs",
            "copy",
            "--from",
            "frontend/dist/",
            "--to",
            "out/bad/",
            "--exclude",
            "/absolute",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let v = query_json(&out);
    assert_eq!(v["command"], "fs-copy");
    assert!(v["data"].is_null());
    assert_eq!(v["diagnostics"][0]["code"], "POLYORCH_TASK_GLOB_ESCAPE");
    let _ = fs::remove_dir_all(ws.join(".polyorch"));

    // Query outputs conform to optional-field omission and read-only plans.
    let cases: &[(&[&str], &str, &str)] = &[
        (&["schema", "--json"], "schema", "versionTable"),
        (&["list", "--json"], "list", "targets"),
        (&["graph", "--json"], "graph", "nodes"),
        (
            &["describe", "target:host", "--json"],
            "describe",
            "adapter",
        ),
        (
            &["plan", "target:host", "--frozen", "--json"],
            "plan",
            "steps",
        ),
        (&["doctor", "--json"], "doctor", "checks"),
        (&["env", "show", "dev", "--json"], "env-show", "provider"),
        (&["artifacts", "--json"], "artifacts", "artifacts"),
        (
            &["explain", "target:host", "--json"],
            "explain",
            "dependencies",
        ),
        (
            &["dependents", "target:cpp_core", "--json"],
            "dependents",
            "dependents",
        ),
    ];
    for (args, command, key) in cases {
        let out = run(&ws, args);
        assert_eq!(out.status.code(), Some(0), "{args:?} {out:?}");
        let v = query_json(&out);
        assert_eq!(v["schemaVersion"], 1);
        assert_eq!(v["command"], *command);
        assert_eq!(v["diagnostics"], serde_json::json!([]));
        assert!(v["data"].get(*key).is_some(), "{args:?}: {v}");
        if let Some(obj) = v["data"].as_object() {
            assert!(
                obj.values().all(|val| !val.is_null()),
                "null optional field in {args:?}: {v}"
            );
        }
    }
    let out = run(&ws, &["describe", "target:cpp_core", "--json"]);
    let v = query_json(&out);
    assert_eq!(v["data"]["platformSet"], "linux");
    assert_eq!(v["data"]["platforms"], serde_json::json!(["linux-x64"]));
    assert_eq!(
        v["data"]["defaulted"],
        serde_json::json!(["platforms", "platformSet", "env", "exec"])
    );
    assert!(!ws.join("polyorch.lock").exists());
    assert!(!ws.join(".polyorch").exists());
    assert!(!ws.join("native/.polyorch").exists());

    // --dry-run is a read-only plan alias.
    let out = run(&ws, &["build", "target:host", "--dry-run", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let v = query_json(&out);
    assert_eq!(v["command"], "plan");
    assert!(!ws.join("polyorch.lock").exists());
    assert!(!ws.join(".polyorch").exists());
}

#[test]
fn all_skipped_validates_lock_digest_and_does_not_materialize_or_reject_env() {
    let ws = fixture("skip-validate");
    append_config(
        &ws,
        "\n[tasks.platform_only]\nkind = \"copy\"\nfrom = [\"frontend/dist/\"]\nto = \"out/other/\"\nplatforms = [\"macos-arm64\"]\n",
    );
    let out = run(&ws, &["run", "task:copy_assets", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let lock_path = ws.join("polyorch.lock");
    let lock_before = fs::read(&lock_path).unwrap();
    let mut lock_val: Value = serde_json::from_slice(&lock_before).unwrap();
    let digest = lock_val["inputDigests"]["config"]
        .as_str()
        .unwrap()
        .to_string();
    let mut chars: Vec<char> = digest.chars().collect();
    let pos = "sha256:".len();
    chars[pos] = if chars[pos] == '0' { '1' } else { '0' };
    lock_val["inputDigests"]["config"] = Value::String(chars.into_iter().collect());
    fs::write(&lock_path, serde_json::to_string_pretty(&lock_val).unwrap()).unwrap();
    let out = run(&ws, &["run", "task:platform_only", "--locked", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let lines = assert_event_stream(&out, "validation_failed");
    assert!(lines.last().unwrap()["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_LOCK_INPUT_DIGEST_MISMATCH"));
    fs::write(&lock_path, &lock_before).unwrap();

    // An all-skipped plan materializes no environment providers (active-only),
    // even when pixi is absent from PATH under --locked.
    let _ = fs::remove_dir_all(ws.join(".pixi"));
    let no_pixi = host_path_without_pixi();
    let out = run_env(
        &ws,
        &["run", "task:platform_only", "--locked", "--json"],
        &[("PATH", no_pixi.as_str())],
    );
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let lines = assert_event_stream(&out, "skipped");
    assert!(
        !lines.last().unwrap()["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "POLYORCH_PROVIDER_PIXI_INSTALL_FAILED"),
        "{out:?}"
    );
    assert!(!ws.join(".pixi").exists());

    // A skipped plan also does not select a system provider for frozen rejection.
    let ws2 = fixture("skip-system-frozen");
    replace_config(
        &ws2,
        "[env.dev]\nprovider = \"pixi\"\nmanifest = \"pixi.toml\"\nlockfile = \"pixi.lock\"\nenvironment = \"default\"",
        "[env.dev]\nprovider = \"system\"",
    );
    append_config(
        &ws2,
        "\n[tasks.platform_only]\nkind = \"copy\"\nfrom = [\"frontend/dist/\"]\nto = \"out/other/\"\nplatforms = [\"macos-arm64\"]\n",
    );
    let default_out = run(&ws2, &["run", "task:copy_assets", "--json"]);
    assert_eq!(default_out.status.code(), Some(0), "{default_out:?}");
    let out = run(&ws2, &["run", "task:platform_only", "--frozen", "--json"]);
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let lines = assert_event_stream(&out, "skipped");
    assert!(
        !lines.last().unwrap()["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "POLYORCH_FROZEN_PROVIDER_NOT_VERIFIABLE"),
        "{out:?}"
    );
}

#[test]
fn exec_and_script_env_is_clean_and_resolution_uses_task_path() {
    let ws = fixture("envclean");
    let tag = format!(
        "{}-{}",
        std::process::id(),
        ws.file_name().unwrap().to_string_lossy()
    );
    let host_bin = std::env::temp_dir().join(format!("polyorch-hostbin-{tag}"));
    write_executable(
        &host_bin.join("host-only-tool"),
        "#!/bin/sh\nprintf leaked > host_fallback_marker.txt\n",
    );
    let custom_bin = std::env::temp_dir().join(format!("polyorch-custombin-{tag}"));
    write_executable(
        &custom_bin.join("custom-tool"),
        "#!/bin/sh\nprintf custom-ok > custom_marker.txt\n",
    );
    write_executable(
        &ws.join(".env-tools/provider-tool"),
        "#!/bin/sh\nprintf provider-ok > provider_marker.txt\n",
    );
    append_config(
        &ws,
        &format!(
            "\n[tasks.env_probe]\nkind = \"exec\"\ncommand = [\"/bin/sh\", \"-c\", \"printf 'ambient=%s pass=%s literal=%s path=%s' \\\"${{AMBIENT_LEAK-unset}}\\\" \\\"${{PASS_VAR-unset}}\\\" \\\"${{LITERAL-unset}}\\\" \\\"$PATH\\\" > env_probe.txt\"]\npass_env = [\"PASS_VAR\"]\nenv = {{ LITERAL = \"lit\" }}\n\n[tasks.provider_probe]\nkind = \"exec\"\ncommand = [\"provider-tool\"]\n\n[tasks.host_only_probe]\nkind = \"exec\"\ncommand = [\"host-only-tool\"]\n\n[tasks.path_override]\nkind = \"exec\"\ncommand = [\"custom-tool\"]\npass_env = [\"PATH\"]\nenv = {{ PATH = \"{}\" }}\n",
            custom_bin.display()
        ),
    );
    let fake_path = auto_fake_pixi_path(&ws);
    let process_path = format!("{}:{}", host_bin.display(), fake_path);

    let out = run_env(
        &ws,
        &["run", "task:env_probe", "--json"],
        &[
            ("PASS_VAR", "from-pass"),
            ("AMBIENT_LEAK", "leaked"),
            ("PATH", process_path.as_str()),
        ],
    );
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_event_stream(&out, "success");
    let probe = fs::read_to_string(ws.join("env_probe.txt")).unwrap();
    assert!(probe.contains("ambient=unset"), "{probe}");
    assert!(probe.contains("pass=from-pass"), "{probe}");
    assert!(probe.contains("literal=lit"), "{probe}");
    assert!(!probe.contains("leaked"), "{probe}");
    assert!(probe.contains(".pixi/envs/default/bin"), "{probe}");
    assert!(!probe.contains(host_bin.to_str().unwrap()), "{probe}");

    let out = run_env(
        &ws,
        &["run", "task:provider_probe", "--json"],
        &[("PATH", process_path.as_str())],
    );
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(
        fs::read_to_string(ws.join("provider_marker.txt")).unwrap(),
        "provider-ok"
    );

    let out = run_env(
        &ws,
        &["run", "task:host_only_probe", "--json"],
        &[("PATH", process_path.as_str())],
    );
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let lines = assert_event_stream(&out, "failed");
    assert!(lines.last().unwrap()["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_TASK_FAILED"));
    assert!(!ws.join("host_fallback_marker.txt").exists());

    let out = run_env(
        &ws,
        &["run", "task:path_override", "--json"],
        &[("PATH", process_path.as_str())],
    );
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_event_stream(&out, "success");
    assert_eq!(
        fs::read_to_string(ws.join("custom_marker.txt")).unwrap(),
        "custom-ok"
    );

    fs::write(
        ws.join("tools/env_check.js"),
        "if (polyorch.task.env.AMBIENT_LEAK !== undefined) throw new Error('ambient env leak');\nif (polyorch.task.env.LITERAL !== 'script-lit') throw new Error('literal env missing');\nif (!polyorch.task.env.PATH) throw new Error('provider PATH missing');\npolyorch.log('script env clean');\n",
    )
    .unwrap();
    append_config(
        &ws,
        "\n[tasks.script_env_probe]\nkind = \"exec\"\nscript = \"tools/env_check.js\"\nruntime = \"js\"\nenv = { LITERAL = \"script-lit\" }\n",
    );
    let out = run_env(
        &ws,
        &["run", "task:script_env_probe", "--json"],
        &[("AMBIENT_LEAK", "leaked"), ("PATH", process_path.as_str())],
    );
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_event_stream(&out, "success");
}

#[test]
fn query_json_failures_emit_query_envelope_execution_keeps_ndjson() {
    let ws = fixture("query-errors");
    let cases: &[(&[&str], &str)] = &[
        (&["describe", "--json"], "describe"),
        (&["describe", "--json", "--bogus"], "describe"),
        (&["explain", "--json"], "explain"),
        (&["plan", "--json", "--locked", "--frozen"], "plan"),
        (&["env", "--json"], "env"),
        (&["env", "show", "--json"], "env-show"),
        (&["fs", "copy", "--json", "--bogus"], "fs-copy"),
        (&["schema", "--json", "--platform"], "schema"),
        (&["schema", "--json", "--toolchain"], "schema"),
    ];
    for (args, command) in cases {
        let out = run(&ws, args);
        assert_eq!(out.status.code(), Some(2), "{args:?} {out:?}");
        let text = String::from_utf8_lossy(&out.stdout);
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        assert_eq!(lines.len(), 1, "{args:?} expected one envelope: {text}");
        let v: Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(v["schemaVersion"], 1, "{args:?}: {v}");
        assert_eq!(v["command"], *command, "{args:?}: {v}");
        assert!(v["data"].is_null(), "{args:?}: {v}");
        assert_eq!(
            v["diagnostics"][0]["code"],
            "POLYORCH_USAGE_INVALID_ARGUMENT"
        );
        assert!(v.get("type").is_none(), "{args:?}: {v}");
    }

    for args in [
        vec!["run", "--json"],
        vec!["build", "target:host", "--json", "--bogus"],
        vec!["env", "install", "--json", "--bogus"],
    ] {
        let out = run(&ws, &args);
        assert_eq!(out.status.code(), Some(2), "{args:?} {out:?}");
        let lines = assert_event_stream(&out, "validation_failed");
        assert_eq!(lines.len(), 1, "{args:?}");
        assert_eq!(lines[0]["type"], "runFinished");
    }
}
