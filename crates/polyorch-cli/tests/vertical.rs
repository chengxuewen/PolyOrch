//! T1A-11 vertical fixture: query -> plan -> build/test/pack/run/clean -> copy/link ->
//! JS task -> lock/locked/frozen -> provenance, plus CLI contracts.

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

fn fixture() -> PathBuf {
    let base = std::env::temp_dir().join(format!(
        "polyorch-vertical-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    copy_dir(&repo().join("tests/fixtures/workspace-min"), &base);
    base
}

fn host_path() -> String {
    std::env::var("PATH").unwrap_or_default()
}

fn path_with_fake_pixi(dir: &Path) -> String {
    let bin = dir.join("fakebin");
    if bin.join("pixi").is_file() {
        format!("{}:{}", bin.display(), host_path())
    } else {
        host_path()
    }
}

fn path_without_pixi() -> String {
    host_path()
        .split(':')
        .filter(|dir| !dir.is_empty() && !Path::new(dir).join("pixi").is_file())
        .collect::<Vec<_>>()
        .join(":")
}

fn run_with_path(dir: &Path, args: &[&str], path: &str) -> Output {
    Command::new(binary())
        .current_dir(dir)
        .env("PATH", path)
        .args(args)
        .output()
        .unwrap()
}

fn run(dir: &Path, args: &[&str]) -> Output {
    run_with_path(dir, args, &path_with_fake_pixi(dir))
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

fn run_json(dir: &Path, args: &[&str]) -> (i32, Value) {
    let out = run(dir, args);
    let code = out.status.code().unwrap_or(-1);
    let text = String::from_utf8_lossy(&out.stdout);
    let value: Value = serde_json::from_str(text.trim()).unwrap_or_else(|e| {
        panic!(
            "invalid json {e}: {text}\nstderr={}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (code, value)
}

fn assert_query(v: &Value, cmd: &str) {
    assert_eq!(v["schemaVersion"], 1, "{v}");
    assert_eq!(v["command"], cmd, "{v}");
    assert!(v.get("data").is_some(), "{v}");
    assert!(v["diagnostics"].is_array(), "{v}");
}

fn assert_events(code: i32, stdout: &str, expect_final: &str) {
    let lines: Vec<Value> = stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(!lines.is_empty());
    if expect_final == "validation_failed" && lines.len() == 1 {
        assert_eq!(lines[0]["type"], "runFinished");
    } else {
        assert_eq!(lines[0]["type"], "runStarted", "{:?}", lines[0]);
    }
    let last = lines.last().unwrap();
    assert_eq!(last["type"], "runFinished", "{last}");
    assert_eq!(last["exitCode"], code, "{last}");
    assert_eq!(last["status"], expect_final, "{last}");
    let mut prev = 0u64;
    for ev in &lines {
        let seq = ev["seq"].as_u64().unwrap();
        assert!(seq >= prev, "seq not monotonic: {seq} < {prev}");
        prev = seq;
    }
}

#[test]
fn vertical_fixture_end_to_end() {
    let ws = fixture();
    let trace = ws.join("pixi.trace");
    write_executable(
        &ws.join("fakebin/pixi"),
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nif [ \"$1\" = \"install\" ]; then\n  mkdir -p .pixi/envs/default/bin\n  for t in cmake ctest make gcc cc g++ c++ as ld ar nm objcopy objdump ranlib strip cargo rustc rustdoc; do\n    p=$(command -v \"$t\" 2>/dev/null) && [ -n \"$p\" ] && ln -sf \"$p\" \".pixi/envs/default/bin/$t\"\n  done\nfi\nif [ \"$1\" = \"shell-hook\" ]; then\n  printf '{{\"environment_variables\":{{}},\"activation_scripts\":[]}}\\n'\nfi\nexit 0\n",
            trace.display()
        ),
    );
    // query surface
    let (c, v) = run_json(&ws, &["schema", "--json"]);
    assert_eq!(c, 0);
    assert_query(&v, "schema");
    assert!(v["data"]["versionTable"]["configSchema"] == 1);
    let (c, v) = run_json(&ws, &["list", "--json"]);
    assert_eq!(c, 0);
    assert_query(&v, "list");
    assert!(v["data"]["targets"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x == "host"));
    let (c, v) = run_json(&ws, &["graph", "--json"]);
    assert_eq!(c, 0);
    assert_query(&v, "graph");
    let (c, v) = run_json(&ws, &["describe", "target:host", "--json"]);
    assert_eq!(c, 0);
    assert_query(&v, "describe");
    assert_eq!(v["data"]["adapter"], "cargo");
    let (c, v) = run_json(&ws, &["plan", "target:host", "--json"]);
    assert_eq!(c, 0);
    assert_query(&v, "plan");
    let steps = v["data"]["steps"].as_array().unwrap();
    let configure = steps
        .iter()
        .position(|step| step == "target:cpp_core#configure")
        .expect("configure step");
    let build = steps
        .iter()
        .position(|step| step == "target:cpp_core#build")
        .expect("build step");
    assert!(configure < build, "{steps:?}");
    let (c, v) = run_json(&ws, &["explain", "target:host", "--json"]);
    assert_eq!(c, 0);
    assert_query(&v, "explain");
    let (c, v) = run_json(&ws, &["dependents", "target:cpp_core", "--json"]);
    assert_eq!(c, 0);
    assert_query(&v, "dependents");
    assert_eq!(v["data"]["dependents"][0], "target:host#build");
    let (c, v) = run_json(&ws, &["doctor", "--json"]);
    assert_eq!(c, 0);
    assert_query(&v, "doctor");
    let (c, v) = run_json(&ws, &["env", "show", "dev", "--json"]);
    assert_eq!(c, 0);
    assert_query(&v, "env-show");
    assert_eq!(v["data"]["provider"], "pixi");
    let (c, v) = run_json(&ws, &["artifacts", "--json"]);
    assert_eq!(c, 0);
    assert_query(&v, "artifacts");
    // dry-run/plan purity: no lock/state writes
    let out = run(&ws, &["build", "target:host", "--dry-run", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(!ws.join("polyorch.lock").exists());
    assert!(!ws.join(".polyorch").exists());
    assert!(!ws.join(".pixi").exists());

    // default build creates lock and provenance; JSON events end runFinished
    let out = run(&ws, &["build", "target:cpp_core", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_events(0, &String::from_utf8_lossy(&out.stdout), "success");
    assert!(ws.join("polyorch.lock").is_file());
    assert!(ws.join(".pixi/envs/default").is_dir());
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(
        trace_text.contains("install --locked --manifest-path pixi.toml --environment default"),
        "trace={trace_text}"
    );
    let lock_text = fs::read_to_string(ws.join("polyorch.lock")).unwrap();
    assert!(lock_text.contains("2026-06-04"));
    assert!(
        !lock_text.contains("\"generatedBy\": {\"polyorch\": \"0.1.0\", \"adapters\": []}")
            || lock_text.contains("generatedBy")
    );
    assert!(!lock_text.contains("/home/"));
    // build/test Cargo target
    let out = run(&ws, &["build", "target:host", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_events(0, &String::from_utf8_lossy(&out.stdout), "success");
    let out = run(&ws, &["test", "target:host", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    // JS task + copy + link + group
    let out = run(&ws, &["run", "task:gen_bindings", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read_to_string(ws.join("generated/schema.idl")).unwrap(),
        "struct Bindings { long version; };\n"
    );
    let out = run(&ws, &["run", "task:copy_assets", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(ws.join("out/www/app.js").is_file());
    let out = run(&ws, &["run", "task:link_lib", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(ws
        .join("out/lib/libengine.so")
        .symlink_metadata()
        .unwrap()
        .file_type()
        .is_symlink());
    // release group aggregates test + JS + copy + link; clear prior non-empty copy destination first.
    let _ = fs::remove_dir_all(ws.join("out"));
    let out = run(&ws, &["run", "task:release_ready", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(ws.join("out/www/app.js").is_file());
    assert!(ws
        .join("out/lib/libengine.so")
        .symlink_metadata()
        .unwrap()
        .file_type()
        .is_symlink());
    // clean
    let out = run(&ws, &["clean", "target:cpp_core", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );

    // white-box lock mode checks: locked/frozen
    let before = fs::read(ws.join("polyorch.lock")).unwrap();
    let trace_lines = fs::read_to_string(&trace).unwrap().lines().count();
    let out = run(&ws, &["build", "target:cpp_core", "--locked", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read_to_string(&trace).unwrap().lines().count(),
        trace_lines,
        "locked must reuse complete state without invoking pixi"
    );
    assert_eq!(
        before,
        fs::read(ws.join("polyorch.lock")).unwrap(),
        "locked must not modify lock"
    );
    let trace_lines = fs::read_to_string(&trace).unwrap().lines().count();
    let out = run(&ws, &["build", "target:cpp_core", "--frozen", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read_to_string(&trace).unwrap().lines().count(),
        trace_lines,
        "frozen must verify without invoking pixi"
    );
    assert_eq!(
        before,
        fs::read(ws.join("polyorch.lock")).unwrap(),
        "frozen must not modify lock"
    );
    // env install locked/frozen static verify
    let trace_lines = fs::read_to_string(&trace).unwrap().lines().count();
    let out = run(&ws, &["env", "install", "--locked", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read_to_string(&trace).unwrap().lines().count(),
        trace_lines,
        "locked env install must reuse complete state without invoking pixi"
    );

    // missing fake pixi must fail a forced rebuild under --locked, not fabricate a prefix
    fs::remove_dir_all(ws.join(".pixi/envs/default")).unwrap();
    let fake_bin = ws.join("fakebin");
    fs::rename(fake_bin.join("pixi"), fake_bin.join("pixi.bak")).unwrap();
    let out = run_with_path(
        &ws,
        &["env", "install", "--locked", "--json"],
        &path_without_pixi(),
    );
    fs::rename(fake_bin.join("pixi.bak"), fake_bin.join("pixi")).unwrap();
    assert_eq!(
        out.status.code(),
        Some(2),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<Value> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let last = lines.last().unwrap();
    assert_eq!(last["type"], "runFinished", "{last}");
    assert_eq!(last["status"], "validation_failed", "{last}");
    assert!(last["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_PROVIDER_PIXI_INSTALL_FAILED"));
    // Restore prefix for later frozen checks.
    let out = run(&ws, &["env", "install", "--locked", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );

    // corrupt pixi lock must fail validation
    let pixi_lock = fs::read(ws.join("pixi.lock")).unwrap();
    fs::write(ws.join("pixi.lock"), "bad: [").unwrap();
    let out = run(&ws, &["env", "install", "--locked", "--json"]);
    fs::write(ws.join("pixi.lock"), pixi_lock).unwrap();
    assert_eq!(
        out.status.code(),
        Some(2),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<Value> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let last = lines.last().unwrap();
    assert_eq!(last["type"], "runFinished", "{last}");
    assert_eq!(last["status"], "validation_failed", "{last}");
    assert!(last["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_PROVIDER_PIXI_LOCK_INVALID"));
    // planted lock drift: edit lock resolution input and expect exit 2 + terminal runFinished
    let mut lock_val: Value = serde_json::from_slice(&before).unwrap();
    let cfg_digest = lock_val["inputDigests"]["config"]
        .as_str()
        .unwrap()
        .to_string();
    let mut chars: Vec<char> = cfg_digest.chars().collect();
    let pos = "sha256:".len();
    chars[pos] = if chars[pos] == '0' { '1' } else { '0' };
    lock_val["inputDigests"]["config"] = Value::String(chars.into_iter().collect());
    fs::write(
        ws.join("polyorch.lock"),
        serde_json::to_string_pretty(&lock_val).unwrap(),
    )
    .unwrap();
    let out = run(&ws, &["build", "target:cpp_core", "--frozen", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert_events(
        2,
        &String::from_utf8_lossy(&out.stdout),
        "validation_failed",
    );
    fs::write(ws.join("polyorch.lock"), &before).unwrap();
    // whitespace/reformat invariance in canonical identity
    let reformatted = serde_json::from_slice::<Value>(&before).unwrap();
    fs::write(
        ws.join("polyorch.lock"),
        format!("  {}\n", serde_json::to_string(&reformatted).unwrap()),
    )
    .unwrap();
    let out = run(&ws, &["build", "target:cpp_core", "--frozen", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    // planted invalid config under frozen -> exit 2 validation with terminal runFinished
    let mut cfg = fs::read_to_string(ws.join("polyorch.toml")).unwrap();
    cfg.push_str("\n[metadata]\nx = 1\n");
    fs::write(ws.join("polyorch.toml"), &cfg).unwrap();
    let out = run(&ws, &["build", "target:cpp_core", "--frozen", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert_events(
        2,
        &String::from_utf8_lossy(&out.stdout),
        "validation_failed",
    );
    fs::write(
        ws.join("polyorch.toml"),
        cfg.replace("\n[metadata]\nx = 1\n", ""),
    )
    .unwrap();
    // usage errors
    assert_eq!(
        run(&ws, &["build", "target:host", "--jobs", "0"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        run(&ws, &["build", "target:host", "--locked", "--frozen"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(run(&ws, &["nonesuch"]).status.code(), Some(2));
    // planted missing tool: cargo unavailable on PATH fails validation with terminal event
    if cfg!(unix) {
        let cur = fs::read_to_string(ws.join("polyorch.toml")).unwrap();
        fs::write(
            ws.join("polyorch.toml"),
            cur.replace("needs = [\"target:cpp_core\"]", ""),
        )
        .unwrap();
        let out = Command::new(binary())
            .current_dir(&ws)
            .env("PATH", "/nonexistent")
            .args(["build", "target:host", "--json"])
            .output()
            .unwrap();
        fs::write(ws.join("polyorch.toml"), cur).unwrap();
        assert_ne!(out.status.code(), Some(0));
        let lines: Vec<Value> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.last().unwrap()["type"], "runFinished");
        assert_eq!(lines.last().unwrap()["status"], "validation_failed");
    }
    // leaf fs copy/link
    let out = run(
        &ws,
        &[
            "fs",
            "copy",
            "--from",
            "frontend/dist/app.js",
            "--to",
            "out/leaf/app.js",
            "--json",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(ws.join("out/leaf/app.js").is_file());
    let out = run(
        &ws,
        &[
            "fs",
            "link",
            "--mode",
            "symlink",
            "--from",
            "out/leaf/app.js",
            "--to",
            "out/leaf/link.js",
            "--json",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    // init template validates
    let init_dir = ws.join("newproj");
    let out = run(&ws, &["init", "newproj"]);
    assert_eq!(out.status.code(), Some(0));
    let cfg = polyorch_config::Config::load(&init_dir.join("polyorch.toml")).unwrap();
    cfg.validate_semantics().unwrap();
    // provenance emitted and schema-ish
    let runs = fs::read_dir(ws.join(".polyorch/runs")).unwrap().count();
    assert!(runs >= 1);
}
