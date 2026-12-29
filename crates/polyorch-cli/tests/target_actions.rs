//! D97 target action model integration coverage.

use serde_json::Value;
use std::fs;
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
    let path = std::env::temp_dir().join(format!(
        "polyorch-target-actions-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&path).unwrap();
    path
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

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, text).unwrap();
}

fn run(ws: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(binary());
    cmd.current_dir(ws).args(args);
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

fn run_json(ws: &Path, args: &[&str], env: &[(&str, &str)]) -> (i32, Value, String) {
    let out = run(ws, args, env);
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let value: Value = serde_json::from_str(stdout.trim())
        .unwrap_or_else(|e| panic!("invalid json {e}: stdout={stdout} stderr={stderr}"));
    (code, value, stderr)
}

fn event_lines(stdout: &str) -> Vec<Value> {
    stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).unwrap_or_else(|e| panic!("bad event {e}: {line}")))
        .collect()
}

fn simple_system_workspace(tag: &str) -> PathBuf {
    let ws = temp_ws(tag);
    write(
        &ws.join("polyorch.toml"),
        r#"[workspace]
name = "target-actions"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "system"
exec = "host"

[env.system]
provider = "system"

[exec.host]
provider = "host"

[targets.tool]
adapter = "process"
manifest = "process.toml"

[actions.js_pack]
runtime = "js"
script = "scripts/pack.js"
permissions = ["process"]
outputs = ["dist/"]
requires = ["configure"]

[targets.tool.actions.pack]
action = "js_pack"
"#,
    );
    write(
        &ws.join("process.toml"),
        r#"[configure]
command = ["/bin/sh", "-c", "mkdir -p .polyorch && printf 'configure\\n' >> configure.trace"]
"#,
    );
    write(
        &ws.join("scripts/pack.js"),
        r#"const r = polyorch.process.run({ program: "/bin/echo", args: ["js-action-ok"] });
polyorch.fs.writeFile("dist/out.txt", r.stdout.trim());
"#,
    );
    ws
}

#[test]
fn js_action_pack_prerequisite_graph_and_plan_is_read_only() {
    let ws = simple_system_workspace("js-pack");
    let out = run(&ws, &["--dry-run", "pack", "target:tool", "--json"], &[]);
    let code = out.status.code().unwrap_or(-1);
    assert_eq!(code, 0, "{}", String::from_utf8_lossy(&out.stderr));
    assert!(
        !ws.join("dist").exists(),
        "dry-run must not execute JS action"
    );
    assert!(
        !ws.join("configure.trace").exists(),
        "dry-run must not execute prerequisites"
    );

    let (code, describe, _) = run_json(&ws, &["describe", "target:tool", "--json"], &[]);
    assert_eq!(code, 0);
    let actions = describe["data"]["actions"]
        .as_array()
        .expect("actions array");
    let pack = actions
        .iter()
        .find(|a| a["id"] == "pack")
        .expect("pack action");
    assert_eq!(pack["enabled"], true);
    assert_eq!(pack["prerequisites"], serde_json::json!(["configure"]));

    let out = run(&ws, &["pack", "target:tool", "--json"], &[]);
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    let events = event_lines(&stdout);
    let started: Vec<String> = events
        .iter()
        .filter(|e| e["type"] == "taskStarted")
        .filter_map(|e| e["ref"].as_str().map(str::to_string))
        .collect();
    let configure_pos = started
        .iter()
        .position(|r| r == "target:tool#configure")
        .expect("configure started");
    let pack_pos = started
        .iter()
        .position(|r| r == "target:tool#pack")
        .expect("pack started");
    assert!(configure_pos < pack_pos, "{started:?}");
    assert_eq!(
        fs::read_to_string(ws.join("dist/out.txt")).unwrap(),
        "js-action-ok"
    );
    assert_eq!(
        fs::read_to_string(ws.join("configure.trace"))
            .unwrap()
            .lines()
            .count(),
        1
    );
}

#[test]
fn deploy_requires_confirm_rejects_frozen_and_redacts_secret() {
    let ws = temp_ws("deploy");
    write(
        &ws.join("polyorch.toml"),
        r#"[workspace]
name = "deploy-test"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "system"
exec = "host"

[env.system]
provider = "system"

[exec.host]
provider = "host"

[targets.tool]
adapter = "process"
manifest = "process.toml"

[targets.tool.actions.deploy]
destination = "registry.invalid/acme/tool"
secrets = ["TOKEN"]
"#,
    );
    write(
        &ws.join("process.toml"),
        r#"[build]
command = ["/bin/true"]

[deploy]
command = ["/bin/sh", "-c", "echo \"$TOKEN\"; mkdir -p deploy-out; echo deployed > deploy-out/done.txt"]
secrets = ["TOKEN"]
outputs = ["deploy-out/"]
"#,
    );
    let out = run(
        &ws,
        &["deploy", "target:tool", "--json"],
        &[("TOKEN", "supersecret")],
    );
    assert!(!out.status.success());
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        combined.to_ascii_lowercase().contains("confirm"),
        "{combined}"
    );

    let out = run(
        &ws,
        &["deploy", "target:tool", "--dry-run", "--json"],
        &[("TOKEN", "supersecret")],
    );
    assert!(
        out.status.success(),
        "deploy dry-run should plan without secret or side effects: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let dry = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!dry.contains("supersecret"), "dry-run leaked secret: {dry}");
    assert!(!ws.join("deploy-out").exists(), "dry-run executed deploy");

    let out = run(
        &ws,
        &["deploy", "target:tool", "--confirm", "--json"],
        &[("TOKEN", "supersecret")],
    );
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    assert!(
        !stdout.contains("supersecret"),
        "secret leaked in output: {stdout}"
    );
    assert!(
        !stderr.contains("supersecret"),
        "secret leaked in stderr: {stderr}"
    );
    assert!(ws.join("deploy-out/done.txt").is_file());

    let out = run(
        &ws,
        &["deploy", "target:tool", "--confirm", "--frozen", "--json"],
        &[("TOKEN", "supersecret")],
    );
    assert!(!out.status.success(), "frozen deploy must fail");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        combined.contains("deploy is forbidden under --frozen"),
        "expected explicit frozen deploy rejection: {combined}"
    );
}

#[test]
fn run_forwards_trailing_args_verbatim() {
    let ws = temp_ws("run-args");
    write(
        &ws.join("polyorch.toml"),
        r#"[workspace]
name = "run-args"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "system"
exec = "host"

[env.system]
provider = "system"

[exec.host]
provider = "host"

[targets.tool]
adapter = "process"
manifest = "process.toml"
"#,
    );
    write(
        &ws.join("process.toml"),
        r#"[run]
command = ["/bin/sh", "-c", "printf '%s\n' \"$@\"", "sh"]
"#,
    );
    let out = run(
        &ws,
        &[
            "run",
            "target:tool",
            "--json",
            "--",
            "--flag",
            "space arg",
            "$HOME",
        ],
        &[],
    );
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    let events = event_lines(&stdout);
    let text: String = events
        .iter()
        .filter(|e| e["type"] == "taskLog")
        .filter_map(|e| e["text"].as_str())
        .collect::<Vec<_>>()
        .join("");
    assert!(text.contains("--flag"), "{text}");
    assert!(text.contains("space arg"), "{text}");
    assert!(text.contains("$HOME"), "args must not shell-expand: {text}");
}

#[test]
fn clean_skips_provider_materialization() {
    let ws = temp_ws("clean-provider");
    copy_dir(&repo().join("tests/fixtures/workspace-min"), &ws);
    let trace = ws.join("pixi.trace");
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexit 0\n",
        trace.display()
    );
    write(&ws.join("fakebin/pixi"), &script);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = ws.join("fakebin/pixi");
        let mut perms = fs::metadata(&path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&path, perms).unwrap();
    }
    let build_dir = ws.join(".polyorch/build/cpp_core/release");
    fs::create_dir_all(&build_dir).unwrap();
    write(&build_dir.join("CMakeCache.txt"), "dummy\n");
    let path = format!(
        "{}:{}",
        ws.join("fakebin").display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let out = Command::new(binary())
        .current_dir(&ws)
        .env("PATH", path)
        .args(["clean", "target:cpp_core", "--json"])
        .output()
        .unwrap();
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    assert!(!build_dir.exists());
    let trace_text = fs::read_to_string(&trace).unwrap_or_default();
    assert!(
        !trace_text.lines().any(|line| line.starts_with("install")),
        "clean must not materialize provider env: {trace_text}"
    );
}

fn cmake_system_workspace(tag: &str) -> PathBuf {
    let ws = temp_ws(tag);
    copy_dir(
        &repo().join("tests/fixtures/workspace-min/native"),
        &ws.join("native"),
    );
    write(
        &ws.join("polyorch.toml"),
        r#"[workspace]
name = "cmake-actions"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "system"
exec = "host"

[env.system]
provider = "system"

[exec.host]
provider = "host"

[targets.cpp_core]
adapter = "cmake"
manifest = "native/CMakePresets.json"
preset = "release"
"#,
    );
    ws
}

#[test]
fn cmake_configure_build_pack_sdk_install_clean_and_preview() {
    let ws = cmake_system_workspace("cmake-actions");
    let out = run(&ws, &["build", "target:cpp_core", "--json"], &[]);
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    let events = event_lines(&stdout);
    let started: Vec<String> = events
        .iter()
        .filter(|e| e["type"] == "taskStarted")
        .filter_map(|e| e["ref"].as_str().map(str::to_string))
        .collect();
    let c = started
        .iter()
        .position(|r| r == "target:cpp_core#configure")
        .expect("configure started");
    let b = started
        .iter()
        .position(|r| r == "target:cpp_core#build")
        .expect("build started");
    assert!(c < b, "{started:?}");
    assert!(ws
        .join(".polyorch/build/cpp_core/release/CMakeCache.txt")
        .is_file());

    let out = run(
        &ws,
        &["pack", "target:cpp_core", "--out-dir", "dist/sdk", "--json"],
        &[],
    );
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    assert!(ws.join("dist/sdk/include/engine.h").is_file());
    assert!(ws
        .join("dist/sdk/lib/cmake/acme/acmeConfig.cmake")
        .is_file());
    assert!(ws.join("dist/sdk/lib/pkgconfig/acme.pc").is_file());
    let manifest: Value =
        serde_json::from_str(&fs::read_to_string(ws.join("dist/sdk/sdk-manifest.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["target"], "cpp_core");
    assert_eq!(manifest["external"], true);
    assert_eq!(manifest["provider"], "system");
    assert!(
        manifest["licenses"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some("share/licenses/LICENSE")),
        "{manifest}"
    );

    // Relocated independent consumers: CMake find_package and pkg-config.
    let relocated_root = temp_ws("cmake-sdk-relocated");
    copy_dir(&ws.join("dist/sdk"), &relocated_root.join("sdk"));
    let relocated = relocated_root.join("sdk");
    let consumer = relocated_root.join("consumer");
    write(
        &consumer.join("CMakeLists.txt"),
        "cmake_minimum_required(VERSION 3.16)\nproject(consumer C)\nfind_package(acme CONFIG REQUIRED)\nadd_executable(app main.c)\ntarget_link_libraries(app PRIVATE acme::engine)\n",
    );
    write(
        &consumer.join("main.c"),
        "#include <engine.h>\nint main(void) { return acme_engine_version() == 1 ? 0 : 1; }\n",
    );
    let cmake_out = Command::new("cmake")
        .args([
            "-S",
            consumer.to_str().unwrap(),
            "-B",
            consumer.join("build").to_str().unwrap(),
        ])
        .arg(format!("-DCMAKE_PREFIX_PATH={}", relocated.display()))
        .output()
        .expect("cmake configure consumer");
    assert!(
        cmake_out.status.success(),
        "relocated cmake configure failed: {}{}",
        String::from_utf8_lossy(&cmake_out.stdout),
        String::from_utf8_lossy(&cmake_out.stderr)
    );
    let build_out = Command::new("cmake")
        .args(["--build", consumer.join("build").to_str().unwrap()])
        .output()
        .expect("cmake build consumer");
    assert!(
        build_out.status.success(),
        "relocated cmake build failed: {}{}",
        String::from_utf8_lossy(&build_out.stdout),
        String::from_utf8_lossy(&build_out.stderr)
    );
    let run_out = Command::new(consumer.join("build/app"))
        .env("LD_LIBRARY_PATH", relocated.join("lib"))
        .output()
        .expect("run relocated cmake consumer");
    assert!(
        run_out.status.success(),
        "relocated consumer failed: {run_out:?}"
    );

    let pkg_env = format!("{}/lib/pkgconfig", relocated.display());
    let pkg_out = Command::new("pkg-config")
        .env("PKG_CONFIG_PATH", &pkg_env)
        .args(["--cflags", "--libs", "acme"])
        .output()
        .expect("pkg-config query");
    assert!(
        pkg_out.status.success(),
        "relocated pkg-config failed: {}{}",
        String::from_utf8_lossy(&pkg_out.stdout),
        String::from_utf8_lossy(&pkg_out.stderr)
    );
    let pkg_flags = String::from_utf8_lossy(&pkg_out.stdout).into_owned();
    assert!(
        pkg_flags.contains("-I") && pkg_flags.contains("-lengine"),
        "{pkg_flags}"
    );
    let pkg_app = relocated_root.join("pkg-consumer");
    let cc_out = Command::new("sh")
        .current_dir(relocated_root.join("consumer"))
        .env("PKG_CONFIG_PATH", &pkg_env)
        .args([
            "-c",
            &format!(
                "cc $(PKG_CONFIG_PATH='{}' pkg-config --cflags acme) main.c $(PKG_CONFIG_PATH='{}' pkg-config --libs acme) -o '{}'",
                pkg_env,
                pkg_env,
                pkg_app.display()
            ),
        ])
        .output()
        .expect("pkg-config consumer compile");
    assert!(
        cc_out.status.success(),
        "pkg-config consumer compile failed: {}{}",
        String::from_utf8_lossy(&cc_out.stdout),
        String::from_utf8_lossy(&cc_out.stderr)
    );
    let pkg_run = Command::new(&pkg_app)
        .env("LD_LIBRARY_PATH", relocated.join("lib"))
        .output()
        .expect("run pkg-config consumer");
    assert!(
        pkg_run.status.success(),
        "pkg-config consumer failed: {pkg_run:?}"
    );

    let out = run(
        &ws,
        &["pack", "target:cpp_core", "--out-dir", "dist/sdk", "--json"],
        &[],
    );
    assert!(
        !out.status.success(),
        "non-empty pack destination must fail"
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("POLYORCH_ADAPTER_PACK_DEST_NONEMPTY"),
        "{stdout}"
    );

    let out = run(
        &ws,
        &[
            "install",
            "target:cpp_core",
            "--prefix",
            "install-root",
            "--json",
        ],
        &[],
    );
    let code = out.status.code().unwrap_or(-1);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(code, 0, "install failed: {stderr}");
    assert!(ws.join("install-root/include/engine.h").is_file());
    assert!(ws.join("install-root/sdk-manifest.json").is_file());

    let (code, plan, _) = run_json(&ws, &["plan", "target:cpp_core#clean", "--json"], &[]);
    assert_eq!(code, 0);
    let actions = plan["data"]["actions"].as_array().expect("actions");
    let clean = actions
        .iter()
        .find(|a| a["verb"] == "clean")
        .expect("clean action");
    assert!(clean["outputs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o == ".polyorch/build/cpp_core/release"));
    assert!(clean["outputSizes"]
        .as_object()
        .unwrap()
        .values()
        .any(|v| v.as_u64().unwrap_or(0) > 0));
    assert!(ws.join(".polyorch/build/cpp_core/release").is_dir());
    let out = run(&ws, &["clean", "target:cpp_core", "--json"], &[]);
    assert_eq!(
        out.status.code().unwrap_or(-1),
        0,
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!ws.join(".polyorch/build/cpp_core/release").exists());
}

#[test]
fn cmake_pack_fails_closed_on_absolute_workspace_path_leak() {
    let ws = cmake_system_workspace("cmake-leak");
    let cmake_lists = ws.join("native/CMakeLists.txt");
    let mut text = fs::read_to_string(&cmake_lists).unwrap();
    text.push_str(
        "\nfile(WRITE \"${CMAKE_CURRENT_BINARY_DIR}/leak.txt\" \"${CMAKE_SOURCE_DIR}\")\ninstall(FILES \"${CMAKE_CURRENT_BINARY_DIR}/leak.txt\" DESTINATION .)\n",
    );
    fs::write(&cmake_lists, text).unwrap();
    let out = run(
        &ws,
        &[
            "pack",
            "target:cpp_core",
            "--out-dir",
            "dist/leak",
            "--json",
        ],
        &[],
    );
    assert!(!out.status.success(), "path leak must fail pack");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("POLYORCH_ADAPTER_SDK_ABSOLUTE_PATH_LEAK"),
        "{stdout}"
    );
    assert!(
        !ws.join("dist/leak").exists(),
        "failed SDK output must be cleaned up"
    );
}

fn js_target_workspace(tag: &str, config: &str, scripts: &[(&str, &str)]) -> PathBuf {
    let ws = temp_ws(tag);
    write(&ws.join("polyorch.toml"), config);
    write(
        &ws.join("process.toml"),
        "[build]\ncommand = [\"/bin/true\"]\n",
    );
    for (rel, body) in scripts {
        write(&ws.join(rel), body);
    }
    ws
}

#[test]
fn bundle_merged_dedupe_isolated_and_collision_fail_closed() {
    let config = r#"[workspace]
name = "bundle-test"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "system"
exec = "host"

[env.system]
provider = "system"

[exec.host]
provider = "host"

[targets.one]
adapter = "process"
manifest = "process.toml"
[targets.one.actions.pack]
action = "pack_one"

[targets.two]
adapter = "process"
manifest = "process.toml"
[targets.two.actions.pack]
action = "pack_two"

[targets.bad]
adapter = "process"
manifest = "process.toml"
[targets.bad.actions.pack]
action = "pack_bad"

[actions.pack_one]
runtime = "js"
script = "scripts/one.js"
outputs = ["pkg-one/"]

[actions.pack_two]
runtime = "js"
script = "scripts/two.js"
outputs = ["pkg-two/"]

[actions.pack_bad]
runtime = "js"
script = "scripts/bad.js"
outputs = ["pkg-bad/"]

[bundles.merged]
layout = "merged"
out_dir = "dist/merged"
members = [{ target = "one" }, { target = "two" }]

[bundles.isolated]
layout = "isolated"
out_dir = "dist/isolated"
members = [{ target = "one", slot = "first" }, { target = "two", slot = "second" }]

[bundles.collision]
layout = "merged"
out_dir = "dist/collision"
members = [{ target = "one" }, { target = "bad" }]
"#;
    let scripts = [
        (
            "scripts/one.js",
            "polyorch.fs.mkdir('pkg-one', { recursive: true }); polyorch.fs.writeFile('pkg-one/shared.txt', 'same'); polyorch.fs.writeFile('pkg-one/one.txt', 'one');\n",
        ),
        (
            "scripts/two.js",
            "polyorch.fs.mkdir('pkg-two', { recursive: true }); polyorch.fs.writeFile('pkg-two/shared.txt', 'same'); polyorch.fs.writeFile('pkg-two/two.txt', 'two');\n",
        ),
        (
            "scripts/bad.js",
            "polyorch.fs.mkdir('pkg-bad', { recursive: true }); polyorch.fs.writeFile('pkg-bad/shared.txt', 'different');\n",
        ),
    ];
    let ws = js_target_workspace("bundle", config, &scripts);

    let out = run(&ws, &["pack", "bundle:merged", "--json"], &[]);
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    assert_eq!(
        fs::read_to_string(ws.join("dist/merged/shared.txt")).unwrap(),
        "same"
    );
    assert!(ws.join("dist/merged/one.txt").is_file());
    assert!(ws.join("dist/merged/two.txt").is_file());
    let manifest: Value = serde_json::from_str(
        &fs::read_to_string(ws.join("dist/merged/sdk-manifest.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(manifest["layout"], "merged");
    assert_eq!(manifest["members"].as_array().unwrap().len(), 2);

    let out = run(&ws, &["pack", "bundle:isolated", "--json"], &[]);
    assert_eq!(
        out.status.code().unwrap_or(-1),
        0,
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(ws.join("dist/isolated/first/one.txt").is_file());
    assert!(ws.join("dist/isolated/second/two.txt").is_file());

    let out = run(&ws, &["pack", "bundle:collision", "--json"], &[]);
    assert!(!out.status.success(), "colliding bundle must fail");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("POLYORCH_ADAPTER_BUNDLE_COLLISION"),
        "{stdout}"
    );
    assert!(!ws.join("dist/collision").exists());
}

#[test]
fn bundle_destination_rejects_symlink_parent_and_escape() {
    let config = r#"[workspace]
name = "bundle-escape"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "system"
exec = "host"

[env.system]
provider = "system"

[exec.host]
provider = "host"

[targets.one]
adapter = "process"
manifest = "process.toml"
[targets.one.actions.pack]
action = "pack_one"

[actions.pack_one]
runtime = "js"
script = "scripts/one.js"
outputs = ["pkg-one/"]

[bundles.escape]
layout = "merged"
out_dir = "dist/escape"
members = [{ target = "one" }]

[bundles.dotdot]
layout = "merged"
out_dir = "dist/../escape"
members = [{ target = "one" }]
"#;
    let ws = js_target_workspace(
        "bundle-escape",
        config,
        &[(
            "scripts/one.js",
            "polyorch.fs.mkdir('pkg-one', { recursive: true }); polyorch.fs.writeFile('pkg-one/a.txt', 'a');\n",
        )],
    );
    let outside = temp_ws("bundle-outside");
    fs::create_dir_all(ws.join("dist")).unwrap();
    std::os::unix::fs::symlink(&outside, ws.join("dist/escape")).unwrap();
    let out = run(&ws, &["pack", "bundle:escape", "--json"], &[]);
    assert!(!out.status.success(), "symlinked destination must fail");
    assert!(!outside.join("sdk-manifest.json").exists());
    assert!(fs::read_dir(&outside).unwrap().next().is_none());

    let out = run(&ws, &["pack", "bundle:dotdot", "--json"], &[]);
    assert!(!out.status.success(), "parent escape must fail");
    assert!(!ws.join("escape").exists());
}

#[test]
fn deploy_guard_covers_hidden_requires_tasks_bundles_and_frozen_dry_run() {
    let base = r#"[workspace]
name = "deploy-guard"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "system"
exec = "host"

[env.system]
provider = "system"

[exec.host]
provider = "host"

[targets.tool]
adapter = "process"
manifest = "process.toml"
"#;
    let manifest = r#"[build]
command = ["/bin/sh", "-c", "echo build"]

[pack]
command = ["/bin/sh", "-c", "mkdir -p pkg-tool && echo pkg > pkg-tool/p.txt"]
outputs = ["pkg-tool/"]

[deploy]
command = ["/bin/sh", "-c", "mkdir -p deployed && echo ok > deployed/done.txt"]
outputs = ["deployed/"]
"#;
    // Explicit selector target#deploy through the `build` command still requires confirm.
    let ws = temp_ws("deploy-guard-explicit");
    write(&ws.join("polyorch.toml"), base);
    write(&ws.join("process.toml"), manifest);
    let out = run(&ws, &["build", "target:tool#deploy", "--json"], &[]);
    assert!(!out.status.success(), "target#deploy must require confirm");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        combined.to_ascii_lowercase().contains("confirm"),
        "{combined}"
    );
    let out = run(
        &ws,
        &["build", "target:tool#deploy", "--confirm", "--json"],
        &[],
    );
    assert!(
        out.status.success(),
        "confirmed target#deploy failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(ws.join("deployed/done.txt").is_file());

    // Frozen rejects deploy even in dry-run/plan.
    let out = run(
        &ws,
        &["deploy", "target:tool", "--dry-run", "--frozen", "--json"],
        &[],
    );
    assert!(!out.status.success());
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        combined.contains("deploy is forbidden under --frozen"),
        "{combined}"
    );

    // Hidden deploy declared via requires is rejected in execution and plan.
    let ws_hidden = temp_ws("deploy-guard-hidden");
    write(
        &ws_hidden.join("polyorch.toml"),
        &format!("{base}\n[targets.tool.actions.build]\nrequires = [\"deploy\"]\n"),
    );
    write(&ws_hidden.join("process.toml"), manifest);
    let out = run(
        &ws_hidden,
        &["build", "target:tool", "--confirm", "--json"],
        &[],
    );
    assert!(!out.status.success(), "hidden requires deploy must fail");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(combined.contains("hidden deploy"), "{combined}");
    let out = run(&ws_hidden, &["plan", "target:tool", "--json"], &[]);
    assert!(!out.status.success(), "plan must reject hidden deploy");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(combined.contains("hidden deploy"), "{combined}");

    // Native task deploy expansion is hidden and rejected.
    let ws_task = temp_ws("deploy-guard-task");
    write(
        &ws_task.join("polyorch.toml"),
        &format!("{base}\n[tasks.deploy_task]\nkind = \"native\"\ntarget = \"tool\"\nverb = \"deploy\"\noutputs = [\"deployed/\"]\n"),
    );
    write(&ws_task.join("process.toml"), manifest);
    let out = run(
        &ws_task,
        &["plan", "task:deploy_task", "--confirm", "--json"],
        &[],
    );
    assert!(!out.status.success(), "native deploy task must be hidden");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(combined.contains("hidden deploy"), "{combined}");

    // Bundle deploy requires confirm and rejects frozen.
    let ws_bundle = temp_ws("deploy-guard-bundle");
    write(
        &ws_bundle.join("polyorch.toml"),
        &format!("{base}\n[bundles.b]\nlayout = \"merged\"\nout_dir = \"dist/b\"\nmembers = [{{ target = \"tool\" }}]\n"),
    );
    write(&ws_bundle.join("process.toml"), manifest);
    let out = run(&ws_bundle, &["deploy", "bundle:b", "--json"], &[]);
    assert!(
        !out.status.success(),
        "bundle deploy without confirm must fail"
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        combined.to_ascii_lowercase().contains("confirm"),
        "{combined}"
    );
    let out = run(
        &ws_bundle,
        &["deploy", "bundle:b", "--confirm", "--frozen", "--json"],
        &[],
    );
    assert!(!out.status.success(), "frozen bundle deploy must fail");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        combined.contains("deploy is forbidden under --frozen"),
        "{combined}"
    );
}

#[test]
fn cmake_configure_cache_invalidates_on_binding_change_with_identical_env() {
    let ws = cmake_system_workspace("cmake-cache-cli");
    let first = run(&ws, &["configure", "target:cpp_core", "--json"], &[]);
    assert_eq!(
        first.status.code().unwrap_or(-1),
        0,
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let second = run(&ws, &["configure", "target:cpp_core", "--json"], &[]);
    assert_eq!(
        second.status.code().unwrap_or(-1),
        0,
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    let second_out = String::from_utf8_lossy(&second.stdout);
    assert!(
        second_out.contains("cache is up to date"),
        "expected configure cache reuse: {second_out}"
    );
    let config_path = ws.join("polyorch.toml");
    let original = fs::read_to_string(&config_path).unwrap();
    fs::write(
        &config_path,
        format!(
            "{original}\n[targets.cpp_core.actions.configure]\nargs = [\"--identity-change\"]\n"
        ),
    )
    .unwrap();
    let third = run(&ws, &["configure", "target:cpp_core", "--json"], &[]);
    assert_eq!(
        third.status.code().unwrap_or(-1),
        0,
        "{}",
        String::from_utf8_lossy(&third.stderr)
    );
    let third_out = String::from_utf8_lossy(&third.stdout);
    assert!(
        !third_out.contains("cache is up to date"),
        "binding identity change must reconfigure: {third_out}"
    );
    let marker = fs::read_to_string(
        ws.join(".polyorch/build/cpp_core/release/.polyorch-configure-env.json"),
    )
    .unwrap();
    assert!(marker.contains("--identity-change"), "{marker}");
}

#[test]
fn events_carry_ref_verb_and_per_action_log_files() {
    let ws = cmake_system_workspace("events-ref");
    let out = run(&ws, &["build", "target:cpp_core", "--json"], &[]);
    assert_eq!(
        out.status.code().unwrap_or(-1),
        0,
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let events = event_lines(&stdout);
    let mut finished_paths: Vec<(String, Vec<String>)> = Vec::new();
    for event in &events {
        let typ = event["type"].as_str().unwrap_or("");
        if matches!(
            typ,
            "taskStarted" | "taskLog" | "taskDiagnostic" | "taskArtifact" | "taskFinished"
        ) {
            assert!(
                event["ref"].as_str().is_some(),
                "task event missing ref: {event}"
            );
        }
        if typ == "taskFinished" && event["ref"].as_str().is_some() {
            let verb = event["verb"].as_str().unwrap_or("");
            let paths = event["logPaths"]
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            finished_paths.push((format!("{typ}:{verb}:{}", event["taskId"]), paths));
        }
    }
    let configure_finished = events
        .iter()
        .find(|e| e["type"] == "taskFinished" && e["verb"] == "configure")
        .expect("configure finished");
    let build_finished = events
        .iter()
        .find(|e| e["type"] == "taskFinished" && e["verb"] == "build")
        .expect("build finished");
    assert_eq!(configure_finished["ref"], "target:cpp_core#configure");
    assert_eq!(build_finished["ref"], "target:cpp_core#build");
    let configure_paths = configure_finished["logPaths"].as_array().unwrap();
    let build_paths = build_finished["logPaths"].as_array().unwrap();
    assert_ne!(
        configure_paths, build_paths,
        "per-action log files must not overwrite"
    );
    for path in configure_paths {
        assert!(ws.join(path.as_str().unwrap()).is_file(), "{path}");
    }
    let log_event = events
        .iter()
        .find(|e| e["type"] == "taskLog" && e["verb"] == "configure")
        .or_else(|| events.iter().find(|e| e["type"] == "taskLog"))
        .expect("taskLog event");
    assert!(log_event["ref"].as_str().is_some(), "{log_event}");
}

#[test]
fn clean_selector_mismatch_and_prerequisites_fail_closed() {
    let base = r#"[workspace]
name = "clean-guard"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "system"
exec = "host"

[env.system]
provider = "system"

[exec.host]
provider = "host"

[targets.tool]
adapter = "process"
manifest = "process.toml"
"#;
    let manifest = "[build]\ncommand = [\"/bin/true\"]\n[clean]\ncommand = [\"/bin/true\"]\n";
    let ws = temp_ws("clean-guard");
    write(&ws.join("polyorch.toml"), base);
    write(&ws.join("process.toml"), manifest);
    let out = run(&ws, &["clean", "target:tool#build", "--json"], &[]);
    assert!(!out.status.success(), "clean mismatch must fail");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        combined.contains("must request the clean action"),
        "{combined}"
    );
    let out = run(
        &ws,
        &["clean", "target:tool#build", "--dry-run", "--json"],
        &[],
    );
    assert!(!out.status.success(), "clean dry-run mismatch must fail");
    let out = run(&ws, &["build", "target:tool#clean", "--json"], &[]);
    assert!(
        !out.status.success(),
        "build selector clean mismatch must fail"
    );

    let ws_deps = temp_ws("clean-guard-deps");
    write(
        &ws_deps.join("polyorch.toml"),
        &format!("{base}\n[targets.tool.actions.clean]\nrequires = [\"build\"]\n"),
    );
    write(&ws_deps.join("process.toml"), manifest);
    let out = run(&ws_deps, &["clean", "target:tool", "--json"], &[]);
    assert!(!out.status.success(), "clean prerequisites must fail");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        combined.contains("must not have prerequisites"),
        "{combined}"
    );
    let out = run(&ws_deps, &["plan", "target:tool#clean", "--json"], &[]);
    assert!(!out.status.success(), "clean plan prerequisites must fail");
}

#[test]
fn cmake_binding_pack_output_install_preview_and_dry_run_options() {
    let ws = cmake_system_workspace("cmake-pack-output");
    let config_path = ws.join("polyorch.toml");
    let original = fs::read_to_string(&config_path).unwrap();
    fs::write(
        &config_path,
        format!("{original}\n[targets.cpp_core.actions.pack]\nout_dir = \"dist/bound-pack\"\n"),
    )
    .unwrap();
    let out = run(
        &ws,
        &[
            "install",
            "target:cpp_core",
            "--prefix",
            "install-bound",
            "--json",
        ],
        &[],
    );
    assert_eq!(
        out.status.code().unwrap_or(-1),
        0,
        "install from configured pack out_dir failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(ws.join("dist/bound-pack/include/engine.h").is_file());
    assert!(ws.join("install-bound/include/engine.h").is_file());

    let out = run(
        &ws,
        &[
            "--dry-run",
            "pack",
            "target:cpp_core",
            "--out-dir",
            "dist/preview-out",
            "--json",
        ],
        &[],
    );
    assert_eq!(
        out.status.code().unwrap_or(-1),
        0,
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let preview: Value = serde_json::from_str(&String::from_utf8_lossy(&out.stdout)).unwrap();
    let pack_action = preview["data"]["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["verb"] == "pack")
        .expect("pack action preview");
    assert!(
        pack_action["outputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o == "dist/preview-out"),
        "{pack_action}"
    );
    assert!(
        !ws.join("dist/preview-out").exists(),
        "dry-run must not pack"
    );

    let out = run(
        &ws,
        &[
            "plan",
            "target:cpp_core#install",
            "--prefix",
            "preview-install",
            "--json",
        ],
        &[],
    );
    assert_eq!(
        out.status.code().unwrap_or(-1),
        0,
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let preview: Value = serde_json::from_str(&String::from_utf8_lossy(&out.stdout)).unwrap();
    let install_action = preview["data"]["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["verb"] == "install")
        .expect("install action preview");
    assert!(
        install_action["outputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o == "preview-install"),
        "{install_action}"
    );
    assert!(
        install_action["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n.as_str().unwrap_or("").contains("dist/bound-pack")),
        "{install_action}"
    );
}

#[test]
fn cmake_configure_failure_uses_configure_diagnostic_code() {
    let ws = cmake_system_workspace("cmake-configure-fail");
    write(
        &ws.join("native/CMakeLists.txt"),
        "cmake_minimum_required(VERSION 3.16)\nproject(broken C)\nthis_command_does_not_exist(\n",
    );
    let out = run(&ws, &["configure", "target:cpp_core", "--json"], &[]);
    assert!(!out.status.success(), "broken configure must fail");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let events = event_lines(&stdout);
    let has_configure_error = events.iter().any(|e| {
        let code = e["diagnostic"]["code"].as_str().unwrap_or("");
        code == "POLYORCH_ADAPTER_CMAKE_CONFIGURE_FAILED"
    });
    assert!(has_configure_error, "{stdout}");
    assert!(
        !events.iter().any(|e| {
            e["diagnostic"]["code"].as_str() == Some("POLYORCH_ADAPTER_CMAKE_BUILD_FAILED")
        }),
        "{stdout}"
    );
}

#[test]
fn keep_going_bundle_deploy_skips_failed_member_prerequisites() {
    let config = r#"[workspace]
name = "bundle-keep-going"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "system"
exec = "host"

[env.system]
provider = "system"

[exec.host]
provider = "host"

[targets.good]
adapter = "process"
manifest = "good.toml"

[targets.bad]
adapter = "process"
manifest = "bad.toml"

[bundles.b]
layout = "merged"
out_dir = "dist/b"
members = [{ target = "good" }, { target = "bad" }]
"#;
    let ws = temp_ws("bundle-keep-going");
    write(&ws.join("polyorch.toml"), config);
    write(
        &ws.join("good.toml"),
        r#"[pack]
command = ["/bin/sh", "-c", "mkdir -p pkg-good && echo x > pkg-good/x.txt"]
outputs = ["pkg-good/"]

[deploy]
command = ["/bin/sh", "-c", "mkdir -p good-deployed && echo yes > good-deployed/done"]
outputs = ["good-deployed/"]
"#,
    );
    write(
        &ws.join("bad.toml"),
        r#"[pack]
command = ["/bin/sh", "-c", "exit 7"]

[deploy]
command = ["/bin/sh", "-c", "mkdir -p bad-deployed && echo yes > bad-deployed/done"]
outputs = ["bad-deployed/"]
"#,
    );
    let out = run(
        &ws,
        &["deploy", "bundle:b", "--confirm", "--keep-going", "--json"],
        &[],
    );
    assert!(
        !out.status.success(),
        "failed member pack must fail bundle deploy"
    );
    assert!(
        !ws.join("bad-deployed/done").exists(),
        "failed member deploy must not run"
    );
    assert!(
        !ws.join("good-deployed/done").exists(),
        "bundle deploy must be skipped when a prerequisite failed"
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let events = event_lines(&stdout);
    let bundle_skipped = events.iter().any(|e| {
        e["type"] == "taskFinished"
            && e["status"] == "skipped"
            && e["ref"].as_str().unwrap_or("").starts_with("bundle:")
    });
    assert!(bundle_skipped, "{stdout}");
}

#[test]
fn js_action_inputs_reach_context_and_provenance_and_pass_env_allowlist() {
    let ws = temp_ws("js-inputs");
    write(
        &ws.join("polyorch.toml"),
        r#"[workspace]
name = "js-inputs"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "system"
exec = "host"

[env.system]
provider = "system"

[exec.host]
provider = "host"

[targets.tool]
adapter = "process"
manifest = "process.toml"
[targets.tool.actions.pack]
action = "pack_with_input"
[targets.tool.actions.test]
action = "pass_env_ok"
[targets.tool.actions.run]
action = "pass_env_bad"

[actions.pack_with_input]
runtime = "js"
script = "scripts/pack.js"
permissions = ["process"]
inputs = ["input.txt"]
outputs = ["dist/"]

[actions.pass_env_ok]
runtime = "js"
script = "scripts/pass_ok.js"
permissions = ["process"]
outputs = ["dist-pass/"]
pass_env = ["ALLOWED"]

[actions.pass_env_bad]
runtime = "js"
script = "scripts/pass_bad.js"
permissions = ["process"]
"#,
    );
    write(&ws.join("input.txt"), "input-data");
    write(
        &ws.join("process.toml"),
        "[pack]\ncommand = [\"/bin/true\"]\n[test]\ncommand = [\"/bin/true\"]\n[run]\ncommand = [\"/bin/true\"]\n",
    );
    write(
        &ws.join("scripts/pack.js"),
        r#"if (polyorch.task.inputs.indexOf('input.txt') < 0) throw new Error('missing input');
const r = polyorch.process.run({ program: '/bin/echo', args: [polyorch.task.inputs.join(',')] });
polyorch.fs.mkdir('dist', { recursive: true });
polyorch.fs.writeFile('dist/out.txt', r.stdout.trim());
"#,
    );
    write(
        &ws.join("scripts/pass_ok.js"),
        r#"const r = polyorch.process.run({ program: '/usr/bin/env', args: [], passEnv: ['ALLOWED'] });
polyorch.fs.mkdir('dist-pass', { recursive: true });
polyorch.fs.writeFile('dist-pass/env.txt', r.stdout);
polyorch.log(r.stdout);
"#,
    );
    write(
        &ws.join("scripts/pass_bad.js"),
        "polyorch.process.run({ program: '/usr/bin/env', args: [], passEnv: ['AMBIENT_ONLY'] });\n",
    );

    let out = run(&ws, &["pack", "target:tool", "--json"], &[]);
    assert!(
        out.status.success(),
        "pack failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read_to_string(ws.join("dist/out.txt")).unwrap(),
        "input.txt"
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let events = event_lines(&stdout);
    let run_dir = events
        .iter()
        .find(|e| e["type"] == "runFinished")
        .and_then(|e| e["runDir"].as_str())
        .expect("runDir");
    let provenance = fs::read_to_string(ws.join(run_dir).join("provenance.json")).unwrap();
    assert!(provenance.contains("inputsDigest"), "{provenance}");

    let out = run(
        &ws,
        &["test", "target:tool", "--json"],
        &[
            ("ALLOWED", "pass-secret-value"),
            ("AMBIENT_ONLY", "ambient-leak-value"),
        ],
    );
    assert!(
        out.status.success(),
        "allowlisted pass_env failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(combined.contains("<redacted:ALLOWED>"), "{combined}");
    assert!(!combined.contains("pass-secret-value"), "{combined}");
    assert!(!combined.contains("ambient-leak-value"), "{combined}");

    let out = run(
        &ws,
        &["run", "target:tool", "--json"],
        &[("AMBIENT_ONLY", "ambient-leak-value")],
    );
    assert!(!out.status.success(), "non-allowlisted passEnv must fail");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(combined.contains("allowlist"), "{combined}");
    assert!(!combined.contains("ambient-leak-value"), "{combined}");
}

#[test]
fn process_manifest_secret_allowlist_does_not_require_binding_duplication() {
    let ws = temp_ws("process-manifest-secret");
    write(
        &ws.join("polyorch.toml"),
        r#"[workspace]
name = "process-secret"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "system"
exec = "host"

[env.system]
provider = "system"

[exec.host]
provider = "host"

[targets.tool]
adapter = "process"
manifest = "process.toml"
"#,
    );
    write(
        &ws.join("process.toml"),
        r#"[deploy]
command = ["/bin/sh", "-c", "echo \"$TOKEN\"; mkdir -p out && echo ok > out/done"]
secrets = ["TOKEN"]
outputs = ["out/"]
"#,
    );
    let out = run(
        &ws,
        &["deploy", "target:tool", "--confirm", "--json"],
        &[("TOKEN", "manifest-secret-value")],
    );
    assert!(
        out.status.success(),
        "manifest secret failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!combined.contains("manifest-secret-value"), "{combined}");
    assert!(ws.join("out/done").is_file());
}

#[test]
fn cmake_sdk_pack_rejects_nonrelocatable_pc_and_missing_license_install() {
    let ws = cmake_system_workspace("cmake-sdk-content");
    let original_pc = fs::read_to_string(ws.join("native/acme.pc")).unwrap();
    fs::write(
        ws.join("native/acme.pc"),
        format!("prefix={}/native\nincludedir=${{prefix}}/include\nlibdir=${{prefix}}/lib\n\nName: acme\nLibs: -L${{libdir}} -lengine\nCflags: -I${{includedir}}\n", ws.display()),
    )
    .unwrap();
    let out = run(
        &ws,
        &[
            "pack",
            "target:cpp_core",
            "--out-dir",
            "dist/bad-pc",
            "--json",
        ],
        &[],
    );
    assert!(!out.status.success(), "non-relocatable .pc must fail");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("POLYORCH_ADAPTER_CMAKE_SDK_INCOMPLETE"),
        "{stdout}"
    );
    fs::write(ws.join("native/acme.pc"), original_pc).unwrap();

    let lists_path = ws.join("native/CMakeLists.txt");
    let lists = fs::read_to_string(&lists_path).unwrap();
    fs::write(
        &lists_path,
        lists
            .lines()
            .filter(|line| !line.contains("LICENSE"))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n",
    )
    .unwrap();
    let out = run(
        &ws,
        &[
            "pack",
            "target:cpp_core",
            "--out-dir",
            "dist/no-license",
            "--json",
        ],
        &[],
    );
    assert!(!out.status.success(), "missing license install must fail");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("POLYORCH_ADAPTER_CMAKE_SDK_INCOMPLETE"),
        "{stdout}"
    );
}

fn copy_tutorial_cpp_for_system(dst: &Path) {
    copy_dir(&repo().join("examples/tutorial/cpp"), dst);
    let presets_path = dst.join("CMakePresets.json");
    let presets = fs::read_to_string(&presets_path).unwrap();
    fs::write(
        &presets_path,
        presets.replace("\"Ninja\"", "\"Unix Makefiles\""),
    )
    .unwrap();
    let lists_path = dst.join("CMakeLists.txt");
    let lists = fs::read_to_string(&lists_path).unwrap();
    assert!(
        lists.contains("install(\n    EXPORT polyglotTargets"),
        "{lists}"
    );
    let patched = lists
        .replace(
            "project(polyglot_cpp LANGUAGES C CXX)",
            "project(polyglot_cpp LANGUAGES C)",
        )
        .replace(
            "add_executable(polyglot_cpp main.cpp)",
            "add_executable(polyglot_cpp main.c)",
        );
    fs::write(&lists_path, patched).unwrap();
    write(
        &dst.join("main.c"),
        "#include <polyglot_c.h>\nint main(void) { return add_numbers(2, 3) == 5 ? 0 : 1; }\n",
    );
}

fn tutorial_cmake_workspace(tag: &str) -> PathBuf {
    let ws = temp_ws(tag);
    copy_tutorial_cpp_for_system(&ws.join("cpp"));
    write(
        &ws.join("polyorch.toml"),
        r#"[workspace]
name = "tutorial-cpp-actions"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "system"
exec = "host"

[env.system]
provider = "system"

[exec.host]
provider = "host"

[targets.cpp]
adapter = "cmake"
manifest = "cpp/CMakePresets.json"
preset = "release"
native_target = "polyglot_cpp"
"#,
    );
    ws
}

#[test]
fn tutorial_cmake_sdk_pack_install_and_relocated_consumers() {
    let ws = tutorial_cmake_workspace("tutorial-cmake");
    let out = run(
        &ws,
        &[
            "pack",
            "target:cpp",
            "--out-dir",
            "dist/tutorial-sdk",
            "--json",
        ],
        &[],
    );
    assert_eq!(
        out.status.code().unwrap_or(-1),
        0,
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    for rel in [
        "include/polyglot_c.h",
        "lib/cmake/polyglot/polyglotConfig.cmake",
        "lib/pkgconfig/polyglot_c.pc",
        "share/licenses/LICENSE",
        "sdk-manifest.json",
    ] {
        assert!(
            ws.join("dist/tutorial-sdk").join(rel).is_file(),
            "missing SDK file {rel}"
        );
    }
    let pc = fs::read_to_string(ws.join("dist/tutorial-sdk/lib/pkgconfig/polyglot_c.pc")).unwrap();
    assert!(pc.contains("prefix=${pcfiledir}/../.."), "{pc}");
    assert!(!pc.contains(&ws.to_string_lossy().into_owned()), "{pc}");
    let manifest: Value = serde_json::from_str(
        &fs::read_to_string(ws.join("dist/tutorial-sdk/sdk-manifest.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(manifest["target"], "cpp");
    assert_eq!(manifest["provider"], "system");
    assert_eq!(manifest["external"], true);
    assert!(
        manifest["licenses"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some("share/licenses/LICENSE")),
        "{manifest}"
    );

    let out = run(
        &ws,
        &[
            "install",
            "target:cpp",
            "--prefix",
            "dist/tutorial-install",
            "--json",
        ],
        &[],
    );
    assert_eq!(
        out.status.code().unwrap_or(-1),
        0,
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    for rel in [
        "include/polyglot_c.h",
        "lib/cmake/polyglot/polyglotConfig.cmake",
        "lib/pkgconfig/polyglot_c.pc",
        "share/licenses/LICENSE",
        "sdk-manifest.json",
    ] {
        assert!(
            ws.join("dist/tutorial-install").join(rel).is_file(),
            "missing installed file {rel}"
        );
    }
    assert_eq!(
        fs::read(ws.join("dist/tutorial-sdk/lib/pkgconfig/polyglot_c.pc")).unwrap(),
        fs::read(ws.join("dist/tutorial-install/lib/pkgconfig/polyglot_c.pc")).unwrap()
    );

    let relocated_root = temp_ws("tutorial-cmake-relocated");
    copy_dir(&ws.join("dist/tutorial-sdk"), &relocated_root.join("sdk"));
    let relocated = relocated_root.join("sdk");
    let consumer = relocated_root.join("consumer");
    write(
        &consumer.join("CMakeLists.txt"),
        "cmake_minimum_required(VERSION 3.16)\nproject(consumer C)\nfind_package(polyglot CONFIG REQUIRED)\nadd_executable(app main.c)\ntarget_link_libraries(app PRIVATE polyglot::polyglot_c)\n",
    );
    write(
        &consumer.join("main.c"),
        "#include <polyglot_c.h>\nint main(void) { return add_numbers(2, 3) == 5 ? 0 : 1; }\n",
    );
    let cmake_out = Command::new("cmake")
        .args([
            "-S",
            consumer.to_str().unwrap(),
            "-B",
            consumer.join("build").to_str().unwrap(),
        ])
        .arg(format!("-DCMAKE_PREFIX_PATH={}", relocated.display()))
        .output()
        .expect("cmake configure consumer");
    assert!(
        cmake_out.status.success(),
        "relocated cmake configure failed: {}{}",
        String::from_utf8_lossy(&cmake_out.stdout),
        String::from_utf8_lossy(&cmake_out.stderr)
    );
    let build_out = Command::new("cmake")
        .args(["--build", consumer.join("build").to_str().unwrap()])
        .output()
        .expect("cmake build consumer");
    assert!(
        build_out.status.success(),
        "relocated cmake build failed: {}{}",
        String::from_utf8_lossy(&build_out.stdout),
        String::from_utf8_lossy(&build_out.stderr)
    );
    let run_out = Command::new(consumer.join("build/app"))
        .output()
        .expect("run relocated cmake consumer");
    assert!(
        run_out.status.success(),
        "relocated consumer failed: {run_out:?}"
    );

    let pkg_env = format!("{}/lib/pkgconfig", relocated.display());
    let pkg_out = Command::new("pkg-config")
        .env("PKG_CONFIG_PATH", &pkg_env)
        .args(["--cflags", "--libs", "polyglot_c"])
        .output()
        .expect("pkg-config query");
    assert!(
        pkg_out.status.success(),
        "relocated pkg-config failed: {}{}",
        String::from_utf8_lossy(&pkg_out.stdout),
        String::from_utf8_lossy(&pkg_out.stderr)
    );
    let pkg_flags = String::from_utf8_lossy(&pkg_out.stdout).into_owned();
    assert!(
        pkg_flags.contains("-I") && pkg_flags.contains("-lpolyglot_c"),
        "{pkg_flags}"
    );
    let pkg_app = relocated_root.join("pkg-consumer");
    let cc_out = Command::new("sh")
        .current_dir(consumer)
        .env("PKG_CONFIG_PATH", &pkg_env)
        .args([
            "-c",
            &format!(
                "cc $(PKG_CONFIG_PATH='{}' pkg-config --cflags polyglot_c) main.c $(PKG_CONFIG_PATH='{}' pkg-config --libs polyglot_c) -o '{}'",
                pkg_env,
                pkg_env,
                pkg_app.display()
            ),
        ])
        .output()
        .expect("pkg-config consumer compile");
    assert!(
        cc_out.status.success(),
        "pkg-config consumer compile failed: {}{}",
        String::from_utf8_lossy(&cc_out.stdout),
        String::from_utf8_lossy(&cc_out.stderr)
    );
    let pkg_run = Command::new(&pkg_app)
        .output()
        .expect("run pkg-config consumer");
    assert!(
        pkg_run.status.success(),
        "pkg-config consumer failed: {pkg_run:?}"
    );
}

#[test]
fn install_prefix_capability_describe_config_cli_and_tutorial() {
    let ws = cmake_system_workspace("install-prefix");
    let find_install = |desc: &Value| -> Value {
        desc["data"]["actions"]
            .as_array()
            .expect("actions")
            .iter()
            .find(|action| action["id"] == "install")
            .expect("install action")
            .clone()
    };
    let (code, described, stderr) = run_json(&ws, &["describe", "target:cpp_core", "--json"], &[]);
    assert_eq!(code, 0, "{stderr}");
    let install = find_install(&described);
    assert_eq!(install["enabled"], false, "{described}");
    let reason = install["reason"].as_str().expect("install reason");
    assert!(
        reason.contains("--prefix") && reason.contains("config"),
        "{reason}"
    );

    let (code, described, stderr) = run_json(
        &ws,
        &[
            "describe",
            "target:cpp_core",
            "--prefix",
            "dist/cli-install",
            "--json",
        ],
        &[],
    );
    assert_eq!(code, 0, "{stderr}");
    let install = find_install(&described);
    assert_eq!(install["enabled"], true, "{described}");

    let config_path = ws.join("polyorch.toml");
    let original = fs::read_to_string(&config_path).unwrap();
    fs::write(
        &config_path,
        format!(
            "{original}\n[targets.cpp_core.actions.install]\nprefix = \"dist/config-install\"\n"
        ),
    )
    .unwrap();
    let (code, described, stderr) = run_json(&ws, &["describe", "target:cpp_core", "--json"], &[]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(find_install(&described)["enabled"], true, "{described}");
    let out = run(&ws, &["install", "target:cpp_core", "--json"], &[]);
    assert_eq!(
        out.status.code().unwrap_or(-1),
        0,
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(ws.join("dist/config-install/include/engine.h").is_file());

    // Tutorial example carries a working demo install prefix binding.
    let tutorial = temp_ws("install-prefix-tutorial");
    copy_tutorial_cpp_for_system(&tutorial.join("cpp"));
    for name in ["rust", "dotnet", "python", "js-ts"] {
        copy_dir(
            &repo().join("examples/tutorial").join(name),
            &tutorial.join(name),
        );
    }
    for name in ["pixi.toml", "pixi.lock"] {
        fs::copy(
            repo().join("examples/tutorial").join(name),
            tutorial.join(name),
        )
        .unwrap();
    }
    let tutorial_config = tutorial.join("polyorch.toml");
    let text = fs::read_to_string(repo().join("examples/tutorial/polyorch.toml")).unwrap();
    assert!(text.contains("[targets.cpp.actions.install]"), "{text}");
    assert!(text.contains("prefix = \"dist/install/cpp\""), "{text}");
    fs::write(&tutorial_config, &text).unwrap();
    let (code, described, stderr) = run_json(&tutorial, &["describe", "target:cpp", "--json"], &[]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(find_install(&described)["enabled"], true, "{described}");
    fs::write(
        &tutorial_config,
        format!("{text}\n[env.system]\nprovider = \"system\"\n"),
    )
    .unwrap();
    let out = run(
        &tutorial,
        &["install", "target:cpp", "--env", "system", "--json"],
        &[],
    );
    assert_eq!(
        out.status.code().unwrap_or(-1),
        0,
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(tutorial
        .join("dist/install/cpp/include/polyglot_c.h")
        .is_file());
}

#[test]
fn failed_prerequisite_emits_skipped_downstream_events() {
    let config = r#"[workspace]
name = "prereq-skip"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "system"
exec = "host"

[env.system]
provider = "system"

[exec.host]
provider = "host"

[targets.tool]
adapter = "process"
manifest = "process.toml"

[targets.tool.actions.install]
requires = ["pack"]
"#;
    let ws = temp_ws("prereq-skip");
    write(&ws.join("polyorch.toml"), config);
    write(
        &ws.join("process.toml"),
        r#"[pack]
command = ["/bin/sh", "-c", "exit 7"]

[install]
command = ["/bin/sh", "-c", "mkdir -p installed && echo done > installed/done"]
"#,
    );
    for extra in [None, Some("--keep-going")] {
        let mut args = vec!["install", "target:tool"];
        if let Some(extra) = extra {
            args.push(extra);
        }
        args.push("--json");
        let out = run(&ws, &args, &[]);
        assert!(
            !out.status.success(),
            "failed pack prerequisite must fail install"
        );
        assert!(
            !ws.join("installed/done").exists(),
            "install command must not run after prerequisite failure"
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        let events = event_lines(&stdout);
        let install_skipped = events.iter().find(|event| {
            event["type"] == "taskFinished"
                && event["status"] == "skipped"
                && event["ref"] == "target:tool#install"
                && event["verb"] == "install"
        });
        assert!(
            install_skipped.is_some(),
            "missing skipped install taskFinished: {stdout}"
        );
        let install_diag = events.iter().find(|event| {
            event["type"] == "taskDiagnostic"
                && event["ref"] == "target:tool#install"
                && event["diagnostic"]["code"] == "POLYORCH_TASK_SKIPPED"
        });
        let diag = install_diag.unwrap_or_else(|| panic!("missing skipped diagnostic: {stdout}"));
        let message = diag["diagnostic"]["message"].as_str().unwrap_or("");
        assert!(
            message.contains("dependency") && message.contains("pack"),
            "{message}"
        );
        let finished = events
            .iter()
            .rev()
            .find(|event| event["type"] == "runFinished")
            .expect("runFinished");
        assert_eq!(finished["counts"]["skipped"], 1, "{finished}");
        assert!(
            finished["counts"]["failed"].as_u64().unwrap_or(0) >= 1,
            "{finished}"
        );
    }
}

fn rust_system_workspace(tag: &str) -> PathBuf {
    let ws = temp_ws(tag);
    copy_dir(&repo().join("examples/tutorial/rust"), &ws.join("rust"));
    write(
        &ws.join("polyorch.toml"),
        r#"[workspace]
name = "rust-actions"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "system"
exec = "host"

[env.system]
provider = "system"

[exec.host]
provider = "host"

[targets.rust]
adapter = "cargo"
manifest = "rust/Cargo.toml"
package = "polyglot_rust"
profile = "dev"
"#,
    );
    ws
}

#[test]
fn cargo_clean_cli_tutorial_rust_removes_owned_target_dir() {
    let ws = rust_system_workspace("cargo-clean-cli");
    let out = run(&ws, &["build", "target:rust", "--json"], &[]);
    assert_eq!(
        out.status.code().unwrap_or(-1),
        0,
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let target_dir = ws.join(".polyorch/build/rust/linux-x64/cargo");
    assert!(target_dir.is_dir(), "build target dir missing");
    let out = run(&ws, &["clean", "target:rust", "--json"], &[]);
    assert_eq!(
        out.status.code().unwrap_or(-1),
        0,
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!target_dir.exists(), "clean must remove Cargo target dir");
    let events = event_lines(&String::from_utf8_lossy(&out.stdout));
    let clean_started = events
        .iter()
        .find(|event| event["type"] == "taskStarted" && event["ref"] == "target:rust#clean")
        .expect("clean taskStarted");
    assert_eq!(clean_started["verb"], "clean");
}

#[test]
fn rust_pack_reports_default_crate_outputs_and_provenance() {
    let ws = rust_system_workspace("rust-pack");
    let out = run(&ws, &["pack", "target:rust", "--json"], &[]);
    assert_eq!(
        out.status.code().unwrap_or(-1),
        0,
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let events = event_lines(&stdout);
    let crate_events: Vec<&Value> = events
        .iter()
        .filter(|event| {
            event["type"] == "taskArtifact"
                && event["ref"] == "target:rust#pack"
                && event["artifact"]["locator"]
                    .as_str()
                    .is_some_and(|locator| locator.ends_with(".crate"))
        })
        .collect();
    assert!(
        !crate_events.is_empty(),
        "default pack must emit .crate artifact event: {stdout}"
    );
    for event in &crate_events {
        let locator = event["artifact"]["locator"].as_str().unwrap();
        assert!(!locator.contains("tmp-crate"), "{locator}");
        assert!(ws.join(locator).is_file(), "{locator}");
    }
    let pack_finished = events
        .iter()
        .find(|event| {
            event["type"] == "taskFinished"
                && event["ref"] == "target:rust#pack"
                && event["status"] == "success"
        })
        .expect("pack finished");
    assert!(
        !pack_finished["artifactIds"]
            .as_array()
            .unwrap_or(&Vec::new())
            .is_empty(),
        "{pack_finished}"
    );
    assert!(
        !stdout.contains("tmp-crate"),
        "tmp-crate scratch leaked into events: {stdout}"
    );
    let run_dir = events
        .iter()
        .rev()
        .find(|event| event["type"] == "runFinished")
        .and_then(|event| event["runDir"].as_str())
        .expect("runDir");
    let provenance: Value = serde_json::from_str(
        &fs::read_to_string(ws.join(run_dir).join("provenance.json")).unwrap(),
    )
    .unwrap();
    let tasks = provenance["tasks"].as_array().expect("provenance tasks");
    let pack_task = tasks
        .iter()
        .find(|task| task["taskId"] == "rust" && task["artifacts"].is_array())
        .expect("pack task provenance");
    assert!(
        pack_task["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|artifact| artifact["locator"]
                .as_str()
                .is_some_and(|locator| locator.ends_with(".crate"))),
        "{pack_task}"
    );
    assert!(
        pack_task["outputsDigest"]
            .as_str()
            .is_some_and(|digest| !digest.is_empty()),
        "{pack_task}"
    );

    // Explicit --out-dir keeps copying crates to the destination directory.
    let out = run(
        &ws,
        &[
            "pack",
            "target:rust",
            "--out-dir",
            "dist/explicit-crates",
            "--json",
        ],
        &[],
    );
    assert_eq!(
        out.status.code().unwrap_or(-1),
        0,
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let copied: Vec<String> = fs::read_dir(ws.join("dist/explicit-crates"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".crate"))
        .collect();
    assert!(
        !copied.is_empty(),
        "explicit out-dir must receive .crate files"
    );
    assert!(ws.join("dist/explicit-crates/sdk-manifest.json").is_file());
}

#[test]
fn cargo_compiler_span_maps_to_failure_diagnostic_detail_location() {
    let ws = temp_ws("cargo-span-events");
    write(
        &ws.join("polyorch.toml"),
        r#"[workspace]
name = "cargo-span-events"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "system"
exec = "host"

[env.system]
provider = "system"

[exec.host]
provider = "host"

[targets.rust]
adapter = "cargo"
manifest = "rust/Cargo.toml"
package = "span"

[targets.rust.actions.build]
secrets = ["MY_SECRET"]
"#,
    );
    write(
        &ws.join("rust/Cargo.toml"),
        "[package]\nname = \"span\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(&ws.join("rust/src/main.rs"), "fn main() {}\n");
    let fakebin = ws.join("fakebin");
    fs::create_dir_all(&fakebin).unwrap();
    let metadata = serde_json::json!({
        "packages": [{
            "id": "span-id",
            "name": "span",
            "version": "0.1.0",
            "manifest_path": ws.join("rust/Cargo.toml").to_string_lossy(),
            "features": {},
            "targets": [{"name": "span"}]
        }],
        "workspace_members": ["span-id"],
        "workspace_default_members": ["span-id"],
        "workspace_root": ws.to_string_lossy(),
    });
    let script = format!(
        r#"#!/bin/sh
if [ "$1" = "metadata" ]; then
cat <<'JSON'
{metadata}
JSON
exit 0
fi
cat <<'JSON'
{{"reason":"compiler-message","message":{{"level":"error","message":"mismatched types supersecret","code":{{"code":"E0308"}},"rendered":"error[E0308]: mismatched types supersecret\n  --> rust/src/main.rs:12:3\n","spans":[{{"file_name":"rust/src/main.rs","is_primary":true,"line_start":12,"column_start":3,"line_end":12,"column_end":9}}]}}}}
{{"reason":"build-finished","success":false}}
JSON
exit 1
"#,
        metadata = serde_json::to_string(&metadata).unwrap()
    );
    write(&fakebin.join("cargo"), &script);
    use std::os::unix::fs::PermissionsExt;
    let mut perms = fs::metadata(fakebin.join("cargo")).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(fakebin.join("cargo"), perms).unwrap();
    let path = format!(
        "{}:{}",
        fakebin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let out = run(
        &ws,
        &["build", "target:rust", "--json"],
        &[("PATH", path.as_str()), ("MY_SECRET", "supersecret")],
    );
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(code, 1, "stdout={stdout} stderr={stderr}");
    let events = event_lines(&stdout);
    let log_text: String = events
        .iter()
        .filter(|event| event["type"] == "taskLog" && event["ref"] == "target:rust#build")
        .filter_map(|event| event["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        log_text.contains("error[E0308]: mismatched types"),
        "{log_text}"
    );
    assert!(log_text.contains("rust/src/main.rs:12:3"), "{log_text}");
    assert!(log_text.contains("<redacted:MY_SECRET>"), "{log_text}");
    assert!(
        !stdout.contains("supersecret"),
        "secret leaked into events: {stdout}"
    );
    let diag = events
        .iter()
        .filter(|event| event["type"] == "taskDiagnostic")
        .find(|event| event["diagnostic"]["code"] == "POLYORCH_ADAPTER_CARGO_BUILD_FAILED")
        .or_else(|| {
            events.iter().find(|event| {
                event["type"] == "runFinished"
                    && event["diagnostics"].as_array().is_some_and(|list| {
                        list.iter()
                            .any(|d| d["code"] == "POLYORCH_ADAPTER_CARGO_BUILD_FAILED")
                    })
            })
        })
        .expect("cargo failure diagnostic");
    let diagnostic = if diag["type"] == "taskDiagnostic" {
        &diag["diagnostic"]
    } else {
        diag["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["code"] == "POLYORCH_ADAPTER_CARGO_BUILD_FAILED")
            .unwrap()
    };
    let location = &diagnostic["detail"]["location"];
    assert_eq!(location["path"], "rust/src/main.rs", "{diagnostic}");
    assert_eq!(location["line"], 12);
    assert_eq!(location["column"], 3);
    let finished = events
        .iter()
        .find(|event| event["type"] == "runFinished")
        .unwrap();
    assert_eq!(finished["status"], "failed");
    assert_eq!(finished["exitCode"], 1);
}
