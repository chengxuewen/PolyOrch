//! TUI line-oriented read-only target view integration over workspace-min.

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
fn tui_view_renders_counts_tree_and_details_without_state_writes() {
    let ws = std::env::temp_dir().join(format!(
        "polyorch-tui-view-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    copy_dir(&repo().join("tests/fixtures/workspace-min"), &ws);
    let script = "schema\nlist\ndescribe target:host\nquit\n";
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
        "targets: 2  tasks: 4  envs: 1",
        "Targets (2)",
        "cpp_core [cmake] needs=-",
        "host [cargo] needs=target:cpp_core",
        "targets (2): cpp_core, host",
        "needs=target:cpp_core",
        "platforms=- platformSet=-",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in {text}");
    }
    assert!(!ws.join("polyorch.lock").exists());
    assert!(!ws.join(".polyorch").exists());
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn tui_contract_docs_match_implemented_markers() {
    let cli = fs::read_to_string(repo().join("docs/derived/cli.md")).unwrap();
    for marker in [
        "execution: enabled",
        "execution: disabled (<reason>)",
        "targets (",
        "Targets (",
        "--dry-run",
        "--plain",
        "stderr:",
        "Client ordering",
        "ratatui",
        "alternate screen",
        "Keybindings",
        "./polyorch.sh tui",
    ] {
        assert!(cli.contains(marker), "cli.md missing marker {marker:?}");
    }
    let tutorials = fs::read_to_string(repo().join("docs/tutorials.md")).unwrap();
    for marker in [
        "polyorch tui",
        "execution: enabled",
        "stderr:",
        "examples/tutorial/polyorch.toml",
        "polyorch --manifest polyorch.toml plan target:self --json",
        "./polyorch.sh cli -h",
        "./polyorch.sh tui -h",
        "./polyorch.sh cli plan target:self --json",
        "./polyorch.sh tui",
        "--plain",
        "ratatui",
        "alternate screen",
        "Keybindings",
    ] {
        assert!(
            tutorials.contains(marker),
            "tutorials.md missing marker {marker:?}"
        );
    }
}
