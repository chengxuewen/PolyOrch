//! T2A1-1 plugin config/pinning/trust, lock/local-state digest verification,
//! plan code-execution boundary, and release-guard coverage.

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

fn temp_ws(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "polyorch-plugin-{tag}-{}-{}",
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

fn python() -> String {
    for p in ["/usr/bin/python3", "/usr/local/bin/python3"] {
        if Path::new(p).is_file() {
            return p.to_string();
        }
    }
    "python3".to_string()
}

fn setup_workspace(tag: &str, plugin_command: &str) -> (PathBuf, PathBuf) {
    let ws = temp_ws(tag);
    let src = repo().join("tests/fixtures/workspace-min");
    fs::copy(src.join("pixi.toml"), ws.join("pixi.toml")).unwrap();
    fs::copy(src.join("pixi.lock"), ws.join("pixi.lock")).unwrap();
    fs::write(
        ws.join("polyorch.toml"),
        format!(
            r#"[workspace]
name = "pluginws"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[exec.host]
provider = "host"

[tasks.noop]
kind = "copy"
from = "src.txt"
to = "out.txt"
replace = true

[plugins.fake]
kind = "adapter"
command = ["{plugin_command}"]
"#
        ),
    )
    .unwrap();
    fs::write(ws.join("src.txt"), "hello\n").unwrap();
    let fakebin = ws.join("fakebin");
    write_executable(
        &fakebin.join("pixi"),
        "#!/bin/sh\nif [ \"$1\" = \"install\" ]; then mkdir -p .pixi/envs/default; fi\nif [ \"$1\" = \"shell-hook\" ]; then printf '{\"environment_variables\":{},\"activation_scripts\":[]}\n'; fi\nexit 0\n",
    );
    let trace = ws.join("pixi.trace");
    let _ = trace;
    (ws, fakebin)
}

fn run_with_path(ws: &Path, fakebin: &Path, args: &[&str]) -> Output {
    let path = format!(
        "{}:{}",
        fakebin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    Command::new(binary())
        .current_dir(ws)
        .env("PATH", path)
        .args(args)
        .output()
        .unwrap()
}

fn run_json(ws: &Path, fakebin: &Path, args: &[&str]) -> (i32, Value) {
    let out = run_with_path(ws, fakebin, args);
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
fn plan_dry_run_surfaces_plugin_boundary_without_executing() {
    let (ws, fakebin) = setup_workspace("plan", "tools/marker-plugin");
    let marker = ws.join("executed.marker");
    let plugin = repo().join("tests/contract/plugins/adapter.py");
    let script = format!(
        "#!/bin/sh\ntouch '{}'\nexec '{}' '{}' \"$@\"\n",
        marker.display(),
        python(),
        plugin.display()
    );
    write_executable(&ws.join("tools/marker-plugin"), &script);
    let (code, v) = run_json(&ws, &fakebin, &["plan", "task:noop", "--json"]);
    assert_eq!(code, 0, "{v}");
    let plan_json = ws.join("plan-envelope.json");
    fs::write(&plan_json, serde_json::to_vec(&v).unwrap()).unwrap();
    let validated = Command::new("python3")
        .current_dir(repo())
        .args([
            "-c",
            "import importlib.util,json,sys; s=importlib.util.spec_from_file_location('v','scripts/ci/validate-schemas.py'); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); schema=json.load(open('schemas/query.schema.json')); doc=json.load(open(sys.argv[1])); errs=m.validate(doc,schema); print(errs); sys.exit(1 if errs else 0)",
            plan_json.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        validated.status.success(),
        "plan envelope violates query schema: {}",
        String::from_utf8_lossy(&validated.stdout)
    );
    assert_eq!(v["data"]["plugins"][0]["id"], "fake");
    assert_eq!(v["data"]["plugins"][0]["trust"], "code-execution");
    assert_eq!(
        v["data"]["plugins"][0]["executionBoundary"],
        "external-plugin"
    );
    assert_eq!(v["data"]["plugins"][0]["executed"], false);
    assert!(!marker.exists(), "plan executed plugin code");

    let out = run_with_path(&ws, &fakebin, &["run", "task:noop", "--dry-run", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(!marker.exists(), "--dry-run executed plugin code");
    assert!(!ws.join("polyorch.lock").exists());
    assert!(!ws.join(".polyorch").exists());
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn plugin_lock_local_state_modes_and_release_guard() {
    let (ws, fakebin) = setup_workspace("modes", "tools/fake-plugin");
    let plugin = repo().join("tests/contract/plugins/adapter.py");
    let plugin_script = format!(
        "#!/bin/sh\nexec '{}' '{}' \"$@\"\n",
        python(),
        plugin.display()
    );
    let executable = ws.join("tools/fake-plugin");
    write_executable(&executable, &plugin_script);
    fs::create_dir_all(ws.join(".pixi/envs/default")).unwrap();

    // Default run records logical identity in the lock and host digest in local-state.
    let out = run_with_path(&ws, &fakebin, &["run", "task:noop", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let lock_text = fs::read_to_string(ws.join("polyorch.lock")).unwrap();
    let lock: Value = serde_json::from_str(&lock_text).unwrap();
    let plugins = lock["platforms"]["linux-x64"]["plugins"]
        .as_array()
        .expect("lock plugins array");
    assert_eq!(plugins.len(), 1);
    assert_eq!(plugins[0]["id"], "fake");
    assert_eq!(plugins[0]["kind"], "adapter");
    assert_eq!(plugins[0]["name"], "fake-adapter");
    assert_eq!(plugins[0]["version"], "0.1.0");
    assert_eq!(plugins[0]["protocol"], "1.0");
    assert!(plugins[0]["commandDigest"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
    assert!(!lock_text.contains(&ws.display().to_string()));
    assert!(!lock_text.contains("fake-plugin"));

    let local_path = ws.join(".polyorch/local-state.json");
    let local: Value = serde_json::from_str(&fs::read_to_string(&local_path).unwrap()).unwrap();
    assert_eq!(local["schemaVersion"], 1);
    assert_eq!(local["platform"], "linux-x64");
    assert_eq!(local["plugins"][0]["id"], "fake");
    assert_eq!(local["plugins"][0]["kind"], "adapter");
    assert!(local["plugins"][0]["sha256"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
    assert_eq!(
        fs::metadata(&local_path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(ws.join(".polyorch"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );

    // Locked and frozen verify without rewriting lock/local-state.
    for flag in ["--locked", "--frozen"] {
        let lock_before = fs::read(ws.join("polyorch.lock")).unwrap();
        let local_before = fs::read(&local_path).unwrap();
        let out = run_with_path(&ws, &fakebin, &["run", "task:noop", flag, "--json"]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{flag} stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(lock_before, fs::read(ws.join("polyorch.lock")).unwrap());
        assert_eq!(local_before, fs::read(&local_path).unwrap());
    }

    // Tampered local-state digest is rejected under locked/frozen.
    let original_local = fs::read_to_string(&local_path).unwrap();
    let tampered = original_local.replace(
        local["plugins"][0]["sha256"].as_str().unwrap(),
        "sha256:0000000000000000000000000000000000000000000000000000000000000000",
    );
    fs::write(&local_path, &tampered).unwrap();
    for flag in ["--locked", "--frozen"] {
        let (code, v) = run_json(&ws, &fakebin, &["run", "task:noop", flag, "--json"]);
        assert_eq!(code, 2, "{v}");
        assert!(
            diagnostic_codes(&v)
                .iter()
                .any(|c| c == "POLYORCH_TOOL_DIGEST_MISMATCH"),
            "{v}"
        );
    }
    fs::write(&local_path, &original_local).unwrap();

    // Missing local-state record is rejected under locked mode.
    fs::remove_file(&local_path).unwrap();
    let (code, v) = run_json(&ws, &fakebin, &["run", "task:noop", "--locked", "--json"]);
    assert_eq!(code, 2, "{v}");
    assert!(
        diagnostic_codes(&v)
            .iter()
            .any(|c| c == "POLYORCH_LOCK_MISMATCH"),
        "{v}"
    );
    let out = run_with_path(&ws, &fakebin, &["run", "task:noop", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(local_path.is_file());

    // Tampered executable bytes are rejected by the locked local-state digest check.
    fs::write(&executable, format!("{plugin_script}\n# tampered\n")).unwrap();
    let (code, v) = run_json(&ws, &fakebin, &["run", "task:noop", "--locked", "--json"]);
    assert_eq!(code, 2, "{v}");
    assert!(
        diagnostic_codes(&v)
            .iter()
            .any(|c| c == "POLYORCH_TOOL_DIGEST_MISMATCH"),
        "{v}"
    );
    fs::write(&executable, &plugin_script).unwrap();

    // Malformed local-state is rejected instead of silently reset.
    let good_local = fs::read_to_string(&local_path).unwrap();
    fs::write(&local_path, "{not json").unwrap();
    let (code, v) = run_json(&ws, &fakebin, &["run", "task:noop", "--json"]);
    assert_eq!(code, 2, "{v}");
    assert!(
        diagnostic_codes(&v)
            .iter()
            .any(|c| c == "POLYORCH_LOCK_MISMATCH"),
        "{v}"
    );
    fs::write(&local_path, &good_local).unwrap();

    // Locked/frozen require commandDigest in the portable lock.
    let lock_path = ws.join("polyorch.lock");
    let good_lock = fs::read_to_string(&lock_path).unwrap();
    let mut mutated: Value = serde_json::from_str(&good_lock).unwrap();
    mutated["platforms"]["linux-x64"]["plugins"][0]
        .as_object_mut()
        .unwrap()
        .remove("commandDigest");
    fs::write(
        &lock_path,
        format!("{}\n", serde_json::to_string_pretty(&mutated).unwrap()),
    )
    .unwrap();
    let (code, v) = run_json(&ws, &fakebin, &["run", "task:noop", "--locked", "--json"]);
    assert_eq!(code, 2, "{v}");
    assert!(
        diagnostic_codes(&v)
            .iter()
            .any(|c| c == "POLYORCH_LOCK_MISMATCH"),
        "{v}"
    );
    fs::write(&lock_path, &good_lock).unwrap();

    // Release guard tracks the workspace-relative plugin executable.
    fs::write(ws.join(".gitignore"), ".polyorch/\n.pixi/\nout.txt\n").unwrap();
    let git = |args: &[&str]| {
        let status = Command::new("git")
            .current_dir(&ws)
            .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "init"]);
    let out = run_with_path(&ws, &fakebin, &["run", "task:noop", "--locked", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={}",
        String::from_utf8_lossy(&out.stdout)
    );
    fs::write(&executable, format!("{plugin_script}\n# modified\n")).unwrap();
    let (code, v) = run_json(&ws, &fakebin, &["run", "task:noop", "--locked", "--json"]);
    assert_eq!(code, 2, "{v}");
    assert!(
        diagnostic_codes(&v)
            .iter()
            .any(|c| c == "POLYORCH_RELEASE_TRACKED_INPUT_CHANGED"),
        "{v}"
    );
    let _ = fs::remove_dir_all(&ws);
}
