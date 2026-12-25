//! T2B-1..T2B-7 language adapter CLI contracts: real fixtures, lock/frozen
//! identity, doctor/plan wiring, artifacts, and provenance.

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
        "polyorch-t2b-{tag}-{}-{}",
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

fn shell_quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
}

const TARGETS: [&str; 7] = [
    "python", "node", "dotnet", "gradle", "flutter", "swiftpm", "colcon",
];

fn fake_tool(kind: &str, trace: &Path) -> String {
    let mut script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> {}\n",
        shell_quote(trace)
    );
    let writer = match kind {
        "python" => {
            r#"out=''
while [ $# -gt 0 ]; do
  case "$1" in --out-dir) shift; out="$1";; esac
  shift
done
if [ -n "$out" ]; then mkdir -p "$out"; : > "$out/polyorch_python_fixture-0.1.0-py3-none-any.whl"; fi
"#
        }
        "node" => {
            r#"out=''
while [ $# -gt 0 ]; do
  case "$1" in --pack-destination) shift; out="$1";; esac
  shift
done
if [ -n "$out" ]; then mkdir -p "$out"; : > "$out/fixture-core-0.1.0.tgz"; fi
"#
        }
        "dotnet" => {
            r#"out=''
while [ $# -gt 0 ]; do
  case "$1" in --output) shift; out="$1";; esac
  shift
done
if [ -n "$out" ]; then mkdir -p "$out"; : > "$out/Fixture.dll"; fi
"#
        }
        "gradle" => {
            r#"out=''
for arg in "$@"; do
  case "$arg" in -PpolyorchBuildDir=*) out="${arg#-PpolyorchBuildDir=}";; esac
done
if [ -n "$out" ]; then mkdir -p "$out/libs"; : > "$out/libs/app.jar"; fi
"#
        }
        "flutter" => {
            r#"out=''
while [ $# -gt 0 ]; do
  case "$1" in --output) shift; out="$1";; esac
  shift
done
if [ -n "$out" ]; then mkdir -p "$out"; : > "$out/index.html"; fi
"#
        }
        "swiftpm" => {
            r#"out=''
while [ $# -gt 0 ]; do
  case "$1" in --scratch-path) shift; out="$1";; esac
  shift
done
if [ -n "$out" ]; then mkdir -p "$out/release"; : > "$out/release/fixture"; fi
"#
        }
        "colcon" => {
            r#"out=''
while [ $# -gt 0 ]; do
  case "$1" in --install-base) shift; out="$1";; esac
  shift
done
if [ -n "$out" ]; then mkdir -p "$out/share"; : > "$out/share/fixture.txt"; fi
"#
        }
        _ => "",
    };
    script.push_str(writer);
    script.push_str("exit 0\n");
    script
}

fn setup(tag: &str) -> (PathBuf, PathBuf) {
    let ws = temp_ws(tag);
    for kind in TARGETS {
        copy_dir(
            &repo().join("tests/fixtures/languages").join(kind),
            &ws.join(kind),
        );
    }
    let fixture = repo().join("tests/fixtures/workspace-min");
    fs::copy(fixture.join("pixi.toml"), ws.join("pixi.toml")).unwrap();
    fs::copy(fixture.join("pixi.lock"), ws.join("pixi.lock")).unwrap();
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "language-ws"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[platform_sets.linux]
platforms = ["linux-x64"]

[env.dev]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[targets.python]
adapter = "python"
manifest = "python/pyproject.toml"

[targets.node]
adapter = "node"
manifest = "node/package.json"
package = "@fixture/core"

[targets.dotnet]
adapter = "dotnet"
manifest = "dotnet/Fixture.csproj"
profile = "Release"
native_target = "net8.0"

[targets.gradle]
adapter = "gradle"
manifest = "gradle/build.gradle"
package = "app"

[targets.flutter]
adapter = "flutter"
manifest = "flutter/pubspec.yaml"
package = "polyorch_flutter_fixture"
profile = "release"
native_target = "web"

[targets.swiftpm]
adapter = "swiftpm"
manifest = "swiftpm/Package.swift"
package = "PolyOrchSwiftFixture"
profile = "release"
native_target = "fixture"

[targets.colcon]
adapter = "colcon"
manifest = "colcon/package.xml"
package = "polyorch_colcon_fixture"
profile = "release"

[exec.host]
provider = "host"
"#,
    )
    .unwrap();
    let fakebin = ws.join("fakebin");
    let trace = ws.join("tools.trace");
    for (kind, program) in [
        ("python", "uv"),
        ("node", "pnpm"),
        ("dotnet", "dotnet"),
        ("gradle", "gradle"),
        ("flutter", "flutter"),
        ("swiftpm", "swift"),
        ("colcon", "colcon"),
    ] {
        let script = fake_tool(kind, &trace);
        write_executable(&fakebin.join(program), &script);
    }
    write_executable(
        &fakebin.join("pixi"),
        "#!/bin/sh\nif [ \"$1\" = \"install\" ]; then\n  mkdir -p .pixi/envs/default/bin\n  d=${0%/*}\n  for f in \"$d\"/*; do ln -sf \"$f\" \".pixi/envs/default/bin/$(basename \"$f\")\"; done\n  for t in mkdir sleep; do p=$(command -v \"$t\" 2>/dev/null) && [ -n \"$p\" ] && ln -sf \"$p\" \".pixi/envs/default/bin/$t\"; done\nfi\nif [ \"$1\" = \"shell-hook\" ]; then printf '{\"environment_variables\":{},\"activation_scripts\":[]}\n'; fi\nexit 0\n",
    );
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
    let value: Value = serde_json::from_str(text.trim()).unwrap_or_else(|error| {
        panic!(
            "invalid json {error}: {text}\nstderr={}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (code, value)
}

fn run_events(ws: &Path, fakebin: &Path, args: &[&str]) -> (i32, Vec<Value>) {
    let out = run_with_path(ws, fakebin, args);
    let code = out.status.code().unwrap_or(-1);
    let text = String::from_utf8_lossy(&out.stdout);
    let events = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect::<Vec<Value>>();
    assert!(
        !events.is_empty(),
        "no events for {args:?}: code={code} stdout={text} stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let last = events.last().unwrap();
    assert_eq!(last["type"], "runFinished", "{last}");
    assert_eq!(last["exitCode"], code, "{last}");
    (code, events)
}

#[test]
fn language_adapters_cli_end_to_end_locked_frozen_artifacts_and_doctor() {
    let (ws, fakebin) = setup("e2e");
    let (code, events) = run_events(&ws, &fakebin, &["env", "install", "--json"]);
    assert_eq!(code, 0, "env install failed: {events:?}");
    let (code, doctor) = run_json(&ws, &fakebin, &["doctor", "--json"]);
    assert_eq!(code, 0, "{doctor}");
    let checks = doctor["data"]["checks"].as_array().unwrap();
    for target in TARGETS {
        let item = checks
            .iter()
            .find(|item| item["name"] == format!("target:{target}"))
            .unwrap_or_else(|| panic!("missing doctor check for {target}: {doctor}"));
        assert_eq!(item["status"], "ok", "{item}");
    }

    for target in TARGETS {
        let (code, describe) = run_json(
            &ws,
            &fakebin,
            &["describe", &format!("target:{target}"), "--json"],
        );
        assert_eq!(code, 0, "{describe}");
        assert_eq!(describe["data"]["adapter"], target);

        let (code, plan) = run_json(
            &ws,
            &fakebin,
            &["plan", &format!("target:{target}"), "--json"],
        );
        assert_eq!(code, 0, "plan {target}: {plan}");
        assert!(!plan["data"]["steps"].as_array().unwrap().is_empty());

        let verb = if target == "node" { "pack" } else { "build" };
        let (code, events) = run_events(
            &ws,
            &fakebin,
            &[verb, &format!("target:{target}"), "--json"],
        );
        assert_eq!(
            code,
            0,
            "{target} {verb} failed: {}",
            events.last().unwrap()
        );
        let last = events.last().unwrap();
        assert_eq!(last["status"], "success", "{last}");
        assert!(ws.join("polyorch.lock").is_file());

        let (code, events) = run_events(
            &ws,
            &fakebin,
            &[verb, &format!("target:{target}"), "--frozen", "--json"],
        );
        assert_eq!(
            code,
            0,
            "{target} frozen failed: {}",
            events.last().unwrap()
        );
        let trace = fs::read_to_string(ws.join("tools.trace")).unwrap();
        let last_trace = trace.lines().last().unwrap_or("");
        match target {
            "python" => assert!(last_trace.contains("--offline"), "{last_trace}"),
            "dotnet" => assert!(last_trace.contains("--no-restore"), "{last_trace}"),
            "gradle" => assert!(last_trace.contains("--offline"), "{last_trace}"),
            "flutter" => assert!(last_trace.contains("--no-pub"), "{last_trace}"),
            "swiftpm" => {
                assert!(
                    last_trace.contains("--force-resolved-versions"),
                    "{last_trace}"
                );
                assert!(last_trace.contains("--skip-update"), "{last_trace}");
            }
            "node" => assert!(
                last_trace.contains("--filter @fixture/core"),
                "{last_trace}"
            ),
            "colcon" => assert!(last_trace.contains("--install-base"), "{last_trace}"),
            _ => unreachable!(),
        }
    }

    let lock_text = fs::read_to_string(ws.join("polyorch.lock")).unwrap();
    assert!(!lock_text.contains(&ws.display().to_string()));
    let mut provenance_records = Vec::new();
    for entry in fs::read_dir(ws.join(".polyorch/runs")).unwrap() {
        let path = entry.unwrap().path().join("provenance.json");
        if let Ok(text) = fs::read_to_string(path) {
            provenance_records.push(text);
        }
    }
    assert!(
        provenance_records.iter().any(|text| {
            text.contains("artifact:python/polyorch_python_fixture")
                && text.contains("core-computed")
        }),
        "artifact provenance record missing"
    );
    let dist = ws.join(".polyorch/build/python/linux-x64/python/dist");
    assert!(dist.read_dir().unwrap().next().is_some());
    let gradle_out = ws.join(".polyorch/build/gradle/linux-x64/gradle/libs/app.jar");
    assert!(gradle_out.is_file(), "{}", gradle_out.display());
    let colcon_out = ws.join(".polyorch/build/colcon/linux-x64/colcon/install/share/fixture.txt");
    assert!(colcon_out.is_file(), "{}", colcon_out.display());

    // Locked/frozen rejects native lock mutation through the lock input digests.
    fs::write(ws.join("python/uv.lock"), "tampered\n").unwrap();
    let (code, value) = run_json(
        &ws,
        &fakebin,
        &["build", "target:python", "--frozen", "--json"],
    );
    assert_ne!(code, 0);
    assert_eq!(value["type"], "runFinished");
    assert_eq!(value["status"], "validation_failed");
    assert_eq!(
        value["diagnostics"][0]["code"],
        "POLYORCH_LOCK_INPUT_DIGEST_MISMATCH"
    );
    fs::copy(
        repo().join("tests/fixtures/languages/python/uv.lock"),
        ws.join("python/uv.lock"),
    )
    .unwrap();
    let gradle_lock = ws.join("gradle/gradle.lockfile");
    let original_gradle_lock = fs::read_to_string(&gradle_lock).unwrap();
    fs::write(
        &gradle_lock,
        "# This is a Gradle generated file for dependency locking.\nempty=compileClasspath\n",
    )
    .unwrap();
    let (code, value) = run_json(
        &ws,
        &fakebin,
        &["build", "target:gradle", "--frozen", "--json"],
    );
    assert_ne!(code, 0);
    assert_eq!(
        value["diagnostics"][0]["code"],
        "POLYORCH_LOCK_INPUT_DIGEST_MISMATCH"
    );
    fs::write(&gradle_lock, original_gradle_lock).unwrap();

    // Missing native tool fails cleanly with the language run diagnostic.
    let (code, events) = {
        let no_uv = ws.join("no-uv-bin");
        fs::create_dir_all(&no_uv).unwrap();
        for entry in fs::read_dir(&fakebin).unwrap() {
            let entry = entry.unwrap();
            if entry.file_name() == "uv" {
                continue;
            }
            fs::copy(entry.path(), no_uv.join(entry.file_name())).unwrap();
        }
        let _ = fs::remove_file(ws.join(".pixi/envs/default/bin/uv"));
        let path = format!("{}:/usr/bin:/bin", no_uv.display());
        let out = Command::new(binary())
            .current_dir(&ws)
            .env("PATH", path)
            .args(["build", "target:python", "--json"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        let events = text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<Value>>();
        (out.status.code().unwrap_or(-1), events)
    };
    assert_ne!(code, 0);
    let failed = events.last().unwrap();
    assert_eq!(failed["type"], "runFinished");
    assert_eq!(failed["status"], "failed");
    let diags = failed["diagnostics"].as_array().unwrap();
    assert!(
        diags
            .iter()
            .any(|diag| diag["code"] == "POLYORCH_ADAPTER_NATIVE_RUN_FAILED"),
        "{failed}"
    );
}
