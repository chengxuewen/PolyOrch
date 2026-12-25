//! D96 local-state hardening integration tests: reuse, frozen completeness,
//! transaction recovery, activation scope, legacy ownership, cache isolation,
//! symlink confinement, doctor observability, and init gitignore behavior.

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
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn temp_ws(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "polyorch-d96-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy(src: &Path, dst: &Path) {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::copy(src, dst).unwrap();
}

fn write_executable(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn run_with_path(ws: &Path, path: &str, args: &[&str]) -> Output {
    Command::new(binary())
        .current_dir(ws)
        .env("PATH", path)
        .args(args)
        .output()
        .unwrap()
}

fn terminal(out: &Output) -> Value {
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).unwrap())
        .unwrap_or_else(|| panic!("no output: {:?}", out))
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

fn copy_pixi_fixture(ws: &Path) {
    let fixture = repo().join("tests/fixtures/workspace-min");
    copy(&fixture.join("pixi.toml"), &ws.join("pixi.toml"));
    copy(&fixture.join("pixi.lock"), &ws.join("pixi.lock"));
}

fn fake_pixi(ws: &Path, fakebin: &Path) {
    write_executable(
        &fakebin.join("pixi"),
        "#!/bin/sh\nif [ \"$1\" = \"install\" ]; then /bin/mkdir -p .pixi/envs/default/bin .pixi/envs/default/share/vcpkg; : > .pixi/envs/default/share/vcpkg/.vcpkg-root; if [ -d env-tools ]; then /bin/cp env-tools/* .pixi/envs/default/bin/; /bin/chmod +x .pixi/envs/default/bin/*; fi; fi\nif [ \"$1\" = \"shell-hook\" ]; then printf '{\"environment_variables\":{},\"activation_scripts\":[]}\\n'; fi\nexit 0\n",
    );
    let _ = ws;
}

fn setup_vcpkg(ws: &Path, trace: &Path, fakebin: &Path, toolchain: &str) {
    copy_pixi_fixture(ws);
    copy(
        &repo().join("tests/fixtures/deps-vcpkg/vcpkg.json"),
        &ws.join("vcpkg.json"),
    );
    let toolchain_line = if toolchain == "system" {
        String::new()
    } else {
        format!("toolchain = \"{toolchain}\"\n")
    };
    fs::write(
        ws.join("polyorch.toml"),
        format!(
            r#"[workspace]
name = "d96"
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
command = ["/bin/sh", "-c", "printf '%s' \"$VCPKG_INSTALLED_DIR\" > deps-env.txt"]
env_binding = "dev"
exec_binding = "host"
deps_binding = "cpp"
outputs = ["deps-env.txt"]
"#
        ),
    )
    .unwrap();
    fake_pixi(ws, fakebin);
    let vcpkg_script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nenv | sort >> '{}'\nroot=''\nfor arg in \"$@\"; do case \"$arg\" in --x-install-root=*) root=\"${{arg#--x-install-root=}}\";; esac; done\n/bin/mkdir -p \"$root/vcpkg\" \"$root/x64-linux\" && echo ok > \"$root/vcpkg/status\" && echo ok > \"$root/x64-linux/.installed\" && /bin/ln -sf ../vcpkg/status \"$root/x64-linux/payload-link\"\nexit 0\n",
        trace.display(),
        trace.display()
    );
    write_executable(&fakebin.join("vcpkg"), &vcpkg_script);
    if toolchain != "system" {
        write_executable(&ws.join("env-tools/vcpkg"), &vcpkg_script);
    }
    fs::write(fakebin.join(".vcpkg-root"), b"").unwrap();
}

fn clean_host_path() -> String {
    std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into())
}

#[test]
fn d96_reuse_skips_materialization_and_frozen_rejects_partial() {
    let ws = temp_ws("reuse");
    let fakebin = ws.join("fakebin");
    let trace = ws.join("vcpkg.trace");
    setup_vcpkg(&ws, &trace, &fakebin, "system");
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    let first_trace = fs::read_to_string(&trace).unwrap();
    assert!(first_trace.contains("install --triplet=x64-linux"));

    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--locked", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    assert_eq!(
        first_trace,
        fs::read_to_string(&trace).unwrap(),
        "locked reuse must not invoke vcpkg"
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("reused complete dependency state"));
    assert!(text.contains("\"taskId\":\"deps-cpp\""));
    assert!(text.contains("\"status\":\"success\""));

    // Empty/partial prefix must fail frozen even though the marker exists.
    let prefix = ws.join(".polyorch/deps/vcpkg/cpp/system");
    fs::remove_dir_all(&prefix).unwrap();
    fs::create_dir_all(&prefix).unwrap();
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--frozen", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    let v = terminal(&out);
    assert!(
        v["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |d| d["code"] == "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"
                    && d["detail"]["cause"] == "missing-required-output"
            ),
        "{v}"
    );
    assert_eq!(first_trace, fs::read_to_string(&trace).unwrap());
    // Non-empty partial prefix with a stray file must still fail frozen.
    fs::write(
        ws.join(".polyorch/deps/vcpkg/cpp/system").join("stray"),
        b"x",
    )
    .unwrap();
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--frozen", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    assert_eq!(first_trace, fs::read_to_string(&trace).unwrap());
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn d96_symlink_state_paths_fail_closed_and_leave_targets_unchanged() {
    let ws = temp_ws("symlink");
    let fakebin = ws.join("fakebin");
    let trace = ws.join("vcpkg.trace");
    setup_vcpkg(&ws, &trace, &fakebin, "system");
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let outside = ws.join("outside-state");
    fs::create_dir_all(&outside).unwrap();
    let victim = outside.join("victim.txt");
    fs::write(&victim, "untouched").unwrap();
    std::os::unix::fs::symlink(&outside, ws.join(".polyorch")).unwrap();
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    let v = terminal(&out);
    assert!(
        v["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "POLYORCH_LOCAL_STATE_UNSAFE_PATH"),
        "{v}"
    );
    assert_eq!(fs::read_to_string(&victim).unwrap(), "untouched");
    // Doctor reports the symlink read-only without following/removing it.
    let out = Command::new(binary())
        .current_dir(&ws)
        .env("PATH", &path)
        .args(["doctor", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let doc = json_output(&out);
    let symlink_check = doc["data"]["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "state-symlinks")
        .unwrap();
    assert_eq!(symlink_check["status"], "error");
    assert!(fs::symlink_metadata(ws.join(".polyorch"))
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(fs::read_to_string(&victim).unwrap(), "untouched");
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn d96_journal_recovery_restores_interrupted_rebuild_and_reaps_orphans() {
    let ws = temp_ws("journal");
    let fakebin = ws.join("fakebin");
    let trace = ws.join("vcpkg.trace");
    setup_vcpkg(&ws, &trace, &fakebin, "system");
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    let prefix_rel = ".polyorch/deps/vcpkg/cpp/system";
    let prefix = ws.join(prefix_rel);
    let marker_rel = ".polyorch/state/deps/vcpkg/cpp/system.json";
    let marker = ws.join(marker_rel);
    let local_rel = ".polyorch/local-state.json";
    let local = ws.join(local_rel);
    let old_local = fs::read(&local).unwrap();
    let old_marker = fs::read(&marker).unwrap();

    // Simulate crash after backup move: old prefix moved into backup dir, new
    // partial prefix exists, journal + backup remain, local-state/marker stale.
    let backup_rel = ".polyorch/.tmp/state-backup-vcpkg-cpp-system-crash";
    let backup_dir = ws.join(backup_rel);
    fs::create_dir_all(&backup_dir).unwrap();
    fs::rename(&prefix, backup_dir.join("root-0")).unwrap();
    fs::write(backup_dir.join("local-state.json"), &old_local).unwrap();
    fs::write(backup_dir.join("marker.json"), &old_marker).unwrap();
    fs::create_dir_all(&prefix).unwrap();
    fs::write(prefix.join("partial"), b"partial").unwrap();
    fs::write(&local, b"{}").unwrap();
    fs::set_permissions(&local, fs::Permissions::from_mode(0o600)).unwrap();
    fs::remove_file(&marker).unwrap();
    let journal = serde_json::json!({
        "schema_version": 1,
        "key": {"provider": "vcpkg", "binding": "cpp", "toolchain": "system"},
        "backup_dir": backup_rel,
        "roots": [
            {"role": "prefix", "path": prefix_rel, "backup": format!("{backup_rel}/root-0"), "existed": true},
            {"role": "cache", "path": ".polyorch/cache/vcpkg/cpp/system", "backup": null, "existed": false}
        ],
        "local_state_existed": true,
        "marker_existed": true,
        "phase": "backing-up"
    });
    fs::write(
        ws.join(".polyorch/.tmp/tx-vcpkg-cpp-system.json"),
        serde_json::to_vec(&journal).unwrap(),
    )
    .unwrap();
    // Orphan backup dir without journal.
    let orphan = ws.join(".polyorch/.tmp/state-backup-orphan");
    fs::create_dir_all(&orphan).unwrap();
    fs::write(orphan.join("junk"), b"junk").unwrap();

    // Doctor is read-only: reports tmp orphans and does not recover.
    let out = Command::new(binary())
        .current_dir(&ws)
        .env("PATH", &path)
        .args(["doctor", "--json"])
        .output()
        .unwrap();
    let doc = json_output(&out);
    let tmp_check = doc["data"]["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "state-tmp-orphans")
        .unwrap();
    assert!(tmp_check["detail"]["count"].as_u64().unwrap() >= 1);
    assert!(ws.join(".polyorch/.tmp/tx-vcpkg-cpp-system.json").exists());

    // Next mutating command recovers old roots/local-state/marker and reaps tmp.
    let trace_before = fs::read_to_string(&trace).unwrap();
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--frozen", "--json"]);
    // Frozen is read-only: must not recover; it should fail on stale state.
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--locked", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    assert!(prefix.join("x64-linux/.installed").is_file());
    assert!(!prefix.join("partial").exists());
    let after_local: Value = serde_json::from_slice(&fs::read(&local).unwrap()).unwrap();
    let old_local_value: Value = serde_json::from_slice(&old_local).unwrap();
    assert_eq!(
        after_local["dependencyStates"],
        old_local_value["dependencyStates"]
    );
    assert_eq!(fs::read(&marker).unwrap(), old_marker);
    assert!(!ws.join(".polyorch/.tmp/tx-vcpkg-cpp-system.json").exists());
    assert!(!backup_dir.exists());
    assert!(!orphan.exists());
    assert_eq!(trace_before, fs::read_to_string(&trace).unwrap());
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn d96_activation_scope_prunes_and_rejects_oversize() {
    let ws = temp_ws("activation");
    let fakebin = ws.join("fakebin");
    let trace = ws.join("vcpkg.trace");
    setup_vcpkg(&ws, &trace, &fakebin, "tc");
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(
        &ws,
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
    let cache_dir = ws.join(".polyorch/env-activation");
    let selected = fs::read_dir(&cache_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.is_file())
        .unwrap();
    let original_cache_value: Value =
        serde_json::from_slice(&fs::read(&selected).unwrap()).unwrap();
    // Unrelated activation cache entry must not invalidate frozen deps.
    let unrelated = cache_dir.join("pixi-unrelated.json");
    fs::write(&unrelated, b"{\"unrelated\":true}\n").unwrap();
    fs::set_permissions(&unrelated, fs::Permissions::from_mode(0o600)).unwrap();
    let out = run_with_path(
        &ws,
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
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    fs::remove_file(&unrelated).unwrap();
    let out = run_with_path(
        &ws,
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
    assert_eq!(out.status.code(), Some(0), "{:?}", out);

    // Selected activation record mutation invalidates frozen deps.
    let mut bytes = fs::read(&selected).unwrap();
    bytes.extend_from_slice(b"\n");
    fs::write(&selected, bytes).unwrap();
    let out = run_with_path(
        &ws,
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
    let v = terminal(&out);
    assert!(v["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"));

    // Oversized activation record rejected (read-only frozen).
    let huge = vec![b' '; 1024 * 1024 + 16];
    fs::write(&selected, huge).unwrap();
    let out = run_with_path(
        &ws,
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
    let v = terminal(&out);
    assert!(
        v["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "POLYORCH_LOCAL_STATE_UNSAFE_PATH"
                || d["code"] == "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"),
        "{v}"
    );

    // Stale same-identity cache + writer temp file pruned on materialization.
    let stale = cache_dir.join("pixi-stale.json");
    fs::write(&stale, serde_json::to_vec(&original_cache_value).unwrap()).unwrap();
    fs::set_permissions(&stale, fs::Permissions::from_mode(0o600)).unwrap();
    let temp = cache_dir.join(".pixi-old.json.tmp.1");
    fs::write(&temp, b"temp\n").unwrap();
    let writer_temp = cache_dir.join(".polyorch-write-exact-999-1");
    fs::write(&writer_temp, b"temp\n").unwrap();
    assert!(stale.is_file(), "stale fixture missing");
    fs::remove_dir_all(ws.join(".pixi")).unwrap();
    let out = run_with_path(
        &ws,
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
    assert!(!stale.exists(), "stale same-identity cache not pruned");
    assert!(!temp.exists(), "temp activation file not pruned");
    assert!(
        !writer_temp.exists(),
        "writer temp activation file not pruned"
    );
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn d96_legacy_siblings_and_collisions_are_preserved() {
    let ws = temp_ws("legacy");
    let fakebin = ws.join("fakebin");
    let trace = ws.join("vcpkg.trace");
    setup_vcpkg(&ws, &trace, &fakebin, "tc");
    let legacy_leaf = ws.join(".polyorch/deps/vcpkg/cpp/x64-linux");
    let legacy_sibling = ws.join(".polyorch/deps/vcpkg/cpp/vcpkg");
    fs::create_dir_all(&legacy_leaf).unwrap();
    fs::write(legacy_leaf.join("keep.txt"), b"legacy-x64").unwrap();
    fs::create_dir_all(&legacy_sibling).unwrap();
    fs::write(legacy_sibling.join("keep.txt"), b"legacy-vcpkg").unwrap();
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(
        &ws,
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
    assert_eq!(
        fs::read(legacy_leaf.join("keep.txt")).unwrap(),
        b"legacy-x64"
    );
    assert_eq!(
        fs::read(legacy_sibling.join("keep.txt")).unwrap(),
        b"legacy-vcpkg"
    );
    assert!(ws
        .join(".polyorch/deps/vcpkg/cpp/tc/x64-linux/.installed")
        .is_file());
    assert!(ws.join(".polyorch/state/deps/vcpkg/cpp/tc.json").is_file());

    // A markerless D95-style live leaf is refused untouched in all modes.
    fs::remove_file(ws.join(".polyorch/state/deps/vcpkg/cpp/tc.json")).unwrap();
    let live_file = ws.join(".polyorch/deps/vcpkg/cpp/tc/x64-linux/.installed");
    let before = fs::read(&live_file).unwrap();
    for flag in ["--json", "--locked", "--frozen"] {
        let mut args = vec!["run", "task:show_deps", "--env", "tc", "--toolchain", "tc"];
        if flag != "--json" {
            args.push(flag);
        }
        args.push("--json");
        let out = run_with_path(&ws, &path, &args);
        assert_eq!(out.status.code(), Some(2), "{flag}: {out:?}");
        let v = terminal(&out);
        assert!(
            v["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == "POLYORCH_LOCAL_STATE_UNRECOGNIZED"),
            "{flag}: {v}"
        );
        assert_eq!(fs::read(&live_file).unwrap(), before);
    }
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn d96_conan_omitted_profile_locked_reuses_and_rebuilds() {
    let ws = temp_ws("conan-profile");
    copy_pixi_fixture(&ws);
    copy(
        &repo().join("tests/fixtures/deps-conan/conanfile.py"),
        &ws.join("conanfile.py"),
    );
    copy(
        &repo().join("tests/fixtures/deps-conan/conan.lock"),
        &ws.join("conan.lock"),
    );
    fs::write(ws.join("src.txt"), "hello\n").unwrap();
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "d96conan"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "sys"
exec = "host"

[env.sys]
provider = "system"

[deps.cn]
provider = "conan"
manifest = "conanfile.py"
lockfile = "conan.lock"

[exec.host]
provider = "host"

[tasks.noop]
kind = "copy"
from = "src.txt"
to = "out.txt"
replace = true
deps_binding = "cn"
"#,
    )
    .unwrap();
    let fakebin = ws.join("fakebin");
    let trace = ws.join("conan.trace");
    write_executable(
        &fakebin.join("conan"),
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nif [ \"$1\" = \"profile\" ] && [ \"$2\" = \"detect\" ]; then\n  /bin/mkdir -p \"$CONAN_HOME/profiles\"\n  printf '[settings]\\nos=Linux\\n' > \"$CONAN_HOME/profiles/default\"\n  exit 0\nfi\nif [ \"$1\" = \"install\" ]; then\n  out=''\n  prev=''\n  for arg in \"$@\"; do if [ \"$prev\" = \"--output-folder\" ]; then out=\"$arg\"; fi; prev=\"$arg\"; done\n  /bin/mkdir -p \"$out\"\n  echo ok > \"$out/conan_toolchain.cmake\"\n  exit 0\nfi\nexit 0\n",
            trace.display()
        ),
    );
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["run", "task:noop", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    let first_trace = fs::read_to_string(&trace).unwrap();
    assert!(
        first_trace.contains("profile detect --force"),
        "{first_trace}"
    );
    assert!(
        first_trace.contains("install conanfile.py"),
        "{first_trace}"
    );
    let profile = ws.join(".polyorch/conan-home/cn/system/profiles/default");
    assert!(profile.is_file());

    let out = run_with_path(&ws, &path, &["run", "task:noop", "--locked", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    assert_eq!(first_trace, fs::read_to_string(&trace).unwrap());

    // Force rebuild under --locked: preflight validates profile before backup,
    // backup restoration preserves it for materialization.
    let state_path = ws.join(".polyorch/local-state.json");
    let mut state: Value = serde_json::from_str(&fs::read_to_string(&state_path).unwrap()).unwrap();
    for record in state["dependencyStates"].as_array_mut().unwrap() {
        if record["provider"] == "conan" {
            record["fingerprint"] = serde_json::json!("sha256:force-rebuild");
        }
    }
    fs::write(&state_path, serde_json::to_vec_pretty(&state).unwrap()).unwrap();
    fs::set_permissions(&state_path, fs::Permissions::from_mode(0o600)).unwrap();
    let out = run_with_path(&ws, &path, &["run", "task:noop", "--locked", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    assert!(
        profile.is_file(),
        "generated profile not preserved through rebuild"
    );
    assert!(fs::read_to_string(&trace).unwrap().lines().count() > first_trace.lines().count());

    // Missing generated profile fails preflight rebuild explicitly and leaves
    // existing prefix/home untouched.
    fs::remove_file(&profile).unwrap();
    let state: Value = serde_json::from_str(&fs::read_to_string(&state_path).unwrap()).unwrap();
    let mut state = state;
    for record in state["dependencyStates"].as_array_mut().unwrap() {
        if record["provider"] == "conan" {
            record["fingerprint"] = serde_json::json!("sha256:force-rebuild-2");
        }
    }
    fs::write(&state_path, serde_json::to_vec_pretty(&state).unwrap()).unwrap();
    fs::set_permissions(&state_path, fs::Permissions::from_mode(0o600)).unwrap();
    let prefix = ws.join(".polyorch/deps/conan/cn/system/conan_toolchain.cmake");
    let before_prefix = fs::read(&prefix).unwrap();
    let out = run_with_path(&ws, &path, &["run", "task:noop", "--locked", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    let v = terminal(&out);
    assert!(
        v["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "POLYORCH_PROVIDER_CONAN_VERIFY_FAILED"),
        "{v}"
    );
    assert_eq!(fs::read(&prefix).unwrap(), before_prefix);

    // Markerless legacy Conan home is refused untouched.
    let legacy_ws = temp_ws("conan-legacy");
    copy_pixi_fixture(&legacy_ws);
    copy(
        &repo().join("tests/fixtures/deps-conan/conanfile.py"),
        &legacy_ws.join("conanfile.py"),
    );
    copy(
        &repo().join("tests/fixtures/deps-conan/conan.lock"),
        &legacy_ws.join("conan.lock"),
    );
    fs::write(legacy_ws.join("src.txt"), "hello\n").unwrap();
    fs::write(
        legacy_ws.join("polyorch.toml"),
        fs::read_to_string(ws.join("polyorch.toml")).unwrap(),
    )
    .unwrap();
    let legacy_home = legacy_ws.join(".polyorch/conan-home/cn/system");
    fs::create_dir_all(&legacy_home).unwrap();
    fs::write(legacy_home.join("keep.txt"), b"legacy-home").unwrap();
    let fakebin2 = legacy_ws.join("fakebin");
    write_executable(&fakebin2.join("conan"), "#!/bin/sh\nexit 0\n");
    let path2 = format!("{}:{}", fakebin2.display(), clean_host_path());
    let out = run_with_path(&legacy_ws, &path2, &["run", "task:noop", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    let v = terminal(&out);
    assert!(
        v["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "POLYORCH_LOCAL_STATE_UNRECOGNIZED"),
        "{v}"
    );
    assert_eq!(
        fs::read(legacy_home.join("keep.txt")).unwrap(),
        b"legacy-home"
    );
    let _ = fs::remove_dir_all(&ws);
    let _ = fs::remove_dir_all(&legacy_ws);
}

#[test]
fn d96_system_toolchain_ignores_host_vcpkg_cache_vars() {
    let ws = temp_ws("cache");
    let fakebin = ws.join("fakebin");
    let trace = ws.join("vcpkg.trace");
    setup_vcpkg(&ws, &trace, &fakebin, "sys");
    let host_downloads = ws.join("host-downloads");
    let host_cache = ws.join("host-cache");
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = Command::new(binary())
        .current_dir(&ws)
        .env("PATH", &path)
        .env("VCPKG_DOWNLOADS", &host_downloads)
        .env("VCPKG_DEFAULT_BINARY_CACHE", &host_cache)
        .env("VCPKG_BINARY_SOURCES", "clear;files,/host/cache,readwrite")
        .args(["run", "task:show_deps", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(
        trace_text.contains(".polyorch/cache/vcpkg/cpp/sys/downloads"),
        "{trace_text}"
    );
    assert!(
        trace_text.contains(".polyorch/cache/vcpkg/cpp/sys/binary-cache"),
        "{trace_text}"
    );
    assert!(!trace_text.contains("host-downloads"), "{trace_text}");
    assert!(!trace_text.contains("host-cache"), "{trace_text}");
    assert!(
        !trace_text.contains("VCPKG_BINARY_SOURCES="),
        "{trace_text}"
    );
    assert!(!host_downloads.exists());
    assert!(!host_cache.exists());
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn d96_doctor_reports_state_and_init_preserves_gitignore() {
    let ws = temp_ws("doctor");
    copy_pixi_fixture(&ws);
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "d96doctor"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "sys"
exec = "host"

[env.sys]
provider = "system"

[exec.host]
provider = "host"
"#,
    )
    .unwrap();
    let path = clean_host_path();
    let out = run_with_path(&ws, &path, &["doctor", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let doc = json_output(&out);
    let checks = doc["data"]["checks"].as_array().unwrap();
    for name in [
        "state-usage",
        "state-legacy",
        "state-tmp-orphans",
        "state-permissions",
        "state-symlinks",
        "state-activation",
        "state-local",
        "runs-usage",
    ] {
        assert!(
            checks.iter().any(|c| c["name"] == name),
            "missing check {name}: {doc}"
        );
    }
    assert!(
        !ws.join(".polyorch").exists(),
        "doctor must not create state"
    );

    // Build a messy read-only state fixture and verify doctor reports it without mutation.
    fs::create_dir_all(ws.join(".polyorch/deps/vcpkg/legacy/x64-linux")).unwrap();
    fs::write(ws.join(".polyorch/deps/vcpkg/legacy/x64-linux/keep"), b"x").unwrap();
    fs::create_dir_all(ws.join(".polyorch/.tmp")).unwrap();
    fs::write(ws.join(".polyorch/.tmp/orphan.tmp"), b"tmp").unwrap();
    fs::create_dir_all(ws.join(".polyorch/runs/r1")).unwrap();
    fs::write(ws.join(".polyorch/local-state.json"), b"{bad").unwrap();
    fs::set_permissions(
        ws.join(".polyorch/local-state.json"),
        fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    let before: Vec<(String, Vec<u8>)> = walk_files(&ws.join(".polyorch"));
    let out = run_with_path(&ws, &path, &["doctor", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let doc = json_output(&out);
    let checks = doc["data"]["checks"].as_array().unwrap();
    let find = |name: &str| checks.iter().find(|c| c["name"] == name).unwrap();
    assert_eq!(find("state-legacy")["status"], "warn");
    assert_eq!(find("state-permissions")["status"], "error");
    assert_eq!(find("state-local")["status"], "error");
    assert!(
        find("state-tmp-orphans")["detail"]["count"]
            .as_u64()
            .unwrap()
            >= 1
    );
    assert_eq!(find("runs-usage")["detail"]["count"], 1);
    let after: Vec<(String, Vec<u8>)> = walk_files(&ws.join(".polyorch"));
    assert_eq!(before, after, "doctor must not mutate local state");
    // Valid schemaVersion must also be enforced in doctor's read-only check.
    fs::write(
        ws.join(".polyorch/local-state.json"),
        br#"{"schemaVersion":99,"platform":"linux-x64"}"#,
    )
    .unwrap();
    fs::set_permissions(
        ws.join(".polyorch/local-state.json"),
        fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    let out = run_with_path(&ws, &path, &["doctor", "--json"]);
    let doc = json_output(&out);
    let checks = doc["data"]["checks"].as_array().unwrap();
    let local = checks.iter().find(|c| c["name"] == "state-local").unwrap();
    assert_eq!(local["status"], "error", "{local}");

    // init writes .gitignore only when absent; existing file is untouched.
    let init1 = temp_ws("init1");
    let out = run_with_path(&init1, &path, &["init"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(
        fs::read_to_string(init1.join(".gitignore")).unwrap(),
        "/.polyorch/\n"
    );
    let init2 = temp_ws("init2");
    fs::write(init2.join(".gitignore"), "custom\n").unwrap();
    let out = run_with_path(&init2, &path, &["init"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(
        fs::read_to_string(init2.join(".gitignore")).unwrap(),
        "custom\n"
    );
    let _ = fs::remove_dir_all(&ws);
    let _ = fs::remove_dir_all(&init1);
    let _ = fs::remove_dir_all(&init2);
}

fn walk_files(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn rec(base: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).unwrap();
            if meta.is_dir() {
                rec(base, &path, out);
            } else if meta.is_file() {
                out.push((
                    path.strip_prefix(base).unwrap().display().to_string(),
                    fs::read(&path).unwrap_or_default(),
                ));
            }
        }
    }
    let mut out = Vec::new();
    rec(root, root, &mut out);
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[test]
fn d96_forged_marker_does_not_bless_legacy_state() {
    let ws = temp_ws("forged");
    let fakebin = ws.join("fakebin");
    let trace = ws.join("vcpkg.trace");
    setup_vcpkg(&ws, &trace, &fakebin, "tc");
    let legacy = ws.join(".polyorch/deps/vcpkg/cpp/tc");
    fs::create_dir_all(&legacy).unwrap();
    fs::write(legacy.join("keep.txt"), b"legacy-forged").unwrap();
    let marker = ws.join(".polyorch/state/deps/vcpkg/cpp/tc.json");
    fs::create_dir_all(marker.parent().unwrap()).unwrap();
    let forged = serde_json::json!({
        "schemaVersion": 1,
        "layoutVersion": 2,
        "provider": "vcpkg",
        "binding": "cpp",
        "toolchain": "tc",
        "fingerprint": "sha256:bogus",
        "roots": [],
        "requiredOutputs": [],
        "completedAt": ""
    });
    fs::write(&marker, serde_json::to_vec_pretty(&forged).unwrap()).unwrap();
    fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(
        &ws,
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
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    let v = terminal(&out);
    assert!(
        v["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "POLYORCH_LOCAL_STATE_UNRECOGNIZED"),
        "{v}"
    );
    assert_eq!(fs::read(legacy.join("keep.txt")).unwrap(), b"legacy-forged");
    assert!(
        !legacy.join("x64-linux").exists(),
        "legacy path was overwritten"
    );
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn d96_journal_commit_window_accepts_complete_state_and_heals_missing_backup() {
    let ws = temp_ws("commit-window");
    let fakebin = ws.join("fakebin");
    let trace = ws.join("vcpkg.trace");
    setup_vcpkg(&ws, &trace, &fakebin, "system");
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    let trace_after_build = fs::read_to_string(&trace).unwrap();
    let prefix_rel = ".polyorch/deps/vcpkg/cpp/system";
    let cache_rel = ".polyorch/cache/vcpkg/cpp/system";
    let backup_rel = ".polyorch/.tmp/state-backup-committed";
    let backup = ws.join(backup_rel);
    fs::create_dir_all(backup.join("root-0")).unwrap();
    fs::write(backup.join("root-0/old.txt"), b"old-backup").unwrap();
    fs::write(backup.join("local-state.json"), b"{}").unwrap();
    fs::write(backup.join("marker.json"), b"{}").unwrap();
    let journal = serde_json::json!({
        "schema_version": 1,
        "key": {"provider": "vcpkg", "binding": "cpp", "toolchain": "system"},
        "backup_dir": backup_rel,
        "roots": [
            {"role": "prefix", "path": prefix_rel, "backup": format!("{backup_rel}/root-0"), "existed": true},
            {"role": "cache", "path": cache_rel, "backup": null, "existed": true}
        ],
        "local_state_existed": true,
        "marker_existed": true,
        "phase": "awaiting-commit"
    });
    let tx = ws.join(".polyorch/.tmp/tx-vcpkg-cpp-system.json");
    fs::write(&tx, serde_json::to_vec(&journal).unwrap()).unwrap();
    fs::set_permissions(&tx, fs::Permissions::from_mode(0o600)).unwrap();
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--locked", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    assert!(!tx.exists());
    assert!(!backup.exists());
    assert!(ws.join(prefix_rel).join("x64-linux/.installed").is_file());
    assert!(
        !ws.join(prefix_rel).join("old.txt").exists(),
        "committed state rolled back"
    );
    assert_eq!(trace_after_build, fs::read_to_string(&trace).unwrap());

    // A stale backing-up journal whose backup files vanished must not deadlock
    // recovery forever; live valid state is kept and the journal is cleared.
    let missing_backup_rel = ".polyorch/.tmp/state-backup-missing";
    let journal2 = serde_json::json!({
        "schema_version": 1,
        "key": {"provider": "vcpkg", "binding": "cpp", "toolchain": "system"},
        "backup_dir": missing_backup_rel,
        "roots": [
            {"role": "prefix", "path": prefix_rel, "backup": format!("{missing_backup_rel}/root-0"), "existed": true},
            {"role": "cache", "path": cache_rel, "backup": null, "existed": true}
        ],
        "local_state_existed": true,
        "marker_existed": true,
        "phase": "backing-up"
    });
    fs::write(&tx, serde_json::to_vec(&journal2).unwrap()).unwrap();
    fs::set_permissions(&tx, fs::Permissions::from_mode(0o600)).unwrap();
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--locked", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{:?}", out);
    assert!(!tx.exists());
    assert!(!ws.join(backup_rel).exists());
    assert_eq!(trace_after_build, fs::read_to_string(&trace).unwrap());
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn d96_symlink_matrix_rejects_owned_paths_and_allows_payload_links() {
    // local-state.json symlink
    let ws = temp_ws("sym-local");
    let fakebin = ws.join("fakebin");
    let trace = ws.join("vcpkg.trace");
    setup_vcpkg(&ws, &trace, &fakebin, "system");
    let outside_file = ws.join("outside-local.json");
    fs::write(&outside_file, b"outside").unwrap();
    fs::create_dir_all(ws.join(".polyorch")).unwrap();
    std::os::unix::fs::symlink(&outside_file, ws.join(".polyorch/local-state.json")).unwrap();
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    assert_eq!(fs::read(&outside_file).unwrap(), b"outside");
    let _ = fs::remove_dir_all(&ws);

    // runs and env-activation symlinks
    for (name, rel, is_file) in [
        ("runs", ".polyorch/runs", false),
        ("activation", ".polyorch/env-activation", false),
    ] {
        let ws = temp_ws(&format!("sym-{name}"));
        let fakebin = ws.join("fakebin");
        let trace = ws.join("vcpkg.trace");
        setup_vcpkg(&ws, &trace, &fakebin, "system");
        let outside = ws.join("outside-dir");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("keep"), b"keep").unwrap();
        fs::create_dir_all(ws.join(".polyorch")).unwrap();
        std::os::unix::fs::symlink(&outside, ws.join(rel)).unwrap();
        let path = format!("{}:{}", fakebin.display(), clean_host_path());
        let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--json"]);
        assert_eq!(out.status.code(), Some(2), "{name}: {out:?}");
        let v = terminal(&out);
        assert!(
            v["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == "POLYORCH_LOCAL_STATE_UNSAFE_PATH"),
            "{name}: {v}"
        );
        assert_eq!(fs::read(outside.join("keep")).unwrap(), b"keep");
        if is_file {
            assert!(!outside.join("local-state.json").exists());
        }
        let _ = fs::remove_dir_all(&ws);
    }

    // vcpkg prefix leaf symlink
    let ws = temp_ws("sym-prefix");
    let fakebin = ws.join("fakebin");
    let trace = ws.join("vcpkg.trace");
    setup_vcpkg(&ws, &trace, &fakebin, "system");
    let outside = ws.join("outside-prefix");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("keep"), b"keep").unwrap();
    fs::create_dir_all(ws.join(".polyorch/deps/vcpkg/cpp")).unwrap();
    std::os::unix::fs::symlink(&outside, ws.join(".polyorch/deps/vcpkg/cpp/system")).unwrap();
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{:?}", out);
    assert_eq!(fs::read(outside.join("keep")).unwrap(), b"keep");
    let _ = fs::remove_dir_all(&ws);

    // activation cache file symlink + legitimate payload symlink
    let ws = temp_ws("sym-cache");
    let fakebin = ws.join("fakebin");
    let trace = ws.join("vcpkg.trace");
    setup_vcpkg(&ws, &trace, &fakebin, "system");
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let link = ws.join(".polyorch/deps/vcpkg/cpp/system/x64-linux/payload-link");
    assert!(fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--frozen", "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "payload symlink blocked: {out:?}"
    );
    let cache_dir = ws.join(".polyorch/env-activation");
    let cache_file = fs::read_dir(&cache_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.is_file())
        .unwrap();
    let victim = ws.join("outside-cache.json");
    fs::write(&victim, b"outside-cache").unwrap();
    fs::remove_file(&cache_file).unwrap();
    std::os::unix::fs::symlink(&victim, &cache_file).unwrap();
    let out = run_with_path(&ws, &path, &["run", "task:show_deps", "--frozen", "--json"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let v = terminal(&out);
    assert!(
        v["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "POLYORCH_LOCAL_STATE_UNSAFE_PATH"),
        "{v}"
    );
    assert_eq!(fs::read(&victim).unwrap(), b"outside-cache");
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn d96_copied_workspace_state_is_rejected_by_workspace_identity() {
    let ws = temp_ws("workspace-id");
    let fakebin = ws.join("fakebin");
    let trace = ws.join("vcpkg.trace");
    setup_vcpkg(&ws, &trace, &fakebin, "tc");
    let path = format!("{}:{}", fakebin.display(), clean_host_path());
    let out = run_with_path(
        &ws,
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
    let moved = temp_ws("workspace-id-moved");
    let status = Command::new("/bin/cp")
        .args(["-a"])
        .arg(format!("{}/.", ws.display()))
        .arg(&moved)
        .status()
        .unwrap();
    assert!(status.success());
    let out = run_with_path(
        &moved,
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
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let v = terminal(&out);
    assert!(
        v["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |d| d["code"] == "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"
                    || d["code"] == "POLYORCH_LOCAL_STATE_UNRECOGNIZED"
            ),
        "{v}"
    );
    let _ = fs::remove_dir_all(&ws);
    let _ = fs::remove_dir_all(&moved);
}
