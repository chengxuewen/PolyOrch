//! D82 Task 3: Node explicit package manager CLI contract (pnpm default, npm, yarn).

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

fn tmp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "polyorch-d82node-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy_dir(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir(&from, &to);
        } else {
            fs::copy(&from, &to).unwrap();
        }
    }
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

struct NodeWs {
    ws: PathBuf,
    trace: PathBuf,
    path: String,
}

fn node_ws(tag: &str, fixture: &str, manager: Option<&str>) -> NodeWs {
    let ws = tmp(tag);
    copy_dir(
        &repo().join("tests/fixtures/languages").join(fixture),
        &ws.join("node"),
    );
    fs::write(
        ws.join("pixi.toml"),
        "[workspace]\nname = \"d82node\"\nchannels = [\"conda-forge\"]\nplatforms = [\"linux-64\"]\n",
    )
    .unwrap();
    fs::write(
        ws.join("pixi.lock"),
        "version: 6\nenvironments:\n  default:\n    packages: {}\npackages: []\n",
    )
    .unwrap();
    let manager_line = manager
        .map(|m| format!("package_manager = \"{m}\"\n"))
        .unwrap_or_default();
    fs::write(
        ws.join("polyorch.toml"),
        format!(
            r#"[workspace]
name = "d82node"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"
platform_set = "linux"

[platform_sets.linux]
platforms = ["linux-x64"]

[env.dev]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[exec.host]
provider = "host"

[targets.node]
adapter = "node"
manifest = "node/package.json"
package = "@fixture/core"
{manager_line}"#
        ),
    )
    .unwrap();
    let fakebin = ws.join("fakebin");
    let trace = ws.join("tool.trace");
    let program = manager.unwrap_or("pnpm");
    write_executable(
        &ws.join("env-tools").join(program),
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexit 0\n",
            trace.display()
        ),
    );
    write_executable(
        &fakebin.join("pixi"),
        "#!/bin/sh\nif [ \"$1\" = \"install\" ]; then /bin/mkdir -p .pixi/envs/default/bin; /bin/cp env-tools/* .pixi/envs/default/bin/; /bin/chmod +x .pixi/envs/default/bin/*; fi\nif [ \"$1\" = \"shell-hook\" ]; then printf '{\"environment_variables\":{},\"activation_scripts\":[]}\n'; fi\nexit 0\n",
    );
    let path = format!("{}:{}", fakebin.display(), host_path());
    NodeWs { ws, trace, path }
}

fn run(ws: &Path, path: &str, args: &[&str]) -> Output {
    Command::new(binary())
        .current_dir(ws)
        .env("PATH", path)
        .args(args)
        .output()
        .unwrap()
}

fn run_events(ws: &Path, path: &str, args: &[&str]) -> (i32, Vec<Value>) {
    let out = run(ws, path, args);
    let code = out.status.code().unwrap_or(-1);
    let text = String::from_utf8_lossy(&out.stdout);
    let events: Vec<Value> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    (code, events)
}

#[test]
fn node_managers_execute_commands_and_locked_frozen_validate_selected_lock() {
    let cases = [
        (
            "node",
            None,
            "pnpm",
            "node/pnpm-lock.yaml",
            "--filter @fixture/core run build",
            "--filter @fixture/core test",
        ),
        (
            "node-npm",
            Some("npm"),
            "npm",
            "node/package-lock.json",
            "--workspace @fixture/core run build",
            "--workspace @fixture/core run test",
        ),
        (
            "node-yarn",
            Some("yarn"),
            "yarn",
            "node/yarn.lock",
            "workspace @fixture/core run build",
            "workspace @fixture/core run test",
        ),
    ];
    for (fixture, manager, program, lock_rel, build_trace, test_trace) in cases {
        let env = node_ws(fixture, fixture, manager);
        // A foreign lockfile must never switch the explicitly selected manager.
        if program == "npm" {
            fs::write(
                env.ws.join("node/pnpm-lock.yaml"),
                "lockfileVersion: '9.0'\nimporters:\n  .: {}\n",
            )
            .unwrap();
        }
        let (code, events) = run_events(&env.ws, &env.path, &["build", "target:node", "--json"]);
        assert_eq!(
            code,
            0,
            "{program} build failed: {}",
            events.last().unwrap()
        );
        let trace = fs::read_to_string(&env.trace).unwrap();
        assert_eq!(trace.lines().last(), Some(build_trace), "{trace}");
        let lock: Value =
            serde_json::from_str(&fs::read_to_string(env.ws.join("polyorch.lock")).unwrap())
                .unwrap();
        assert!(
            lock["inputDigests"]["nativeLocks"].get(lock_rel).is_some(),
            "{lock_rel} missing from nativeLocks: {lock}"
        );
        if program != "pnpm" {
            assert!(
                lock["inputDigests"]["nativeLocks"]
                    .get("node/pnpm-lock.yaml")
                    .is_none(),
                "{program} lock inputs must not include foreign pnpm lock"
            );
        }
        let lock_before = fs::read(env.ws.join("polyorch.lock")).unwrap();

        let (code, events) = run_events(&env.ws, &env.path, &["test", "target:node", "--json"]);
        assert_eq!(code, 0, "{program} test failed: {}", events.last().unwrap());
        let trace = fs::read_to_string(&env.trace).unwrap();
        assert_eq!(trace.lines().last(), Some(test_trace), "{trace}");

        let (code, events) = run_events(&env.ws, &env.path, &["pack", "target:node", "--json"]);
        assert_eq!(code, 0, "{program} pack failed: {}", events.last().unwrap());
        let trace = fs::read_to_string(&env.trace).unwrap();
        let pack_line = trace.lines().last().unwrap_or("");
        match program {
            "pnpm" => assert!(
                pack_line.starts_with("--filter @fixture/core pack --pack-destination"),
                "{pack_line}"
            ),
            "npm" => assert!(
                pack_line.starts_with("--workspace @fixture/core pack --pack-destination"),
                "{pack_line}"
            ),
            "yarn" => assert!(
                pack_line.starts_with("workspace @fixture/core pack --filename")
                    && pack_line.ends_with("fixture-core.tgz"),
                "{pack_line}"
            ),
            _ => unreachable!(),
        }
        let trace_before_clean = trace.clone();
        let (code, events) = run_events(&env.ws, &env.path, &["clean", "target:node", "--json"]);
        assert_eq!(
            code,
            0,
            "{program} clean failed: {}",
            events.last().unwrap()
        );
        assert_eq!(fs::read_to_string(&env.trace).unwrap(), trace_before_clean);

        let (code, events) = run_events(
            &env.ws,
            &env.path,
            &["build", "target:node", "--locked", "--json"],
        );
        assert_eq!(code, 0, "{program} locked: {}", events.last().unwrap());
        let (code, events) = run_events(
            &env.ws,
            &env.path,
            &["build", "target:node", "--frozen", "--json"],
        );
        assert_eq!(code, 0, "{program} frozen: {}", events.last().unwrap());
        assert_eq!(fs::read(env.ws.join("polyorch.lock")).unwrap(), lock_before);

        // Doctor names the selected manager when it is missing from the bound env.
        fs::remove_file(env.ws.join(".pixi/envs/default/bin").join(program)).unwrap();
        let out = run(&env.ws, &env.path, &["doctor", "--json"]);
        assert_eq!(out.status.code(), Some(0));
        let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
        let check = doc["data"]["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["name"] == "target:node")
            .unwrap();
        assert_eq!(check["status"], "warn", "{check}");
        assert!(
            check["hint"].as_str().unwrap_or("").contains(program),
            "{check}"
        );
    }
}

#[test]
fn invalid_node_package_manager_config_fails_with_config_value_error() {
    let env = node_ws("invalid", "node-npm", Some("bun"));
    let out = run(&env.ws, &env.path, &["list", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(
        v["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "POLYORCH_CONFIG_INVALID_VALUE"),
        "{v}"
    );
}

#[test]
fn node_shrinkwrap_locked_validation_and_missing_tool_clean_env() {
    let env = node_ws("shrinkwrap", "node-npm", Some("npm"));
    fs::rename(
        env.ws.join("node/package-lock.json"),
        env.ws.join("node/npm-shrinkwrap.json"),
    )
    .unwrap();
    let (code, events) = run_events(&env.ws, &env.path, &["build", "target:node", "--json"]);
    assert_eq!(code, 0, "{events:?}");
    let lock: Value =
        serde_json::from_str(&fs::read_to_string(env.ws.join("polyorch.lock")).unwrap()).unwrap();
    assert!(lock["inputDigests"]["nativeLocks"]
        .get("node/npm-shrinkwrap.json")
        .is_some());
    assert!(lock["inputDigests"]["nativeLocks"]
        .get("node/package-lock.json")
        .is_none());

    // Malformed selected lock fails validation under --locked without a lockfile.
    let bad = node_ws("badlock", "node-npm", Some("npm"));
    fs::write(bad.ws.join("node/package-lock.json"), "{}\n").unwrap();
    let (code, events) = run_events(
        &bad.ws,
        &bad.path,
        &["build", "target:node", "--locked", "--json"],
    );
    assert_eq!(code, 2, "{events:?}");
    let last = events.last().unwrap();
    assert!(
        last["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "POLYORCH_ADAPTER_NATIVE_LOCK_INVALID"),
        "{last}"
    );

    // Missing selected lock with a foreign lock present is not auto-detected.
    let missing = node_ws("missinglock", "node-npm", Some("npm"));
    fs::remove_file(missing.ws.join("node/package-lock.json")).unwrap();
    fs::write(
        missing.ws.join("node/pnpm-lock.yaml"),
        "lockfileVersion: '9.0'\nimporters:\n  .: {}\n",
    )
    .unwrap();
    let (code, events) = run_events(
        &missing.ws,
        &missing.path,
        &["build", "target:node", "--locked", "--json"],
    );
    assert_eq!(code, 2, "{events:?}");
    assert!(events.last().unwrap()["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_ADAPTER_NATIVE_LOCK_INVALID"));

    // Missing selected manager is not resolved from host PATH.
    let clean = node_ws("hostfallback", "node-npm", Some("npm"));
    let (code, events) = run_events(&clean.ws, &clean.path, &["build", "target:node", "--json"]);
    assert_eq!(code, 0, "{events:?}");
    fs::remove_file(clean.ws.join(".pixi/envs/default/bin/npm")).unwrap();
    let hostbin = clean.ws.join("hostbin");
    write_executable(
        &hostbin.join("npm"),
        "#!/bin/sh\nprintf host > host_fallback.txt\n",
    );
    let path = format!(
        "{}:{}",
        clean.ws.join("fakebin").display(),
        hostbin.display()
    );
    let (code, events) = run_events(&clean.ws, &path, &["build", "target:node", "--json"]);
    assert_eq!(code, 1, "{events:?}");
    assert!(!clean.ws.join("host_fallback.txt").exists());
    assert!(
        events.last().unwrap()["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "POLYORCH_ADAPTER_NATIVE_RUN_FAILED"),
        "{events:?}"
    );
}
