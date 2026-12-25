//! D78 public five-stack tutorial workspace contracts: read-only list/describe/
//! plan queries and fake-tool command mapping for Python/Node adapters.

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
        "polyorch-d78-{tag}-{}-{}",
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
        let name = entry.file_name();
        // Ignore local runtime state/materialized env copied from a developer tree.
        if matches!(name.to_str(), Some(".pixi" | ".polyorch" | "polyorch.lock")) {
            continue;
        }
        let from = entry.path();
        let to = dst.join(&name);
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

fn fixture() -> PathBuf {
    let ws = temp_ws("examples");
    copy_dir(&repo().join("examples/tutorial"), &ws);
    ws
}

fn fake_pixi_env(ws: &Path, fakebin: &Path) -> PathBuf {
    let staging = ws.join("env-tools");
    fs::create_dir_all(&staging).unwrap();
    write_executable(
        &fakebin.join("pixi"),
        "#!/bin/sh\nif [ \"$1\" = \"install\" ]; then /bin/mkdir -p .pixi/envs/default/bin; /bin/cp env-tools/* .pixi/envs/default/bin/ 2>/dev/null || true; /bin/chmod +x .pixi/envs/default/bin/* 2>/dev/null || true; fi\nif [ \"$1\" = \"shell-hook\" ]; then printf '{\"environment_variables\":{},\"activation_scripts\":[]}\n'; fi\nexit 0\n",
    );
    staging
}

fn run_json(ws: &Path, args: &[&str]) -> (i32, Value) {
    let out = Command::new(binary())
        .current_dir(ws)
        .args(args)
        .output()
        .unwrap();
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
if [ -n "$out" ]; then /bin/mkdir -p "$out"; : > "$out/polyglot_python_example-0.1.0-py3-none-any.whl"; fi
"#
        }
        "node" => {
            r#"/bin/mkdir -p ../.polyorch/build/node_js/linux-x64/node ../.polyorch/build/node_ts/linux-x64/node
"#
        }
        "dotnet" => {
            r#"out=''
while [ $# -gt 0 ]; do
  case "$1" in --output) shift; out="$1";; esac
  shift
done
if [ -n "$out" ]; then /bin/mkdir -p "$out"; : > "$out/TutorialApp.dll"; fi
"#
        }
        _ => "",
    };
    script.push_str(writer);
    script.push_str("exit 0\n");
    script
}

#[test]
fn tutorial_workspace_queries_and_fake_tool_commands() {
    let ws = fixture();
    let pixi_lock_before = fs::read(ws.join("pixi.lock")).unwrap();
    let (code, list) = run_json(&ws, &["list", "--json"]);
    assert_eq!(code, 0, "{list}");
    assert_eq!(list["command"], "list");
    let targets = list["data"]["targets"].as_array().unwrap();
    for id in ["cpp", "rust", "dotnet", "python", "node_js", "node_ts"] {
        assert!(
            targets.iter().any(|item| item == id),
            "missing {id}: {list}"
        );
    }

    for (id, adapter) in [
        ("cpp", "cmake"),
        ("rust", "cargo"),
        ("dotnet", "dotnet"),
        ("python", "python"),
        ("node_js", "node"),
        ("node_ts", "node"),
    ] {
        let selector = format!("target:{id}");
        let (code, described) = run_json(&ws, &["describe", &selector, "--json"]);
        assert_eq!(code, 0, "describe {id}: {described}");
        assert_eq!(described["data"]["adapter"], adapter, "{described}");

        let (code, plan) = run_json(&ws, &["plan", &selector, "--json"]);
        assert_eq!(code, 0, "plan {id}: {plan}");
        let expected_step = format!("target:{id}#build");
        let steps = plan["data"]["steps"].as_array().unwrap();
        assert!(
            steps.iter().any(|step| step == &expected_step),
            "missing step {expected_step}: {plan}"
        );
    }
    assert_eq!(fs::read(ws.join("pixi.lock")).unwrap(), pixi_lock_before);
    assert!(!ws.join("polyorch.lock").exists());
    assert!(!ws.join(".polyorch").exists());
    assert!(!ws.join(".pixi").exists());

    let fakebin = ws.join("fakebin");
    let prefix_bin = fake_pixi_env(&ws, &fakebin);
    let trace = ws.join("tools.trace");
    for (kind, program) in [("python", "uv"), ("node", "pnpm"), ("dotnet", "dotnet")] {
        write_executable(&prefix_bin.join(program), &fake_tool(kind, &trace));
    }

    for (target, verb) in [
        ("python", "build"),
        ("python", "test"),
        ("python", "pack"),
        ("python", "run"),
        ("node_js", "build"),
        ("node_js", "test"),
        ("node_js", "run"),
        ("node_ts", "build"),
        ("node_ts", "test"),
        ("node_ts", "run"),
        ("dotnet", "build"),
        ("dotnet", "test"),
        ("dotnet", "pack"),
        ("dotnet", "run"),
    ] {
        let selector = format!("target:{target}");
        let (code, events) = run_events(&ws, &fakebin, &[verb, &selector, "--json"]);
        assert_eq!(code, 0, "{target} {verb}: {}", events.last().unwrap());
    }
    for target in ["python", "node_js", "node_ts", "dotnet"] {
        let selector = format!("target:{target}");
        let (code, events) = run_events(&ws, &fakebin, &["clean", &selector, "--json"]);
        assert_eq!(code, 0, "{target} clean: {}", events.last().unwrap());
    }

    let trace_text = fs::read_to_string(&trace).unwrap();
    let lines: Vec<&str> = trace_text.lines().collect();
    for expected in [
        "build --wheel",
        "run pytest",
        "run build",
        "--filter @polyglot/ts-core run build",
        "test",
        "--filter @polyglot/ts-core test",
        "--artifacts-path",
        "exec",
        "polyglot-python-example",
        "run start",
    ] {
        assert!(
            lines.iter().any(|line| line.contains(expected)),
            "missing trace {expected:?} in:\n{trace_text}"
        );
    }
    assert!(
        lines
            .iter()
            .filter(|line| line.contains("build --wheel"))
            .all(|line| line.contains("--out-dir")),
        "{trace_text}"
    );
}
