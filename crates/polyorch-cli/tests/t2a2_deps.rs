//! T2A2-1 vcpkg/Conan DependencyProvider CLI contracts: native manifests/locks,
//! contribution flow, missing tool, locked/frozen behavior, and lock digests.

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
        "polyorch-deps-{tag}-{}-{}",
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

fn copy(src: &Path, dst: &Path) {
    fs::create_dir_all(dst.parent().unwrap()).unwrap();
    fs::copy(src, dst).unwrap();
}

fn clean_host_path() -> String {
    let path = std::env::var("PATH").unwrap_or_default();
    path.split(':')
        .filter(|dir| {
            let dir = Path::new(dir);
            !dir.join("vcpkg").is_file() && !dir.join("conan").is_file()
        })
        .collect::<Vec<_>>()
        .join(":")
}

fn setup_vcpkg(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
    let ws = temp_ws(tag);
    let fixture = repo().join("tests/fixtures/workspace-min");
    copy(&fixture.join("pixi.toml"), &ws.join("pixi.toml"));
    copy(&fixture.join("pixi.lock"), &ws.join("pixi.lock"));
    copy(
        &repo().join("tests/fixtures/deps-vcpkg/vcpkg.json"),
        &ws.join("vcpkg.json"),
    );
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "deps-ws"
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

[deps.cpp]
provider = "vcpkg"
manifest = "vcpkg.json"
triplet = "x64-linux"

[exec.host]
provider = "host"

[tasks.show_deps]
kind = "exec"
command = ["/bin/sh", "-c", "printf '%s' \"$VCPKG_INSTALLED_DIR\" > deps-env.txt"]
env_binding = "dev"
exec_binding = "host"
deps_binding = "cpp"
outputs = ["deps-env.txt"]
"#,
    )
    .unwrap();
    fs::write(ws.join("src.txt"), "hello\n").unwrap();
    let fakebin = ws.join("fakebin");
    let trace = ws.join("vcpkg.trace");
    write_executable(
        &fakebin.join("pixi"),
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}/pixi.trace'\nif [ \"$1\" = \"install\" ]; then mkdir -p .pixi/envs/default/bin; fi\nif [ \"$1\" = \"shell-hook\" ]; then printf '{{\"environment_variables\":{{}},\"activation_scripts\":[]}}\\n'; fi\nexit 0\n",
            ws.display()
        ),
    );
    write_executable(
        &fakebin.join("vcpkg"),
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nenv | sort >> '{}'\nroot=''\nfor arg in \"$@\"; do case \"$arg\" in --x-install-root=*) root=\"${{arg#--x-install-root=}}\";; esac; done\n[ -n \"$root\" ] && /bin/mkdir -p \"$root/vcpkg\" \"$root/x64-linux\" && echo ok > \"$root/vcpkg/status\" && echo ok > \"$root/x64-linux/.installed\"\nexit 0\n",
            trace.display(),
            trace.display()
        ),
    );
    fs::write(fakebin.join(".vcpkg-root"), b"").unwrap();
    (ws, fakebin, trace)
}

fn run_with_path(ws: &Path, path: &str, args: &[&str]) -> Output {
    Command::new(binary())
        .current_dir(ws)
        .env("PATH", path)
        .env("VCPKG_SECRET_CANARY", "do-not-pass")
        .args(args)
        .output()
        .unwrap()
}

fn terminal_json(out: &Output) -> Value {
    json_lines(out)
        .last()
        .cloned()
        .expect("execution NDJSON must end with runFinished")
}

fn json_output(out: &Output) -> Value {
    let text = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(text.trim()).unwrap_or_else(|e| {
        panic!(
            "invalid json {e}: {text}\nstderr={}",
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

#[test]
fn vcpkg_dependency_provider_end_to_end_and_lock_contract() {
    let (ws, fakebin, trace) = setup_vcpkg("e2e");
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let deps_env = fs::read_to_string(ws.join("deps-env.txt")).unwrap();
    assert!(
        deps_env.ends_with("/.polyorch/deps/vcpkg/cpp/system"),
        "{deps_env}"
    );
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(trace_text.contains("install --triplet=x64-linux"));
    assert!(trace_text.contains("--x-manifest-root="));
    assert!(trace_text.contains("--x-install-root="));
    assert!(!trace_text.contains("VCPKG_SECRET_CANARY"));
    assert!(!trace_text.contains("do-not-pass"));

    let lock_text = fs::read_to_string(ws.join("polyorch.lock")).unwrap();
    let lock: Value = serde_json::from_str(&lock_text).unwrap();
    let deps = lock["platforms"]["linux-x64"]["providers"]["deps"]
        .as_array()
        .expect("deps provider locks");
    assert_eq!(deps.len(), 1);
    assert_eq!(deps[0]["id"], "cpp");
    assert_eq!(deps[0]["locked"], true);
    assert_eq!(deps[0]["protocol"], "builtin-1");
    assert_eq!(deps[0]["lockPath"], "vcpkg.json");
    assert!(deps[0]["lockDigest"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
    assert!(!lock_text.contains(&ws.display().to_string()));
    assert!(!lock_text.contains("fmt"));
    let native_locks = &lock["inputDigests"]["nativeLocks"];
    assert!(native_locks.get("vcpkg.json").is_some());
    assert_eq!(
        fs::read(ws.join("vcpkg.json")).unwrap(),
        fs::read(repo().join("tests/fixtures/deps-vcpkg/vcpkg.json")).unwrap()
    );

    // --locked re-materializes without rewriting the lock or native manifest.
    let lock_before = fs::read(ws.join("polyorch.lock")).unwrap();
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--locked", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(lock_before, fs::read(ws.join("polyorch.lock")).unwrap());

    // --frozen verifies only and never invokes vcpkg.
    let trace_before = fs::read_to_string(&trace).unwrap();
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--frozen", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(trace_before, fs::read_to_string(&trace).unwrap());

    // Missing prefix fails frozen verification; missing tool fails default/locked.
    fs::remove_dir_all(ws.join(".polyorch/deps/vcpkg/cpp/system")).unwrap();
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--frozen", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    let v = terminal_json(&out);
    let codes: Vec<&str> = v["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["code"].as_str())
        .collect();
    assert!(
        codes.contains(&"POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"),
        "{codes:?}"
    );
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(out.status.code(), Some(0));

    // Tampered manifest is rejected by lock input digests under --locked/--frozen.
    fs::write(ws.join("vcpkg.json"), "{\"name\":\"changed\"}").unwrap();
    for flag in ["--locked", "--frozen"] {
        let out = run_with_path(&ws, &path, &["run", "task:show_deps", flag, "--json"]);
        assert_eq!(out.status.code(), Some(2));
        let v = json_output(&out);
        let codes: Vec<&str> = v["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|d| d["code"].as_str())
            .collect();
        assert!(
            codes.contains(&"POLYORCH_LOCK_INPUT_DIGEST_MISMATCH"),
            "{flag}: {codes:?}"
        );
    }
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn missing_vcpkg_fails_without_silent_fallback() {
    let (ws, fakebin, _trace) = setup_vcpkg("missing");
    fs::remove_file(fakebin.join("vcpkg")).unwrap();
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    let v = terminal_json(&out);
    let codes: Vec<&str> = v["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["code"].as_str())
        .collect();
    assert!(codes.contains(&"POLYORCH_TOOL_MISSING"), "{codes:?}");
    assert!(!ws.join(".polyorch/deps/vcpkg/cpp/system").exists());
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn conan_dependency_provider_lock_and_frozen_contract() {
    let ws = temp_ws("conan");
    let fixture = repo().join("tests/fixtures/workspace-min");
    copy(&fixture.join("pixi.toml"), &ws.join("pixi.toml"));
    copy(&fixture.join("pixi.lock"), &ws.join("pixi.lock"));
    copy(
        &repo().join("tests/fixtures/deps-conan/conanfile.py"),
        &ws.join("conanfile.py"),
    );
    copy(
        &repo().join("tests/fixtures/deps-conan/conan.lock"),
        &ws.join("conan.lock"),
    );
    copy(
        &repo().join("tests/fixtures/deps-conan/conan-profile"),
        &ws.join("conan-profile"),
    );
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "deps-conan"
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

[deps.cpp]
provider = "conan"
manifest = "conanfile.py"
lockfile = "conan.lock"
profile = "conan-profile"
conan_home = "custom-conan-home"

[exec.host]
provider = "host"

[tasks.noop]
kind = "copy"
from = "src.txt"
to = "out.txt"
replace = true
deps_binding = "cpp"

[tasks.conan_env]
kind = "exec"
command = ["/bin/sh", "-c", "printf '%s\\n%s' \"$CMAKE_TOOLCHAIN_FILE\" \"$CMAKE_PREFIX_PATH\" > conan-env.txt"]
env_binding = "dev"
exec_binding = "host"
deps_binding = "cpp"
outputs = ["conan-env.txt"]
"#,
    )
    .unwrap();
    fs::write(ws.join("src.txt"), "hello\n").unwrap();
    let fakebin = ws.join("fakebin");
    let trace = ws.join("conan.trace");
    write_executable(
        &fakebin.join("pixi"),
        "#!/bin/sh\nif [ \"$1\" = \"install\" ]; then mkdir -p .pixi/envs/default/bin; fi\nif [ \"$1\" = \"shell-hook\" ]; then printf '{\"environment_variables\":{},\"activation_scripts\":[]}\n'; fi\nexit 0\n",
    );
    write_executable(
        &fakebin.join("conan"),
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}/conan.trace'\nprintf 'CONAN_HOME=%s\\n' \"$CONAN_HOME\" >> '{}/conan.trace'\nout=''\nprev=''\nfor arg in \"$@\"; do if [ \"$prev\" = \"--output-folder\" ]; then out=\"$arg\"; fi; prev=\"$arg\"; done\nmkdir -p \"$out\"\necho ok > \"$out/conan_toolchain.cmake\"\nexit 0\n",
            ws.display(),
            ws.display()
        ),
    );
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["run", "task:conan_env", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(trace_text.contains("install conanfile.py --lockfile conan.lock"));
    assert!(trace_text.contains("--profile:host conan-profile"));
    assert!(
        trace_text.contains(&format!(
            "CONAN_HOME={}",
            ws.join("custom-conan-home/system").display()
        )),
        "{trace_text}"
    );
    assert!(ws.join("custom-conan-home/system").is_dir());
    let conan_env = fs::read_to_string(ws.join("conan-env.txt")).unwrap();
    assert!(
        conan_env.contains(".polyorch/deps/conan/cpp/system/conan_toolchain.cmake"),
        "{conan_env}"
    );
    assert!(
        conan_env.contains(".polyorch/deps/conan/cpp/system"),
        "{conan_env}"
    );
    let lock: Value =
        serde_json::from_str(&fs::read_to_string(ws.join("polyorch.lock")).unwrap()).unwrap();
    let deps = lock["platforms"]["linux-x64"]["providers"]["deps"]
        .as_array()
        .unwrap();
    assert_eq!(deps[0]["id"], "cpp");
    assert_eq!(deps[0]["lockPath"], "conan.lock");
    assert!(deps[0]["lockDigest"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
    assert!(lock["inputDigests"]["nativeLocks"]
        .get("conanfile.py")
        .is_some());
    assert!(lock["inputDigests"]["nativeLocks"]
        .get("conan.lock")
        .is_some());
    assert!(lock["inputDigests"]["nativeLocks"]
        .get("conan-profile")
        .is_some());

    let trace_before = fs::read_to_string(&trace).unwrap();
    let out = run_with_path(&ws, &path, &["run", "task:conan_env", "--frozen", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    assert_eq!(trace_before, fs::read_to_string(&trace).unwrap());

    let out = run_with_path(&ws, &path, &["doctor", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    let doctor = json_output(&out);
    let item = doctor["data"]["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "deps:cpp")
        .expect("doctor deps item");
    assert_eq!(item["status"], "ok", "{item}");
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn conda_environment_provider_end_to_end_and_frozen_contract() {
    let ws = temp_ws("conda-cli");
    copy(
        &repo().join("tests/fixtures/deps-conda/environment.yml"),
        &ws.join("environment.yml"),
    );
    copy(
        &repo().join("tests/fixtures/deps-conda/conda.lock"),
        &ws.join("conda.lock"),
    );
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "conda-ws"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "conda"
manifest = "environment.yml"
lockfile = "conda.lock"
environment = "default"

[exec.host]
provider = "host"

[tasks.show_env]
kind = "exec"
command = ["/bin/sh", "-c", "printf '%s' \"$CONDA_PREFIX\" > conda-env.txt"]
env_binding = "dev"
exec_binding = "host"
outputs = ["conda-env.txt"]
"#,
    )
    .unwrap();
    let fakebin = ws.join("fakebin");
    let trace = ws.join("conda.trace");
    write_executable(
        &fakebin.join("conda"),
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}/conda.trace'\nmkdir -p .polyorch/envs/conda/default/conda-meta\nexit 0\n",
            ws.display()
        ),
    );
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["run", "task:show_env", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let conda_prefix = fs::read_to_string(ws.join("conda-env.txt")).unwrap();
    assert!(
        conda_prefix.ends_with("/.polyorch/envs/conda/default"),
        "{conda_prefix}"
    );
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(trace_text.contains("env create --file environment.yml"));

    let lock: Value =
        serde_json::from_str(&fs::read_to_string(ws.join("polyorch.lock")).unwrap()).unwrap();
    let env = lock["platforms"]["linux-x64"]["providers"]["env"]
        .as_array()
        .unwrap();
    assert_eq!(env[0]["id"], "dev");
    assert_eq!(env[0]["lockPath"], "conda.lock");
    assert!(env[0]["lockDigest"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
    assert!(lock["inputDigests"]["nativeLocks"]
        .get("environment.yml")
        .is_some());
    assert!(lock["inputDigests"]["nativeLocks"]
        .get("conda.lock")
        .is_some());

    let trace_before = fs::read_to_string(&trace).unwrap();
    let out = run_with_path(&ws, &path, &["run", "task:show_env", "--frozen", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(trace_before, fs::read_to_string(&trace).unwrap());

    fs::write(ws.join("environment.yml"), "name: changed\n").unwrap();
    let out = run_with_path(&ws, &path, &["run", "task:show_env", "--locked", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    let v = json_output(&out);
    let codes: Vec<&str> = v["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["code"].as_str())
        .collect();
    assert!(
        codes.contains(&"POLYORCH_LOCK_INPUT_DIGEST_MISMATCH"),
        "{codes:?}"
    );
    let out = run_with_path(&ws, &path, &["doctor", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    let doctor = json_output(&out);
    let item = doctor["data"]["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "env:dev")
        .expect("doctor env item");
    assert_eq!(item["status"], "ok", "{item}");
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn multiple_vcpkg_bindings_use_distinct_prefixes_and_env() {
    let (ws, fakebin, trace) = setup_vcpkg("multi");
    fs::copy(ws.join("vcpkg.json"), ws.join("vcpkg-a.json")).unwrap();
    fs::write(
        ws.join("vcpkg-b.json"),
        r#"{"name":"acme-cpp-b","version-string":"1.0.0","builtin-baseline":"0000000000000000000000000000000000000000","dependencies":[]}"#,
    )
    .unwrap();
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "deps-multi"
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

[deps.a]
provider = "vcpkg"
manifest = "vcpkg-a.json"
triplet = "x64-linux"

[deps.b]
provider = "vcpkg"
manifest = "vcpkg-b.json"
triplet = "x64-linux"

[exec.host]
provider = "host"

[tasks.show_a]
kind = "exec"
command = ["/bin/sh", "-c", "printf '%s' \"$VCPKG_INSTALLED_DIR\" > deps-a.txt"]
env_binding = "dev"
exec_binding = "host"
deps_binding = "a"
outputs = ["deps-a.txt"]

[tasks.show_b]
kind = "exec"
command = ["/bin/sh", "-c", "printf '%s' \"$VCPKG_INSTALLED_DIR\" > deps-b.txt"]
env_binding = "dev"
exec_binding = "host"
deps_binding = "b"
outputs = ["deps-b.txt"]
"#,
    )
    .unwrap();
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    for (task, id) in [("show_a", "a"), ("show_b", "b")] {
        let out = run_with_path(&ws, &path, &["run", &format!("task:{task}"), "--json"]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let value = fs::read_to_string(ws.join(format!("deps-{id}.txt"))).unwrap();
        assert!(
            value.ends_with(&format!("/.polyorch/deps/vcpkg/{id}/system")),
            "binding {id}: {value}"
        );
    }
    assert!(ws.join(".polyorch/deps/vcpkg/a/system").is_dir());
    assert!(ws.join(".polyorch/deps/vcpkg/b/system").is_dir());
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(trace_text.contains(".polyorch/deps/vcpkg/a/system"));
    assert!(trace_text.contains(".polyorch/deps/vcpkg/b/system"));
    let lock: Value =
        serde_json::from_str(&fs::read_to_string(ws.join("polyorch.lock")).unwrap()).unwrap();
    let ids: Vec<&str> = lock["platforms"]["linux-x64"]["providers"]["deps"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|entry| entry["id"].as_str())
        .collect();
    assert_eq!(ids, vec!["a", "b"]);
    let _ = fs::remove_dir_all(&ws);
}

struct ToolchainCase {
    ws: PathBuf,
    fakebin: PathBuf,
    host_trace: PathBuf,
    pixi_trace: PathBuf,
    pixi_vcpkg_trace: PathBuf,
}

fn setup_toolchain_case(
    tag: &str,
    pixi_has_vcpkg: bool,
    with_dep_toolchain: bool,
) -> ToolchainCase {
    let ws = temp_ws(tag);
    let fixture = repo().join("tests/fixtures/workspace-min");
    copy(&fixture.join("pixi.toml"), &ws.join("pixi.toml"));
    copy(&fixture.join("pixi.lock"), &ws.join("pixi.lock"));
    copy(
        &repo().join("tests/fixtures/deps-vcpkg/vcpkg.json"),
        &ws.join("vcpkg.json"),
    );
    let toolchain_line = if with_dep_toolchain {
        "toolchain = \"tc\"\n"
    } else {
        ""
    };
    fs::write(
        ws.join("polyorch.toml"),
        format!(
            r#"[workspace]
name = "deps-toolchain"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "sys"
exec = "host"

[env.sys]
provider = "system"

[env.tc]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[deps.cpp]
provider = "vcpkg"
manifest = "vcpkg.json"
triplet = "x64-linux"
{toolchain_line}
[exec.host]
provider = "host"

[tasks.show_deps]
kind = "exec"
command = ["/bin/sh", "-c", "printf '%s\\n%s' \"$PATH\" \"$VCPKG_INSTALLED_DIR\" > deps-env.txt"]
env_binding = "sys"
exec_binding = "host"
deps_binding = "cpp"
outputs = ["deps-env.txt"]
"#
        ),
    )
    .unwrap();
    fs::write(ws.join("src.txt"), "hello\n").unwrap();
    let fakebin = ws.join("fakebin");
    let host_trace = ws.join("host-vcpkg.trace");
    let pixi_trace = ws.join("pixi.trace");
    let pixi_vcpkg_trace = ws.join("pixi-vcpkg.trace");
    let extra_setup = if pixi_has_vcpkg {
        "mkdir -p .pixi/envs/default/share/vcpkg .pixi/envs/default/bin; : > .pixi/envs/default/share/vcpkg/.vcpkg-root; cp fake-env-tools/vcpkg .pixi/envs/default/bin/vcpkg; chmod +x .pixi/envs/default/bin/vcpkg;\n".to_string()
    } else {
        String::new()
    };
    write_executable(
        &fakebin.join("pixi"),
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{pixi_trace}'\nif [ \"$1\" = \"install\" ]; then mkdir -p .pixi/envs/default/bin; {extra_setup}fi\nif [ \"$1\" = \"shell-hook\" ]; then printf '{{\"environment_variables\":{{}},\"activation_scripts\":[]}}\\n'; fi\nexit 0\n",
            pixi_trace = pixi_trace.display()
        ),
    );
    write_executable(
        &fakebin.join("vcpkg"),
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{host_trace}'\nexit 0\n",
            host_trace = host_trace.display()
        ),
    );
    fs::write(fakebin.join(".vcpkg-root"), b"").unwrap();
    if pixi_has_vcpkg {
        write_executable(
            &ws.join("fake-env-tools/vcpkg"),
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{trace}'\nprintf 'PATH=%s\\n' \"$PATH\" >> '{trace}'\nprintf 'VCPKG_INSTALLED_DIR=%s\\n' \"$VCPKG_INSTALLED_DIR\" >> '{trace}'\nexit 0\n",
                trace = pixi_vcpkg_trace.display()
            ),
        );
    }
    ToolchainCase {
        ws,
        fakebin,
        host_trace,
        pixi_trace,
        pixi_vcpkg_trace,
    }
}

#[test]
fn deps_toolchain_env_activation_reaches_provider_context() {
    let case = setup_toolchain_case("toolchain-ctx", true, true);
    let path = format!("{}:{}", case.fakebin.display(), clean_host_path());
    let out = run_with_path(&case.ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let deps_env = fs::read_to_string(case.ws.join("deps-env.txt")).unwrap();
    assert!(
        deps_env.ends_with("/.polyorch/deps/vcpkg/cpp/tc"),
        "{deps_env}"
    );
    let pixi_trace = fs::read_to_string(&case.pixi_trace).unwrap_or_default();
    assert!(
        pixi_trace.contains("install"),
        "toolchain env was not materialized: {pixi_trace}"
    );
    let provider_trace =
        fs::read_to_string(&case.pixi_vcpkg_trace).expect("toolchain env vcpkg should run");
    assert!(
        provider_trace.contains("install --triplet=x64-linux"),
        "{provider_trace}"
    );
    let path_line = provider_trace
        .lines()
        .find(|line| line.starts_with("PATH="))
        .unwrap_or_default();
    assert!(
        path_line.contains(".pixi/envs/default/bin"),
        "provider PATH did not use toolchain env: {path_line}"
    );
    assert!(
        !path_line.contains("fakebin"),
        "provider PATH leaked host PATH: {path_line}"
    );
    assert!(
        !case.host_trace.exists(),
        "host vcpkg should not run when toolchain env supplies the tool"
    );
    let _ = fs::remove_dir_all(&case.ws);
}

#[test]
fn deps_toolchain_missing_tool_fails_closed_no_host_fallback() {
    let case = setup_toolchain_case("toolchain-missing", false, true);
    let path = format!("{}:{}", case.fakebin.display(), clean_host_path());
    let out = run_with_path(&case.ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    let v = terminal_json(&out);
    let diag = v["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == "POLYORCH_TOOL_MISSING")
        .unwrap_or_else(|| panic!("missing POLYORCH_TOOL_MISSING: {v}"));
    assert_eq!(diag["detail"]["toolchain"], "tc", "{diag}");
    assert!(
        diag["help"]
            .as_str()
            .is_some_and(|help| help.contains("tc")),
        "{diag}"
    );
    assert!(
        !case.host_trace.exists(),
        "host vcpkg must not be used as a fallback"
    );
    assert!(!case.ws.join(".polyorch/deps/vcpkg/cpp/tc").exists());
    let _ = fs::remove_dir_all(&case.ws);
}

#[test]
fn cli_toolchain_override_switches_dep_resolution() {
    let case = setup_toolchain_case("toolchain-override", true, false);
    let path = format!("{}:{}", case.fakebin.display(), clean_host_path());
    let out = run_with_path(&case.ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        case.host_trace.exists(),
        "legacy config should use host vcpkg without --toolchain"
    );
    assert!(
        !case.pixi_trace.exists(),
        "unreferenced pixi env should not materialize without --toolchain"
    );
    assert!(!case.pixi_vcpkg_trace.exists());

    // --env only overrides target/task env; it does not switch deps toolchain.
    let out = run_with_path(
        &case.ws,
        &path,
        &["run", "task:show_deps", "--env", "tc", "--json"],
    );
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    assert!(
        !case.pixi_vcpkg_trace.exists(),
        "--env must not change dependency tool resolution"
    );

    let host_trace_before = fs::read_to_string(&case.host_trace).unwrap_or_default();
    let out = run_with_path(
        &case.ws,
        &path,
        &["run", "task:show_deps", "--toolchain", "tc", "--json"],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        case.pixi_vcpkg_trace.exists(),
        "--toolchain tc should use pixi env vcpkg"
    );
    assert_eq!(
        host_trace_before,
        fs::read_to_string(&case.host_trace).unwrap_or_default(),
        "host vcpkg must not run under --toolchain tc"
    );

    // --env and --toolchain compose.
    let out = run_with_path(
        &case.ws,
        &path,
        &[
            "run",
            "task:show_deps",
            "--env",
            "sys",
            "--toolchain",
            "tc",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(0), "{:?}", out);

    let out = run_with_path(
        &case.ws,
        &path,
        &["list", "--toolchain", "missing", "--json"],
    );
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    let v = json_output(&out);
    assert_eq!(
        v["diagnostics"][0]["code"], "POLYORCH_CONFIG_UNKNOWN_ENV_BINDING",
        "{v}"
    );
    let _ = fs::remove_dir_all(&case.ws);
}

#[test]
fn deps_toolchain_switch_keeps_composite_local_state_records() {
    let case = setup_toolchain_case("toolchain-state-switch", true, false);
    let path = format!("{}:{}", case.fakebin.display(), clean_host_path());
    let out = run_with_path(&case.ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    let out = run_with_path(
        &case.ws,
        &path,
        &["run", "task:show_deps", "--toolchain", "tc", "--json"],
    );
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    assert!(case.ws.join(".polyorch/deps/vcpkg/cpp/system").is_dir());
    assert!(case.ws.join(".polyorch/deps/vcpkg/cpp/tc").is_dir());
    let state: Value = serde_json::from_str(
        &fs::read_to_string(case.ws.join(".polyorch/local-state.json")).unwrap(),
    )
    .unwrap();
    let records = state["depsTools"].as_array().expect("depsTools records");
    for toolchain in ["system", "tc"] {
        assert!(
            records.iter().any(|r| {
                r["provider"] == "vcpkg" && r["id"] == "cpp" && r["toolchain"] == toolchain
            }),
            "missing {toolchain} record: {records:?}"
        );
    }
    let _ = fs::remove_dir_all(&case.ws);
}

#[test]
fn execution_materializes_only_plan_referenced_deps_and_toolchain_envs() {
    let ws = temp_ws("scoped-exec");
    let fixture = repo().join("tests/fixtures/workspace-min");
    copy(&fixture.join("pixi.toml"), &ws.join("pixi.toml"));
    copy(&fixture.join("pixi.lock"), &ws.join("pixi.lock"));
    copy(
        &repo().join("tests/fixtures/deps-vcpkg/vcpkg.json"),
        &ws.join("vcpkg.json"),
    );
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "scoped-exec"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "sys"
exec = "host"

[env.sys]
provider = "system"

[env.tc]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[deps.used]
provider = "vcpkg"
manifest = "vcpkg.json"
triplet = "x64-linux"
toolchain = "sys"

[deps.unused]
provider = "vcpkg"
manifest = "vcpkg.json"
triplet = "x64-linux"
toolchain = "tc"

[exec.host]
provider = "host"

[tasks.show_used]
kind = "exec"
command = ["/bin/sh", "-c", "printf '%s' \"$VCPKG_INSTALLED_DIR\" > used.txt"]
env_binding = "sys"
exec_binding = "host"
deps_binding = "used"
outputs = ["used.txt"]
"#,
    )
    .unwrap();
    let fakebin = ws.join("fakebin");
    let pixi_trace = ws.join("pixi.trace");
    let host_trace = ws.join("host.trace");
    write_executable(
        &fakebin.join("pixi"),
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nif [ \"$1\" = \"install\" ]; then mkdir -p .pixi/envs/default/bin; fi\nif [ \"$1\" = \"shell-hook\" ]; then printf '{{\"environment_variables\":{{}},\"activation_scripts\":[]}}\\n'; fi\nexit 0\n",
            pixi_trace.display()
        ),
    );
    write_executable(
        &fakebin.join("vcpkg"),
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nroot=''\nfor arg in \"$@\"; do case \"$arg\" in --x-install-root=*) root=\"${{arg#--x-install-root=}}\";; esac; done\n[ -n \"$root\" ] && /bin/mkdir -p \"$root/vcpkg\" \"$root/x64-linux\" && echo ok > \"$root/vcpkg/status\" && echo ok > \"$root/x64-linux/.installed\"\nexit 0\n",
            host_trace.display()
        ),
    );
    fs::write(fakebin.join(".vcpkg-root"), b"").unwrap();
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["run", "task:show_used", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!pixi_trace.exists(), "unused dependency toolchain env ran");
    let trace = fs::read_to_string(&host_trace).unwrap();
    assert!(trace.contains(".polyorch/deps/vcpkg/used/sys"), "{trace}");
    assert!(!trace.contains("deps/vcpkg/unused"), "{trace}");
    assert!(ws.join(".polyorch/deps/vcpkg/used/sys").is_dir());
    assert!(!ws.join(".polyorch/deps/vcpkg/unused").exists());
    let value = fs::read_to_string(ws.join("used.txt")).unwrap();
    assert!(value.ends_with("/.polyorch/deps/vcpkg/used/sys"), "{value}");
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn frozen_execution_ignores_unreferenced_dependency_state() {
    let ws = temp_ws("frozen-scoped");
    let fixture = repo().join("tests/fixtures/workspace-min");
    copy(&fixture.join("pixi.toml"), &ws.join("pixi.toml"));
    copy(&fixture.join("pixi.lock"), &ws.join("pixi.lock"));
    copy(
        &repo().join("tests/fixtures/deps-conan/conanfile.py"),
        &ws.join("conanfile.py"),
    );
    copy(
        &repo().join("tests/fixtures/deps-conan/conan.lock"),
        &ws.join("conan.lock"),
    );
    copy(
        &repo().join("tests/fixtures/deps-conan/conan-profile"),
        &ws.join("conan-profile"),
    );
    copy(
        &repo().join("tests/fixtures/deps-vcpkg/vcpkg.json"),
        &ws.join("vcpkg.json"),
    );
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "frozen-scoped"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "tc"
exec = "host"

[env.tc]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[deps.used]
provider = "vcpkg"
manifest = "vcpkg.json"
triplet = "x64-linux"
toolchain = "tc"

[deps.unused]
provider = "conan"
manifest = "conanfile.py"
lockfile = "conan.lock"
profile = "conan-profile"
toolchain = "tc"

[exec.host]
provider = "host"

[tasks.show_used]
kind = "exec"
command = ["/bin/sh", "-c", "printf '%s' \"$VCPKG_INSTALLED_DIR\" > used.txt"]
env_binding = "tc"
exec_binding = "host"
deps_binding = "used"
outputs = ["used.txt"]
"#,
    )
    .unwrap();
    let fakebin = ws.join("fakebin");
    write_executable(
        &fakebin.join("pixi"),
        "#!/bin/sh\nif [ \"$1\" = \"install\" ]; then mkdir -p .pixi/envs/default/bin .pixi/envs/default/share/vcpkg; cp env-tools/* .pixi/envs/default/bin/; chmod +x .pixi/envs/default/bin/*; : > .pixi/envs/default/share/vcpkg/.vcpkg-root; fi\nif [ \"$1\" = \"shell-hook\" ]; then printf '{\"environment_variables\":{},\"activation_scripts\":[]}\\n'; fi\nexit 0\n",
    );
    write_executable(
        &ws.join("env-tools/vcpkg"),
        "#!/bin/sh\nroot=''\nfor arg in \"$@\"; do case \"$arg\" in --x-install-root=*) root=\"${arg#--x-install-root=}\";; esac; done\n[ -n \"$root\" ] && /bin/mkdir -p \"$root/vcpkg\" \"$root/x64-linux\" && echo ok > \"$root/vcpkg/status\" && echo ok > \"$root/x64-linux/.installed\"\nexit 0\n",
    );
    write_executable(&ws.join("env-tools/conan"), "#!/bin/sh\nexit 0\n");
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["run", "task:show_used", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(ws.join(".polyorch/deps/vcpkg/used/tc").is_dir());
    assert!(!ws.join(".polyorch/deps/conan/unused").exists());
    let out = run_with_path(&ws, &path, &["run", "task:show_used", "--frozen", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn locked_materialization_failure_restores_previous_dependency_state() {
    let (ws, fakebin, _trace) = setup_vcpkg("locked-restore");
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let prefix = ws.join(".polyorch/deps/vcpkg/cpp/system");
    fs::write(prefix.join("old-marker"), b"old").unwrap();
    let state_before = fs::read(ws.join(".polyorch/local-state.json")).unwrap();
    write_executable(
        &fakebin.join("vcpkg"),
        "#!/bin/sh\nroot=''\nfor arg in \"$@\"; do case \"$arg\" in --x-install-root=*) root=\"${arg#--x-install-root=}\";; esac; done\nmkdir -p \"$root\"\ntouch \"$root/partial\"\nexit 1\n",
    );
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--locked", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    assert!(
        prefix.join("old-marker").is_file(),
        "old prefix not restored"
    );
    assert!(
        !prefix.join("partial").exists(),
        "partial new state left behind"
    );
    assert_eq!(
        state_before,
        fs::read(ws.join(".polyorch/local-state.json")).unwrap()
    );
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn deps_install_subset_scopes_deps_and_toolchain_envs() {
    let (ws, fakebin, _pixi_trace, _env_trace, host_trace) =
        setup_deps_install_workspace("install-subset", Some("tc"));
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "deps-install-subset"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "tc"
exec = "host"

[env.tc]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[env.extra]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[deps.vp]
provider = "vcpkg"
manifest = "vcpkg.json"
triplet = "x64-linux"
toolchain = "tc"

[deps.cn]
provider = "conan"
manifest = "conanfile.py"
lockfile = "conan.lock"
toolchain = "extra"

[exec.host]
provider = "host"
"#,
    )
    .unwrap();
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["deps", "install", "vp", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let lines = json_lines(&out);
    assert_eq!(lines[0]["envBindings"], serde_json::json!(["tc"]));
    let started: Vec<&str> = lines
        .iter()
        .filter(|line| line["type"] == "taskStarted")
        .filter_map(|line| line["taskId"].as_str())
        .collect();
    assert_eq!(started, vec!["env-tc", "deps-vp"]);
    assert!(!ws.join(".polyorch/deps/conan/cn").exists());
    assert!(!ws.join(".polyorch/conan-home/cn").exists());
    assert!(!host_trace.exists());
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn locked_rebuilds_tampered_fingerprint_but_frozen_rejects_it() {
    let (ws, fakebin, trace) = setup_vcpkg("locked-fingerprint");
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    let state_path = ws.join(".polyorch/local-state.json");
    let mut state: Value = serde_json::from_str(&fs::read_to_string(&state_path).unwrap()).unwrap();
    state["dependencyStates"][0]["fingerprint"] = serde_json::json!("sha256:tampered");
    fs::write(&state_path, serde_json::to_vec_pretty(&state).unwrap()).unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&state_path, fs::Permissions::from_mode(0o600)).unwrap();
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--frozen", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    let frozen = terminal_json(&out);
    assert!(frozen["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"));
    let trace_before = fs::read_to_string(&trace).unwrap();
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--locked", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    assert_ne!(fs::read_to_string(&trace).unwrap(), trace_before);
    let repaired: Value = serde_json::from_str(&fs::read_to_string(&state_path).unwrap()).unwrap();
    assert_ne!(
        repaired["dependencyStates"][0]["fingerprint"],
        "sha256:tampered"
    );
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--frozen", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn unreferenced_dependency_manifest_is_not_probed() {
    let (ws, fakebin, _trace) = setup_vcpkg("unused-invalid");
    let cfg = fs::read_to_string(ws.join("polyorch.toml")).unwrap();
    let cfg = cfg.replace(
        "[exec.host]",
        "[deps.bad]\nprovider = \"vcpkg\"\nmanifest = \"missing-vcpkg.json\"\ntriplet = \"x64-linux\"\n\n[exec.host]",
    );
    fs::write(ws.join("polyorch.toml"), cfg).unwrap();
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let out = run_with_path(&ws, &path, &["deps", "install", "cpp", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!ws.join(".polyorch/deps/vcpkg/bad").exists());
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn shared_dependency_materializes_once_and_needs_does_not_propagate_env() {
    let (ws, fakebin, trace) = setup_vcpkg("shared-needs");
    fs::write(
        ws.join("b.toml"),
        "[build]\ncommand = [\"/bin/sh\", \"-c\", \"printf '%s' \\\"$VCPKG_INSTALLED_DIR\\\" > b-out.txt\"]\n",
    )
    .unwrap();
    fs::write(
        ws.join("a.toml"),
        "[build]\ncommand = [\"/bin/sh\", \"-c\", \"printf '%s' \\\"${VCPKG_INSTALLED_DIR:-unset}\\\" > a-out.txt\"]\n",
    )
    .unwrap();
    let cfg = fs::read_to_string(ws.join("polyorch.toml")).unwrap();
    let cfg = cfg.replace(
        "[exec.host]",
        "[targets.b]\nadapter = \"process\"\nmanifest = \"b.toml\"\ndeps = \"cpp\"\n\n[targets.a]\nadapter = \"process\"\nmanifest = \"a.toml\"\nneeds = [\"target:b\"]\n\n[exec.host]",
    );
    fs::write(ws.join("polyorch.toml"), cfg).unwrap();
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["build", "target:a", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert_eq!(
        trace_text
            .lines()
            .filter(|line| line.starts_with("install "))
            .count(),
        1,
        "shared binding materialized more than once: {trace_text}"
    );
    let b_out = fs::read_to_string(ws.join("b-out.txt")).unwrap();
    assert!(
        b_out.ends_with("/.polyorch/deps/vcpkg/cpp/system"),
        "{b_out}"
    );
    assert_eq!(fs::read_to_string(ws.join("a-out.txt")).unwrap(), "unset");
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn default_deps_rejects_symlinked_conan_home_before_backup() {
    let (ws, fakebin, _pixi_trace, _env_trace, _host_trace) =
        setup_deps_install_workspace("symlink-home-cli", Some("tc"));
    let home = ws.join(".polyorch/conan-home/cn/tc");
    fs::create_dir_all(home.parent().unwrap()).unwrap();
    let ambient = ws.join("ambient-conan");
    fs::create_dir_all(&ambient).unwrap();
    std::os::unix::fs::symlink(&ambient, &home).unwrap();
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["deps", "install", "cn", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    let v = terminal_json(&out);
    assert!(
        v["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "POLYORCH_PROVIDER_CONAN_HOME_INVALID"),
        "{v}"
    );
    assert!(
        fs::symlink_metadata(&home)
            .unwrap()
            .file_type()
            .is_symlink(),
        "symlink home was moved or replaced"
    );
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn backup_prepare_failure_preserves_existing_prefix() {
    let (ws, fakebin, _trace) = setup_vcpkg("backup-perm");
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    let parent = ws.join(".polyorch/deps/vcpkg/cpp");
    let prefix = parent.join("system");
    fs::write(prefix.join("old-marker"), b"old").unwrap();
    let state_path = ws.join(".polyorch/local-state.json");
    let mut state: Value = serde_json::from_str(&fs::read_to_string(&state_path).unwrap()).unwrap();
    state["dependencyStates"][0]["fingerprint"] = serde_json::json!("sha256:force-rebuild");
    fs::write(&state_path, serde_json::to_vec_pretty(&state).unwrap()).unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&state_path, fs::Permissions::from_mode(0o600)).unwrap();
    let mut perms = fs::metadata(&parent).unwrap().permissions();
    perms.set_mode(0o555);
    fs::set_permissions(&parent, perms).unwrap();
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--locked", "--json"]);
    let mut restore_perms = fs::metadata(&parent).unwrap().permissions();
    restore_perms.set_mode(0o755);
    let _ = fs::set_permissions(&parent, restore_perms);
    assert_eq!(out.status.code(), Some(1), "{:?}", out);
    assert!(
        prefix.join("old-marker").is_file(),
        "existing prefix lost after backup rename failure"
    );
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn toolchain_env_activation_digest_invalidates_frozen_deps() {
    let case = setup_toolchain_case("env-fp-invalidate", true, true);
    let path = format!("{}:{}", case.fakebin.display(), clean_host_path());
    let out = run_with_path(
        &case.ws,
        &path,
        &[
            "run",
            "task:show_deps",
            "--env",
            "tc",
            "--toolchain",
            "tc",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    let dir = case.ws.join(".polyorch/env-activation");
    let file = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .find(|path| path.is_file())
        .expect("env activation cache file");
    let mut bytes = fs::read(&file).unwrap();
    bytes.extend_from_slice(b"\n");
    fs::write(&file, bytes).unwrap();
    let out = run_with_path(
        &case.ws,
        &path,
        &[
            "run",
            "task:show_deps",
            "--env",
            "tc",
            "--toolchain",
            "tc",
            "--frozen",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    let v = terminal_json(&out);
    assert!(
        v["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"),
        "{v}"
    );
    let _ = fs::remove_dir_all(&case.ws);
}

#[test]
fn deps_provider_locked_frozen_managed_tool_matrix() {
    let ws = temp_ws("managed-matrix");
    let fixture = repo().join("tests/fixtures/workspace-min");
    copy(&fixture.join("pixi.toml"), &ws.join("pixi.toml"));
    copy(&fixture.join("pixi.lock"), &ws.join("pixi.lock"));
    copy(
        &repo().join("tests/fixtures/deps-vcpkg/vcpkg.json"),
        &ws.join("vcpkg.json"),
    );
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "deps-managed"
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

[deps.cpp]
provider = "vcpkg"
manifest = "vcpkg.json"
triplet = "x64-linux"
tool = "managed"
tool_version = "2026-11-30"

[exec.host]
provider = "host"

[tasks.show_deps]
kind = "exec"
command = ["/bin/sh", "-c", "printf '%s' \"$VCPKG_INSTALLED_DIR\" > deps-env.txt"]
env_binding = "dev"
exec_binding = "host"
deps_binding = "cpp"
outputs = ["deps-env.txt"]
"#,
    )
    .unwrap();
    let fakebin = ws.join("fakebin");
    let host_trace = ws.join("host-vcpkg.trace");
    write_executable(
        &fakebin.join("pixi"),
        "#!/bin/sh\nif [ \"$1\" = \"install\" ]; then mkdir -p .pixi/envs/default/bin; fi\nif [ \"$1\" = \"shell-hook\" ]; then printf '{\"environment_variables\":{},\"activation_scripts\":[]}\n'; fi\nexit 0\n",
    );
    write_executable(
        &fakebin.join("vcpkg"),
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexit 0\n",
            host_trace.display()
        ),
    );
    let mirror = ws.join("mirror");
    let repo_archive =
        mirror.join("microsoft/vcpkg/archive/4a8137c3f270e790e83bf168ca4e7ddd3833e27e.tar.gz");
    fs::create_dir_all(repo_archive.parent().unwrap()).unwrap();
    fs::write(&repo_archive, b"not the pinned archive").unwrap();
    let tool_asset = mirror.join("microsoft/vcpkg-tool/releases/download/2026-11-30/vcpkg-glibc");
    fs::create_dir_all(tool_asset.parent().unwrap()).unwrap();
    fs::write(&tool_asset, b"not the pinned tool").unwrap();
    let cache = ws.join("cache");
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let mirror_url = format!("file://{}", mirror.display());
    let run = |args: &[&str], mirror_value: &str| {
        Command::new(binary())
            .current_dir(&ws)
            .env("PATH", &path)
            .env("POLYORCH_CACHE_DIR", &cache)
            .env(concat!("POLYORCH_", "TOOL_MIRROR"), mirror_value)
            .args(args)
            .output()
            .unwrap()
    };

    // Default mode auto-ensures the configured managed bundle from the pinned catalog.
    let out = run(&["run", "task:show_deps", "--json"], &mirror_url);
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    let v = terminal_json(&out);
    let diagnostics = v["diagnostics"].as_array().expect("diagnostics");
    assert!(
        diagnostics
            .iter()
            .any(|d| d["code"] == "POLYORCH_TOOL_DIGEST_MISMATCH"),
        "{v}"
    );
    assert!(
        diagnostics
            .iter()
            .any(|d| d["code"] == "POLYORCH_RELEASE_NO_GIT" && d["severity"] == "warning"),
        "start warning must be preserved on failure: {v}"
    );
    assert!(!host_trace.exists(), "managed mode must not use host vcpkg");
    assert!(!cache.join("tools/vcpkg-2026-11-30-linux-x64").exists());

    // Locked/frozen never download; missing managed tool fails with install hint.
    fs::remove_file(&repo_archive).unwrap();
    let missing_mirror = format!("file://{}", ws.join("missing-mirror").display());
    for (flag, mode) in [("--locked", "locked"), ("--frozen", "frozen")] {
        let out = run(&["run", "task:show_deps", flag, "--json"], &missing_mirror);
        assert_eq!(out.status.code(), Some(2), "{flag}: {:?}", out);
        let v = terminal_json(&out);
        let diag = v["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["code"] == "POLYORCH_TOOL_MISSING")
            .unwrap_or_else(|| panic!("{flag}: missing tool diagnostic: {v}"));
        assert!(
            diag["help"]
                .as_str()
                .is_some_and(|help| help.contains("polyorch tool install vcpkg@2026-11-30")),
            "{flag}: {diag}"
        );
        assert_eq!(diag["detail"]["mode"], mode, "{flag}: {diag}");
        assert!(!host_trace.exists(), "{flag}: host vcpkg must not run");
        assert!(!cache.join("tools/vcpkg-2026-11-30-linux-x64").exists());
    }
    let _ = fs::remove_dir_all(&ws);
}

fn json_lines(out: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line).unwrap_or_else(|e| panic!("invalid ndjson {e}: {line}"))
        })
        .collect()
}

fn setup_deps_install_workspace(
    tag: &str,
    dep_toolchain: Option<&str>,
) -> (PathBuf, PathBuf, PathBuf, PathBuf, PathBuf) {
    let ws = temp_ws(tag);
    let fixture = repo().join("tests/fixtures/workspace-min");
    copy(&fixture.join("pixi.toml"), &ws.join("pixi.toml"));
    copy(&fixture.join("pixi.lock"), &ws.join("pixi.lock"));
    copy(
        &repo().join("tests/fixtures/deps-vcpkg/vcpkg.json"),
        &ws.join("vcpkg.json"),
    );
    copy(
        &repo().join("tests/fixtures/deps-conan/conanfile.py"),
        &ws.join("conanfile.py"),
    );
    copy(
        &repo().join("tests/fixtures/deps-conan/conan.lock"),
        &ws.join("conan.lock"),
    );
    let toolchain_line = dep_toolchain
        .map(|id| format!("toolchain = \"{id}\"\n"))
        .unwrap_or_default();
    fs::write(
        ws.join("polyorch.toml"),
        format!(
            r#"[workspace]
name = "deps-install"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "tc"
exec = "host"

[env.tc]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[deps.vp]
provider = "vcpkg"
manifest = "vcpkg.json"
triplet = "x64-linux"
{toolchain_line}
[deps.cn]
provider = "conan"
manifest = "conanfile.py"
lockfile = "conan.lock"
{toolchain_line}
[exec.host]
provider = "host"
"#
        ),
    )
    .unwrap();
    let fakebin = ws.join("fakebin");
    let pixi_trace = ws.join("pixi.trace");
    let env_trace = ws.join("env-tools.trace");
    let host_trace = ws.join("host-vcpkg.trace");
    write_executable(
        &fakebin.join("pixi"),
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nif [ \"$1\" = \"install\" ]; then /bin/mkdir -p .pixi/envs/default/bin .pixi/envs/default/share/vcpkg; cp env-tools/* .pixi/envs/default/bin/; chmod +x .pixi/envs/default/bin/*; : > .pixi/envs/default/share/vcpkg/.vcpkg-root; fi\nif [ \"$1\" = \"shell-hook\" ]; then printf '{{\"environment_variables\":{{}},\"activation_scripts\":[]}}\\n'; fi\nexit 0\n",
            pixi_trace.display()
        ),
    );
    write_executable(
        &fakebin.join("vcpkg"),
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexit 0\n",
            host_trace.display()
        ),
    );
    fs::write(fakebin.join(".vcpkg-root"), b"").unwrap();
    let env_bin = ws.join("env-tools");
    write_executable(
        &env_bin.join("vcpkg"),
        &format!(
            "#!/bin/sh\nprintf 'vcpkg %s\\n' \"$*\" >> '{}'\nprintf 'vcpkg-install\\n'\nroot=''\nfor arg in \"$@\"; do case \"$arg\" in --x-install-root=*) root=\"${{arg#--x-install-root=}}\";; esac; done\n[ -n \"$root\" ] && /bin/mkdir -p \"$root/vcpkg\" \"$root/x64-linux\" && echo ok > \"$root/vcpkg/status\" && echo ok > \"$root/x64-linux/.installed\"\nexit 0\n",
            env_trace.display()
        ),
    );
    write_executable(
        &env_bin.join("conan"),
        &format!(
            "#!/bin/sh\nprintf 'conan %s\\n' \"$*\" >> '{}'\nif [ \"$1\" = \"profile\" ] && [ \"$2\" = \"detect\" ]; then\n  printf 'conan-profile-detect\\n'\n  /bin/mkdir -p \"$CONAN_HOME/profiles\"\n  printf '[settings]\\nos=Linux\\n' > \"$CONAN_HOME/profiles/default\"\n  exit 0\nfi\nif [ \"$1\" = \"install\" ]; then\n  printf 'conan-install\\n'\n  out=''\n  prev=''\n  for arg in \"$@\"; do if [ \"$prev\" = \"--output-folder\" ]; then out=\"$arg\"; fi; prev=\"$arg\"; done\n  /bin/mkdir -p \"$out\"\n  echo ok > \"$out/conan_toolchain.cmake\"\n  exit 0\nfi\nexit 0\n",
            env_trace.display()
        ),
    );
    (ws, fakebin, pixi_trace, env_trace, host_trace)
}

#[test]
fn deps_install_prewarms_initializes_and_emits_events() {
    let (ws, fakebin, pixi_trace, env_trace, host_trace) =
        setup_deps_install_workspace("install-events", Some("tc"));
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["deps", "install", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let lines = json_lines(&out);
    assert_eq!(lines[0]["type"], "runStarted");
    assert_eq!(lines[0]["command"], "deps-install");
    assert_eq!(lines[0]["envBindings"], serde_json::json!(["tc"]));
    let started: Vec<(String, String)> = lines
        .iter()
        .filter(|line| line["type"] == "taskStarted")
        .map(|line| {
            (
                line["taskId"].as_str().unwrap().to_string(),
                line["ref"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        started,
        vec![
            ("env-tc".to_string(), "env:tc".to_string()),
            ("deps-cn".to_string(), "deps:cn".to_string()),
            ("deps-vp".to_string(), "deps:vp".to_string()),
        ]
    );
    let finished: Vec<String> = lines
        .iter()
        .filter(|line| line["type"] == "taskFinished")
        .map(|line| line["taskId"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(finished, vec!["env-tc", "deps-cn", "deps-vp"]);
    let last = lines.last().unwrap();
    assert_eq!(last["type"], "runFinished");
    assert_eq!(last["status"], "success");
    assert_eq!(last["exitCode"], 0);
    let log_text: String = lines
        .iter()
        .filter(|line| line["type"] == "taskLog")
        .filter_map(|line| line["text"].as_str())
        .collect::<Vec<_>>()
        .join("");
    assert!(log_text.contains("vcpkg-install"), "{log_text}");
    assert!(log_text.contains("conan-profile-detect"), "{log_text}");
    assert!(log_text.contains("conan-install"), "{log_text}");

    let pixi_trace = fs::read_to_string(&pixi_trace).unwrap();
    assert!(pixi_trace.contains("install"), "{pixi_trace}");
    let env_trace = fs::read_to_string(&env_trace).unwrap();
    assert!(env_trace.contains("vcpkg install"), "{env_trace}");
    assert!(
        env_trace.contains("conan profile detect --force"),
        "{env_trace}"
    );
    assert!(env_trace.contains("conan install"), "{env_trace}");
    assert!(!host_trace.exists(), "host vcpkg should not run");
    assert!(ws.join(".polyorch/deps/vcpkg/vp/tc").is_dir());
    assert!(ws
        .join(".polyorch/deps/conan/cn/tc/conan_toolchain.cmake")
        .is_file());
    let profile = ws.join(".polyorch/conan-home/cn/tc/profiles/default");
    assert!(profile.is_file());
    let local_state: Value =
        serde_json::from_str(&fs::read_to_string(ws.join(".polyorch/local-state.json")).unwrap())
            .unwrap();
    let record = local_state["conanProfiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "cn" && item["toolchain"] == "tc")
        .expect("conan profile record");
    assert_eq!(record["profile"], "profiles/default");
    assert!(record["profileDigest"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
    let deps_tools = local_state["depsTools"]
        .as_array()
        .expect("depsTools records");
    for dep_id in ["cn", "vp"] {
        let item = deps_tools
            .iter()
            .find(|item| item["id"] == dep_id && item["toolchain"] == "tc")
            .unwrap_or_else(|| panic!("missing depsTools record {dep_id}: {deps_tools:?}"));
        assert_eq!(item["toolSource"], "toolchain");
        assert!(item["path"]
            .as_str()
            .is_some_and(|p| p.contains(".pixi/envs/default/bin")));
    }
    let prov_path = last["provenancePath"].as_str().unwrap();
    let provenance: Value =
        serde_json::from_str(&fs::read_to_string(ws.join(prov_path)).unwrap()).unwrap();
    for dep_id in ["cn", "vp"] {
        let task = provenance["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|task| task["taskId"] == format!("deps-{dep_id}"))
            .expect("deps provenance task");
        assert!(
            task["toolchains"]
                .as_array()
                .is_some_and(|items| !items.is_empty()),
            "{task}"
        );
    }
    let lock_text = fs::read_to_string(ws.join("polyorch.lock")).unwrap();
    assert!(!lock_text.contains(&ws.display().to_string()));
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn deps_install_locked_frozen_mode_matrix() {
    // --toolchain and --env compose; frozen verifies without tool invocation or writes.
    let (ws, fakebin, _pixi_trace, env_trace, host_trace) =
        setup_deps_install_workspace("install-matrix", None);
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["deps", "install", "--dry-run", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    let dry = json_output(&out);
    assert_eq!(
        dry["diagnostics"][0]["code"], "POLYORCH_USAGE_INVALID_ARGUMENT",
        "{dry}"
    );
    assert!(!ws.join("polyorch.lock").exists());
    assert!(!ws.join(".polyorch").exists());
    assert!(!env_trace.exists());
    let out = run_with_path(
        &ws,
        &path,
        &[
            "deps",
            "install",
            "--toolchain",
            "tc",
            "--env",
            "tc",
            "--json",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !host_trace.exists(),
        "--toolchain tc must not use host vcpkg"
    );
    let trace_before = fs::read_to_string(&env_trace).unwrap();
    let local_before = fs::read(ws.join(".polyorch/local-state.json")).unwrap();
    let profile_before = fs::read(ws.join(".polyorch/conan-home/cn/tc/profiles/default")).unwrap();
    let out = run_with_path(
        &ws,
        &path,
        &[
            "deps",
            "install",
            "--toolchain",
            "tc",
            "--env",
            "tc",
            "--frozen",
            "--json",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(fs::read_to_string(&env_trace).unwrap(), trace_before);
    assert_eq!(
        fs::read(ws.join(".polyorch/local-state.json")).unwrap(),
        local_before
    );
    assert_eq!(
        fs::read(ws.join(".polyorch/conan-home/cn/tc/profiles/default")).unwrap(),
        profile_before
    );

    // Unknown deps id is a usage error.
    let out = run_with_path(&ws, &path, &["deps", "install", "nope", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    let v = json_output(&out);
    assert_eq!(
        v["diagnostics"][0]["code"], "POLYORCH_USAGE_INVALID_ARGUMENT",
        "{v}"
    );
    let _ = fs::remove_dir_all(&ws);

    // Locked mode refuses a missing managed tool without downloading it.
    let ws = temp_ws("install-managed-locked");
    let fixture = repo().join("tests/fixtures/workspace-min");
    copy(&fixture.join("pixi.toml"), &ws.join("pixi.toml"));
    copy(&fixture.join("pixi.lock"), &ws.join("pixi.lock"));
    copy(
        &repo().join("tests/fixtures/deps-vcpkg/vcpkg.json"),
        &ws.join("vcpkg.json"),
    );
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "deps-managed-install"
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

[deps.vp]
provider = "vcpkg"
manifest = "vcpkg.json"
triplet = "x64-linux"
tool = "managed"
tool_version = "2026-11-30"

[exec.host]
provider = "host"
"#,
    )
    .unwrap();
    let fakebin = ws.join("fakebin");
    let host_trace = ws.join("host-vcpkg.trace");
    write_executable(
        &fakebin.join("pixi"),
        "#!/bin/sh\nif [ \"$1\" = \"install\" ]; then /bin/mkdir -p .pixi/envs/default/bin; fi\nif [ \"$1\" = \"shell-hook\" ]; then printf '{\"environment_variables\":{},\"activation_scripts\":[]}\n'; fi\nexit 0\n",
    );
    write_executable(
        &fakebin.join("vcpkg"),
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexit 0\n",
            host_trace.display()
        ),
    );
    let cache = ws.join("cache");
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let env_install = Command::new(binary())
        .current_dir(&ws)
        .env("PATH", &path)
        .env("POLYORCH_CACHE_DIR", &cache)
        .args(["env", "install", "--json"])
        .output()
        .unwrap();
    assert_eq!(
        env_install.status.code(),
        Some(0),
        "env install failed: {}",
        String::from_utf8_lossy(&env_install.stdout)
    );
    let out = Command::new(binary())
        .current_dir(&ws)
        .env("PATH", &path)
        .env("POLYORCH_CACHE_DIR", &cache)
        .args(["deps", "install", "--locked", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    let lines = json_lines(&out);
    let diag = lines
        .iter()
        .filter_map(|line| line["diagnostics"].as_array())
        .flatten()
        .find(|d| d["code"] == "POLYORCH_TOOL_MISSING")
        .unwrap_or_else(|| panic!("missing managed tool diagnostic: {lines:?}"));
    assert!(diag["help"]
        .as_str()
        .is_some_and(|help| help.contains("polyorch tool install vcpkg@2026-11-30")));
    assert!(!host_trace.exists());
    assert!(!cache.join("tools/vcpkg-2026-11-30-linux-x64").exists());
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn vcpkg_provider_logs_are_surfaced_during_execution() {
    let (ws, fakebin, trace) = setup_vcpkg("provider-logs");
    write_executable(
        &fakebin.join("vcpkg"),
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nprintf 'vcpkg-provider-log\\n'\nroot=''\nfor arg in \"$@\"; do case \"$arg\" in --x-install-root=*) root=\"${{arg#--x-install-root=}}\";; esac; done\n[ -n \"$root\" ] && /bin/mkdir -p \"$root/vcpkg\" \"$root/x64-linux\" && echo ok > \"$root/vcpkg/status\" && echo ok > \"$root/x64-linux/.installed\"\nexit 0\n",
            trace.display()
        ),
    );
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let lines = json_lines(&out);
    let logs: String = lines
        .iter()
        .filter(|line| line["type"] == "taskLog" && line["taskId"] == "deps-cpp")
        .filter_map(|line| line["text"].as_str())
        .collect::<Vec<_>>()
        .join("");
    assert!(
        logs.contains("vcpkg-provider-log"),
        "provider logs missing from taskLog events: {lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line["type"] == "taskStarted" && line["taskId"] == "deps-cpp"),
        "missing provider taskStarted: {lines:?}"
    );
    let _ = fs::remove_dir_all(&ws);
}
