//! TUI execution gating integration: piped/non-TTY execution is disabled with
//! a stable reason and leaves no workspace state behind.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn temp_ws(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "polyorch-tui-exec-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_workspace(ws: &PathBuf) {
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "tui-test"
schema = 1
polyorch = ">=0.1,<0.2"

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[tasks.hello]
kind = "exec"
command = ["/bin/sh", "-c", "printf hi > hello.txt"]
outputs = ["hello.txt"]
env_binding = "dev"
exec_binding = "host"
"#,
    )
    .unwrap();
}

#[test]
fn piped_tui_disables_execution_and_stays_usable() {
    let ws = temp_ws("piped");
    write_workspace(&ws);
    let script = "run task:hello\nschema\nquit\n";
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
        "execution: disabled (non-TTY)",
        "error run: execution disabled (non-TTY)",
        "schema config=1",
        "bye",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in {text}");
    }
    assert!(!ws.join("hello.txt").exists());
    assert!(!ws.join("polyorch.lock").exists());
    assert!(!ws.join(".polyorch").exists());
    let _ = fs::remove_dir_all(&ws);
}
