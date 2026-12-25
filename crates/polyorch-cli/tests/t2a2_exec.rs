//! T2A2-2 Docker/Podman ExecutionProvider CLI contracts: digest binding, mounts,
//! UID diagnostics, host-side copy/link, frozen verify-only, and no pull/network.

use serde_json::Value;
use std::fs;
use std::os::unix::fs::MetadataExt;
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
        "polyorch-exec-{tag}-{}-{}",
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
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        perms.set_mode(0o755);
    }
    fs::set_permissions(path, perms).unwrap();
}

fn clean_host_path() -> String {
    std::env::var("PATH")
        .unwrap_or_default()
        .split(':')
        .filter(|dir| {
            let dir = Path::new(dir);
            !dir.join("docker").is_file() && !dir.join("podman").is_file()
        })
        .collect::<Vec<_>>()
        .join(":")
}

const DIGEST: &str = "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn setup(tag: &str, uid: u32, gid: u32) -> (PathBuf, PathBuf, PathBuf) {
    let ws = temp_ws(tag);
    let fixture = repo().join("tests/fixtures/workspace-min");
    fs::copy(fixture.join("pixi.toml"), ws.join("pixi.toml")).unwrap();
    fs::copy(fixture.join("pixi.lock"), ws.join("pixi.lock")).unwrap();
    fs::create_dir_all(ws.join("native")).unwrap();
    fs::create_dir_all(ws.join(".git")).unwrap();
    fs::write(ws.join("src.txt"), "hello\n").unwrap();
    fs::write(
        ws.join("polyorch.toml"),
        format!(
            r#"[workspace]
name = "exec-ws"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "container"

[env.dev]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[exec.container]
provider = "docker"
image = "ubuntu:24.04"
digest = "{DIGEST}"
uid = {uid}
gid = {gid}
network = "none"
mounts = ["native"]

[tasks.run_container]
kind = "exec"
command = ["/bin/true"]
cwd = "native"
env_binding = "dev"
exec_binding = "container"

[tasks.copy_host]
kind = "copy"
from = "src.txt"
to = "out.txt"
replace = true
env_binding = "dev"
exec_binding = "container"
"#
        ),
    )
    .unwrap();
    let fakebin = ws.join("fakebin");
    let trace = ws.join("docker.trace");
    write_executable(
        &fakebin.join("pixi"),
        "#!/bin/sh\nif [ \"$1\" = \"install\" ]; then mkdir -p .pixi/envs/default/bin; fi\nif [ \"$1\" = \"shell-hook\" ]; then printf '{\"environment_variables\":{},\"activation_scripts\":[]}\n'; fi\nexit 0\n",
    );
    write_executable(
        &fakebin.join("docker"),
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}/docker.trace'\nexit 0\n",
            ws.display()
        ),
    );
    (ws, fakebin, trace)
}

fn run(ws: &Path, fakebin: &Path, args: &[&str]) -> Output {
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    Command::new(binary())
        .current_dir(ws)
        .env("PATH", path)
        .env("DOCKER_PASSWORD", "ambient-canary")
        .args(args)
        .output()
        .unwrap()
}

fn json(out: &Output) -> Value {
    let text = String::from_utf8_lossy(&out.stdout);
    let last = text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("");
    serde_json::from_str(last).unwrap_or_else(|e| {
        panic!(
            "invalid json {e}: {last}\nfull={text}\nstderr={}",
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

fn codes(v: &Value) -> Vec<String> {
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
fn docker_execution_provider_end_to_end_and_frozen_verify_only() {
    let ws = temp_ws("owner");
    fs::create_dir_all(ws.join("native")).unwrap();
    let meta = fs::metadata(&ws).unwrap();
    let (uid, gid) = (meta.uid(), meta.gid());
    let _ = fs::remove_dir_all(&ws);
    let (ws, fakebin, trace) = setup("e2e", uid, gid);
    let meta = fs::metadata(&ws).unwrap();
    let _ = (meta.uid(), meta.gid());

    // Built-in copy remains host-side and never invokes docker.
    let out = run(&ws, &fakebin, &["run", "task:copy_host", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(fs::read_to_string(ws.join("out.txt")).unwrap(), "hello\n");
    assert!(!trace.exists(), "host copy invoked container runtime");

    // Exec task wraps the command with digest/UID/network/mounts and clean env.
    let out = run(&ws, &fakebin, &["run", "task:run_container", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(trace_text.contains("run --rm --pull=missing --network none"));
    assert!(trace_text.contains(&format!("--user {uid}:{gid}")));
    assert!(trace_text.contains(&format!("ubuntu:24.04@{DIGEST}")));
    assert!(trace_text.contains(&format!("-w {}", ws.join("native").display())));
    assert!(trace_text.contains(&format!(
        "-v {}:{}:ro",
        ws.join(".git").display(),
        ws.join(".git").display()
    )));
    assert!(trace_text.contains(&format!(
        "-v {}:{}:ro",
        ws.join("native").display(),
        ws.join("native").display()
    )));
    assert!(!trace_text.contains("ambient-canary"));
    assert!(!trace_text.contains("DOCKER_PASSWORD"));

    let lock: Value =
        serde_json::from_str(&fs::read_to_string(ws.join("polyorch.lock")).unwrap()).unwrap();
    let exec = lock["platforms"]["linux-x64"]["providers"]["exec"]
        .as_array()
        .unwrap();
    assert_eq!(exec[0]["id"], "container");
    assert_eq!(exec[0]["locked"], true);
    assert_eq!(exec[0]["protocol"], "builtin-1");

    // Frozen: verify-only image inspect then run with --pull=never, no pull/network.
    let before = fs::read_to_string(&trace).unwrap();
    let out = run(
        &ws,
        &fakebin,
        &["run", "task:run_container", "--frozen", "--json"],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let after = fs::read_to_string(&trace).unwrap();
    assert!(after.len() > before.len());
    let new_lines = &after[before.len()..];
    assert!(new_lines.contains(&format!("image inspect ubuntu:24.04@{DIGEST}")));
    assert!(new_lines.contains("--pull=never"));
    assert!(!new_lines.contains(" pull "));

    // Doctor reports the container binding healthy with the fake runtime on PATH.
    let out = run(&ws, &fakebin, &["doctor", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    let doctor = json(&out);
    let item = doctor["data"]["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "exec:container")
        .expect("doctor exec item");
    assert_eq!(item["status"], "ok", "{item}");
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn uid_mismatch_and_missing_runtime_fail_without_fallback() {
    let ws = temp_ws("owner2");
    fs::create_dir_all(ws.join("native")).unwrap();
    let meta = fs::metadata(&ws).unwrap();
    let (uid, gid) = (meta.uid(), meta.gid());
    let _ = fs::remove_dir_all(&ws);
    let (ws, fakebin, _trace) = setup("errors", uid + 1, gid + 1);
    let out = run(&ws, &fakebin, &["run", "task:run_container", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    let v = json(&out);
    assert!(
        codes(&v).contains(&"POLYORCH_PROVIDER_EXEC_UID_MISMATCH".to_string()),
        "{v}"
    );
    let _ = fs::remove_dir_all(&ws);

    let (ws, fakebin, _trace) = setup("missing", uid, gid);
    fs::remove_file(fakebin.join("docker")).unwrap();
    let out = run(&ws, &fakebin, &["run", "task:run_container", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    let v = json(&out);
    assert!(
        codes(&v).contains(&"POLYORCH_TOOL_MISSING".to_string()),
        "{v}"
    );
    let _ = fs::remove_dir_all(&ws);
}
