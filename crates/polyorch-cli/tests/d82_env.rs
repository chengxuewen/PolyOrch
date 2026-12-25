//! D82 Task 1: `--env` override, clean target environment, activation cache,
//! active-env frozen verification, and provenance/event envBindings.

use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_polyorch")
}

fn tmp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "polyorch-d82-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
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

fn host_path() -> String {
    std::env::var("PATH").unwrap_or_default()
}

fn run_with_path(dir: &Path, args: &[&str], path: &str, envs: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(binary());
    cmd.current_dir(dir).args(args).env("PATH", path);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

fn run_json_with_path(
    dir: &Path,
    args: &[&str],
    path: &str,
    envs: &[(&str, &str)],
) -> (i32, Value, Output) {
    let out = run_with_path(dir, args, path, envs);
    let code = out.status.code().unwrap_or(-1);
    let text = String::from_utf8_lossy(&out.stdout);
    let last = text
        .lines()
        .rfind(|line| !line.trim().is_empty())
        .unwrap_or("");
    let value: Value = serde_json::from_str(last.trim()).unwrap_or_else(|e| {
        panic!(
            "invalid json {e}: {text}\nstderr={}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (code, value, out)
}

fn write_pixi_manifest(dir: &Path, name: &str, environment: &str) {
    fs::write(
        dir.join(name),
        format!(
            "[workspace]\nname = \"{name}\"\nchannels = [\"conda-forge\"]\nplatforms = [\"linux-64\"]\n\n[environments]\n{environment} = {{}}\n"
        ),
    )
    .unwrap();
    let lock = name.replace(".toml", ".lock");
    fs::write(
        dir.join(lock),
        format!("version: 6\nenvironments:\n  {environment}:\n    packages: {{}}\npackages: []\n"),
    )
    .unwrap();
}

fn write_fake_pixi(fakebin: &Path, trace: &Path) {
    write_executable(
        &fakebin.join("pixi"),
        &format!(
            r#"#!/bin/sh
printf '%s\n' "$*" >> '{trace}'
if [ "$1" = "install" ]; then
  envname=default
  prev=""
  for a in "$@"; do
    if [ "$prev" = "--environment" ]; then envname="$a"; fi
    prev="$a"
  done
  mkdir -p ".pixi/envs/$envname/bin"
  exit 0
fi
if [ "$1" = "shell-hook" ]; then
  cc=gcc-cc
  case "$*" in
    *pixi-clang.toml*) cc=clang-cc ;;
    *pixi.toml*) cc=pixi-cc ;;
  esac
  printf '{{"environment_variables":{{"CC":"%s","CXX":"%s-cxx","CMAKE_ARGS":"-DFOO=1","PATH":"/host/bin","PIXI_EXE":"/x","SECRET_HOST":"no"}},"activation_scripts":[]}}\n' "$cc" "$cc"
  exit 0
fi
exit 0
"#,
            trace = trace.display()
        ),
    );
}

const DUMP_SCRIPT: &str = r#"printf "%s" "${CC-unset}" > cc.txt; printf "%s" "$PATH" > path.txt; printf "%s" "${CARGO_HOME-unset}" > cargo_home.txt; printf "%s" "${HOME-unset}" > home.txt"#;

fn write_dump_manifest(dir: &Path, name: &str) {
    fs::write(
        dir.join(name),
        format!("[build]\ncommand = [\"/bin/sh\", \"-c\", '{DUMP_SCRIPT}']\n"),
    )
    .unwrap();
}

fn two_env_workspace(tag: &str) -> (PathBuf, PathBuf, String) {
    let ws = tmp(tag);
    write_pixi_manifest(&ws, "pixi-gcc.toml", "gcc");
    write_pixi_manifest(&ws, "pixi-clang.toml", "clang");
    write_dump_manifest(&ws, "process.toml");
    write_dump_manifest(&ws, "process-missing.toml");
    fs::write(
        ws.join("process-missing.toml"),
        "[build]\ncommand = [\"fakehosttool\"]\n",
    )
    .unwrap();
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "d82"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "gcc"
exec = "host"
platform_set = "linux"

[platform_sets.linux]
platforms = ["linux-x64"]

[env.gcc]
provider = "pixi"
manifest = "pixi-gcc.toml"
lockfile = "pixi-gcc.lock"
environment = "gcc"

[env.clang]
provider = "pixi"
manifest = "pixi-clang.toml"
lockfile = "pixi-clang.lock"
environment = "clang"

[env.host]
provider = "system"

[exec.host]
provider = "host"

[targets.t]
adapter = "process"
manifest = "process.toml"
env = "gcc"

[targets.miss]
adapter = "process"
manifest = "process-missing.toml"
env = "gcc"

[tasks.dump]
kind = "exec"
command = ["/bin/sh", "-c", "printf \"%s\" \"${CC-unset}\" > task-cc.txt; printf \"%s\" \"$PATH\" > task-path.txt; printf \"%s\" \"${CARGO_HOME-unset}\" > task-cargo_home.txt; printf \"%s\" \"${HOME-unset}\" > task-home.txt"]
env_binding = "gcc"
exec_binding = "host"
"#,
    )
    .unwrap();
    let fakebin = ws.join("fakebin");
    let trace = ws.join("pixi.trace");
    write_fake_pixi(&fakebin, &trace);
    write_executable(&fakebin.join("fakehosttool"), "#!/bin/sh\nexit 0\n");
    let path = format!("{}:{}", fakebin.display(), host_path());
    (ws, trace, path)
}

fn reset_dump(ws: &Path) {
    for name in ["cc.txt", "path.txt", "cargo_home.txt", "home.txt"] {
        let _ = fs::remove_file(ws.join(name));
    }
    for name in [
        "task-cc.txt",
        "task-path.txt",
        "task-cargo_home.txt",
        "task-home.txt",
    ] {
        let _ = fs::remove_file(ws.join(name));
    }
}

#[test]
fn env_override_selects_only_active_env_and_clean_target_env() {
    let (ws, trace, path) = two_env_workspace("override");
    let root = fs::canonicalize(&ws).unwrap();
    let sentinel = ws.join("host-sentinel");
    let secret_home = ws.join("cargo-home-sentinel");
    let child_home = ws.join("home-sentinel");
    fs::create_dir_all(&sentinel).unwrap();
    let envs = [
        ("CARGO_HOME", secret_home.to_string_lossy().into_owned()),
        ("RUSTUP_HOME", secret_home.to_string_lossy().into_owned()),
        ("HOME", child_home.to_string_lossy().into_owned()),
    ];
    let env_refs: Vec<(&str, &str)> = envs.iter().map(|(k, v)| (*k, v.as_str())).collect();

    reset_dump(&ws);
    let (code, value, out) = run_json_with_path(
        &ws,
        &["build", "target:t", "--env", "clang", "--json"],
        &path,
        &env_refs,
    );
    assert_eq!(
        code,
        0,
        "value={value}\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(trace_text.contains("pixi-clang.toml"), "{trace_text}");
    assert!(
        trace_text.contains(
            "shell-hook --locked --manifest-path pixi-clang.toml --environment clang --json"
        ),
        "{trace_text}"
    );
    assert!(
        !trace_text.contains("pixi-gcc.toml"),
        "only active env materialized: {trace_text}"
    );
    assert_eq!(fs::read_to_string(ws.join("cc.txt")).unwrap(), "clang-cc");
    let child_path = fs::read_to_string(ws.join("path.txt")).unwrap();
    assert_eq!(
        child_path,
        root.join(".pixi/envs/clang/bin").to_string_lossy()
    );
    assert!(
        !child_path.contains("fakebin") && !child_path.contains("host-sentinel"),
        "host PATH must not leak: {child_path}"
    );
    assert_eq!(
        fs::read_to_string(ws.join("cargo_home.txt")).unwrap(),
        "unset"
    );
    assert_eq!(
        fs::read_to_string(ws.join("home.txt")).unwrap(),
        child_home.to_string_lossy()
    );

    // Task execution receives the same override and clean env.
    reset_dump(&ws);
    let (code, value, out) = run_json_with_path(
        &ws,
        &["run", "task:dump", "--env", "clang", "--json"],
        &path,
        &env_refs,
    );
    assert_eq!(
        code,
        0,
        "value={value}\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read_to_string(ws.join("task-cc.txt")).unwrap(),
        "clang-cc"
    );
    assert_eq!(
        fs::read_to_string(ws.join("task-path.txt")).unwrap(),
        root.join(".pixi/envs/clang/bin").to_string_lossy()
    );
    assert_eq!(
        fs::read_to_string(ws.join("task-cargo_home.txt")).unwrap(),
        "unset"
    );

    // Explicit gcc binding still works and lock content is independent of --env.
    let lock_before_gcc = fs::read(ws.join("polyorch.lock")).unwrap();
    reset_dump(&ws);
    let (code, _, out) = run_json_with_path(
        &ws,
        &["build", "target:t", "--env", "gcc", "--json"],
        &path,
        &env_refs,
    );
    assert_eq!(code, 0, "stderr={}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(fs::read_to_string(ws.join("cc.txt")).unwrap(), "gcc-cc");
    assert_eq!(
        fs::read(ws.join("polyorch.lock")).unwrap(),
        lock_before_gcc,
        "portable lock must not change with --env"
    );

    // Missing tool in clean PATH fails instead of falling back to host PATH.
    let (code, value, out) = run_json_with_path(
        &ws,
        &["build", "target:miss", "--env", "clang", "--json"],
        &path,
        &env_refs,
    );
    assert_ne!(code, 0, "missing tool must fail: {value}");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        combined.contains("fakehosttool") || combined.contains("not found on PATH"),
        "{combined}"
    );
}

#[test]
fn system_provider_contributes_host_path_cargo_and_rustup_home() {
    let ws = tmp("system-env");
    write_dump_manifest(&ws, "process.toml");
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "d82sys"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "host"
exec = "host"
platform_set = "linux"

[platform_sets.linux]
platforms = ["linux-x64"]

[env.host]
provider = "system"

[exec.host]
provider = "host"

[targets.t]
adapter = "process"
manifest = "process.toml"
"#,
    )
    .unwrap();
    let sentinel = ws.join("sentinel");
    let cargo_home = ws.join("cargo-home");
    let rustup_home = ws.join("rustup-home");
    fs::create_dir_all(&sentinel).unwrap();
    let child_home = ws.join("home-sentinel");
    let envs = [
        ("CARGO_HOME", cargo_home.to_string_lossy().into_owned()),
        ("RUSTUP_HOME", rustup_home.to_string_lossy().into_owned()),
        ("HOME", child_home.to_string_lossy().into_owned()),
    ];
    let env_refs: Vec<(&str, &str)> = envs.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let host = host_path();
    let path = format!("{}:{}", sentinel.display(), host);
    let (code, value, out) =
        run_json_with_path(&ws, &["build", "target:t", "--json"], &path, &env_refs);
    assert_eq!(
        code,
        0,
        "value={value}\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(fs::read_to_string(ws.join("path.txt")).unwrap(), path);
    assert_eq!(
        fs::read_to_string(ws.join("cargo_home.txt")).unwrap(),
        cargo_home.to_string_lossy()
    );
    assert_eq!(
        fs::read_to_string(ws.join("home.txt")).unwrap(),
        child_home.to_string_lossy()
    );
}

#[test]
fn unknown_env_override_is_rejected_everywhere_and_env_show_conflicts() {
    let (ws, _trace, path) = two_env_workspace("unknown-env");
    for args in [
        vec!["list", "--env", "nope", "--json"],
        vec!["graph", "--env", "nope", "--json"],
        vec!["describe", "target:t", "--env", "nope", "--json"],
        vec!["plan", "target:t", "--env", "nope", "--json"],
        vec!["doctor", "--env", "nope", "--json"],
        vec!["env", "show", "gcc", "--env", "nope", "--json"],
        vec!["build", "target:t", "--env", "nope", "--json"],
        vec!["test", "target:t", "--env", "nope", "--json"],
        vec!["pack", "target:t", "--env", "nope", "--json"],
        vec!["run", "target:t", "--env", "nope", "--json"],
        vec!["clean", "target:t", "--env", "nope", "--json"],
        vec![
            "fs", "copy", "--from", "a", "--to", "b", "--env", "nope", "--json",
        ],
        vec!["mcp", "--env", "nope", "--json"],
        vec!["ide", "--env", "nope", "--json"],
    ] {
        let (code, value, _) = run_json_with_path(&ws, &args, &path, &[]);
        assert_eq!(code, 2, "args={args:?} value={value}");
        let diags = value["diagnostics"].as_array().unwrap();
        assert!(
            diags
                .iter()
                .any(|d| d["code"] == "POLYORCH_USAGE_INVALID_ARGUMENT"),
            "args={args:?} value={value}"
        );
    }
    let tui_out = run_with_path(&ws, &["tui", "--plain", "--env", "nope"], &path, &[]);
    assert_eq!(tui_out.status.code(), Some(2), "{tui_out:?}");

    // env show with matching env-id or resolving a target through the override.
    let (code, value, _) = run_json_with_path(&ws, &["env", "show", "clang", "--json"], &path, &[]);
    assert_eq!(code, 0, "{value}");
    assert_eq!(value["data"]["provider"], "pixi");
    let (code, _, _) = run_json_with_path(
        &ws,
        &["env", "show", "clang", "--env", "gcc", "--json"],
        &path,
        &[],
    );
    assert_eq!(code, 2);
    let (code, value, _) = run_json_with_path(
        &ws,
        &["env", "show", "t", "--env", "host", "--json"],
        &path,
        &[],
    );
    assert_eq!(code, 0, "{value}");
    assert_eq!(value["data"]["provider"], "system");
    let (code, value, _) = run_json_with_path(
        &ws,
        &["env", "show", "gcc", "--env", "gcc", "--json"],
        &path,
        &[],
    );
    assert_eq!(code, 0, "{value}");
    assert_eq!(value["data"]["id"], "gcc");

    // --env + env install positional ids is a usage error.
    let (code, value, _) = run_json_with_path(
        &ws,
        &["--env", "clang", "env", "install", "gcc", "--json"],
        &path,
        &[],
    );
    assert_eq!(code, 2, "{value}");

    // --env with no positional ids installs only that env.
    let trace_before = fs::read_to_string(ws.join("pixi.trace")).unwrap_or_default();
    let (code, value, out) = run_json_with_path(
        &ws,
        &["--env", "clang", "env", "install", "--json"],
        &path,
        &[],
    );
    assert_eq!(
        code,
        0,
        "value={value}\nstderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let trace_after = fs::read_to_string(ws.join("pixi.trace")).unwrap();
    let added = trace_after
        .strip_prefix(&trace_before)
        .unwrap_or(&trace_after);
    assert!(added.contains("pixi-clang.toml"), "{added}");
    assert!(
        !added.contains("pixi-gcc.toml"),
        "env install --env must not install other envs: {added}"
    );
}

#[test]
fn provenance_and_run_started_record_sorted_env_bindings() {
    let (ws, _trace, path) = two_env_workspace("bindings");
    let out = run_with_path(
        &ws,
        &["build", "target:t", "--env", "clang", "--json"],
        &path,
        &[],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<Value> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines[0]["type"], "runStarted");
    assert_eq!(lines[0]["envBindings"], serde_json::json!(["clang"]));
    let run_dir = lines.last().unwrap()["runDir"].as_str().unwrap();
    let prov: Value = serde_json::from_str(
        &fs::read_to_string(ws.join(run_dir).join("provenance.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(prov["run"]["envBindings"], serde_json::json!(["clang"]));
}

fn frozen_workspace(tag: &str) -> (PathBuf, PathBuf, String) {
    let ws = tmp(tag);
    write_pixi_manifest(&ws, "pixi.toml", "default");
    // Default environment declaration is implicit in pixi manifests.
    fs::write(
        ws.join("pixi.toml"),
        "[workspace]\nname = \"pixi\"\nchannels = [\"conda-forge\"]\nplatforms = [\"linux-64\"]\n",
    )
    .unwrap();
    write_dump_manifest(&ws, "process.toml");
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "d82frozen"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "pixi"
exec = "host"
platform_set = "linux"

[platform_sets.linux]
platforms = ["linux-x64"]

[env.pixi]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[env.sys]
provider = "system"

[exec.host]
provider = "host"

[targets.t]
adapter = "process"
manifest = "process.toml"
"#,
    )
    .unwrap();
    let fakebin = ws.join("fakebin");
    let trace = ws.join("pixi.trace");
    write_fake_pixi(&fakebin, &trace);
    let path = format!("{}:{}", fakebin.display(), host_path());
    (ws, trace, path)
}

fn host_path_without_pixi() -> String {
    host_path()
        .split(':')
        .filter(|dir| !dir.is_empty() && !Path::new(dir).join("pixi").is_file())
        .collect::<Vec<_>>()
        .join(":")
}

fn activation_cache_file(ws: &Path) -> PathBuf {
    let dir = ws.join(".polyorch/env-activation");
    let entry = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("pixi-"))
        })
        .expect("pixi activation cache file");
    entry
}

#[test]
fn frozen_uses_only_active_env_and_activation_cache_without_tool_invocation() {
    let (ws, trace, path) = frozen_workspace("frozen");
    let default_out = run_with_path(&ws, &["build", "target:t", "--json"], &path, &[]);
    assert_eq!(
        default_out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&default_out.stdout),
        String::from_utf8_lossy(&default_out.stderr)
    );
    assert_eq!(fs::read_to_string(ws.join("cc.txt")).unwrap(), "pixi-cc");
    let cache_file = activation_cache_file(&ws);
    let cache_dir = ws.join(".polyorch/env-activation");
    assert_eq!(
        fs::metadata(&cache_dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(&cache_file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let cache_text = fs::read_to_string(&cache_file).unwrap();
    let cache_json: Value = serde_json::from_str(&cache_text).unwrap();
    assert_eq!(
        cache_json["environmentVariables"]["CC"],
        Value::String("pixi-cc".into())
    );
    assert!(cache_json["environmentVariables"]
        .get("SECRET_HOST")
        .is_none());
    assert!(cache_json["environmentVariables"].get("PATH").is_none());

    let trace_before = fs::read_to_string(&trace).unwrap();
    reset_dump(&ws);
    let out = run_with_path(
        &ws,
        &["build", "target:t", "--env", "pixi", "--frozen", "--json"],
        &path,
        &[],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(trace_before, fs::read_to_string(&trace).unwrap());
    assert_eq!(fs::read_to_string(ws.join("cc.txt")).unwrap(), "pixi-cc");

    // Active system provider under --frozen still fails.
    let (code, value, _) = run_json_with_path(
        &ws,
        &["build", "target:t", "--env", "sys", "--frozen", "--json"],
        &path,
        &[],
    );
    assert_eq!(code, 2, "{value}");
    assert!(value["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_FROZEN_PROVIDER_NOT_VERIFIABLE"));

    // Without pixi on PATH, frozen still resolves cached activation without invoking tools.
    let no_pixi = host_path_without_pixi();
    reset_dump(&ws);
    let out = run_with_path(
        &ws,
        &["build", "target:t", "--env", "pixi", "--frozen", "--json"],
        &no_pixi,
        &[],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(fs::read_to_string(ws.join("cc.txt")).unwrap(), "pixi-cc");

    // Missing selected activation cache fails frozen verification (D96).
    fs::remove_dir_all(&cache_dir).unwrap();
    reset_dump(&ws);
    let out = run_with_path(
        &ws,
        &["build", "target:t", "--frozen", "--json"],
        &no_pixi,
        &[],
    );
    assert_eq!(
        out.status.code(),
        Some(2),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let missing: Value = serde_json::from_str(
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .last()
            .unwrap(),
    )
    .unwrap();
    assert!(
        missing["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"),
        "{missing}"
    );

    // Corrupt/stale cache fails verification explicitly.
    fs::create_dir_all(&cache_dir).unwrap();
    let dir_perms = fs::Permissions::from_mode(0o700);
    fs::set_permissions(&cache_dir, dir_perms).unwrap();
    let mut tampered: Value = serde_json::from_str(&cache_text).unwrap();
    tampered["manifestDigest"] = Value::String("sha256:deadbeef".into());
    fs::write(&cache_file, serde_json::to_string(&tampered).unwrap()).unwrap();
    fs::set_permissions(&cache_file, fs::Permissions::from_mode(0o600)).unwrap();
    let (code, value, _) = run_json_with_path(
        &ws,
        &["build", "target:t", "--frozen", "--json"],
        &no_pixi,
        &[],
    );
    assert_eq!(code, 2, "{value}");
    assert!(
        value["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "POLYORCH_PROVIDER_PIXI_VERIFY_FAILED"),
        "{value}"
    );
}

#[test]
fn pip_provider_and_requirements_only_python_are_rejected() {
    let ws = tmp("pip-reject");
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "d82pip"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"
platform_set = "linux"

[platform_sets.linux]
platforms = ["linux-x64"]

[env.dev]
provider = "pip"

[exec.host]
provider = "host"

[targets.t]
adapter = "process"
manifest = "process.toml"
"#,
    )
    .unwrap();
    fs::write(
        ws.join("process.toml"),
        "[build]\ncommand = [\"/bin/true\"]\n",
    )
    .unwrap();
    let (code, value, _) =
        run_json_with_path(&ws, &["build", "target:t", "--json"], &host_path(), &[]);
    assert_eq!(code, 2, "{value}");
    assert!(value.to_string().contains("unsupported env provider pip"));

    let ws = tmp("requirements-only");
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "d82req"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"
platform_set = "linux"

[platform_sets.linux]
platforms = ["linux-x64"]

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[targets.py]
adapter = "python"
manifest = "requirements.txt"
"#,
    )
    .unwrap();
    fs::write(ws.join("requirements.txt"), "requests==2.0\n").unwrap();
    let (code, value, _) =
        run_json_with_path(&ws, &["build", "target:py", "--json"], &host_path(), &[]);
    assert_eq!(code, 2, "{value}");
}
