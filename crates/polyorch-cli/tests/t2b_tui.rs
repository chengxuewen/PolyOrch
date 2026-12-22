//! T2B-9 TUI thin client smoke: stable read-only JSON contracts, no execution
//! engine, no subprocess/credential ownership, and no workspace state writes.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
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

#[test]
fn tui_thin_client_reads_stable_contracts_and_never_executes() {
    let ws = std::env::temp_dir().join(format!(
        "polyorch-tui-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    copy_dir(
        &repo().join("tests/fixtures/languages/python"),
        &ws.join("python"),
    );
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "tui-ws"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[platform_sets.linux]
platforms = ["linux-x64"]

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[targets.python]
adapter = "python"
manifest = "python/pyproject.toml"
"#,
    )
    .unwrap();
    let script = "help\nschema\nlist\ngraph\ndescribe target:python\nplan target:python\nexplain target:python\ndependents target:python\nartifacts\ndoctor\nplan\nbuild target:python\nquit\n";
    let mut child = Command::new(env!("CARGO_BIN_EXE_polyorch"))
        .current_dir(&ws)
        .env_remove("CI")
        .env("TERM", "xterm")
        .args(["tui"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout);
    for expected in [
        "PolyOrch TUI (thin frontend)",
        "schema config=1 lock=1 machine=1 provenance=1 protocol=1.0",
        "targets (1): python",
        "Targets (1)",
        "targets: 1  tasks: 0  envs: 1",
        "describe selector=target:python kind=target id=python adapter=python",
        "plan selector=target:python steps=1",
        "target:python#build",
        "error plan: selector is required",
        "error build: execution disabled (non-TTY)",
        "bye",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in {text}");
    }
    assert!(!ws.join("polyorch.lock").exists());
    assert!(!ws.join(".polyorch").exists());
    let _ = fs::remove_dir_all(&ws);
}
