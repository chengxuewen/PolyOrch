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
        "platforms=linux-x64 (default) platformSet=linux (default)",
        "env=dev (default) exec=host (default)",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in {text}");
    }
    assert!(!ws.join("polyorch.lock").exists());
    assert!(!ws.join(".polyorch").exists());
    let _ = fs::remove_dir_all(&ws);
}

fn run_tui_plain(cwd: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_polyorch"))
        .current_dir(cwd)
        .env_remove("CI")
        .env("TERM", "xterm")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap()
}

#[test]
fn tui_accepts_positional_manifest_file_or_directory() {
    let ws = std::env::temp_dir().join(format!(
        "polyorch-tui-positional-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    copy_dir(&repo().join("tests/fixtures/workspace-min"), &ws);
    let abs_file = ws.join("polyorch.toml");
    let abs_file = abs_file.to_str().unwrap();
    for args in [
        vec!["tui", "--plain", "polyorch.toml"],
        vec!["tui", "--plain", "."],
        vec!["tui", "--plain", abs_file],
    ] {
        let out = run_tui_plain(&ws, &args);
        assert_eq!(
            out.status.code(),
            Some(0),
            "args={args:?} stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            text.contains("targets: 2  tasks: 4  envs: 1"),
            "args={args:?} output={text}"
        );
    }
    let conflict = run_tui_plain(
        &ws,
        &[
            "tui",
            "--plain",
            "--manifest",
            "polyorch.toml",
            "polyorch.toml",
        ],
    );
    assert_eq!(conflict.status.code(), Some(2));
    let err = String::from_utf8_lossy(&conflict.stderr);
    assert!(err.contains("not both"), "stderr={err}");
    let extra = run_tui_plain(&ws, &["tui", "--plain", "a", "b"]);
    assert_eq!(extra.status.code(), Some(2));
    let err = String::from_utf8_lossy(&extra.stderr);
    assert!(err.contains("at most one manifest path"), "stderr={err}");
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
        "--no-mouse",
        "--no-color",
        "NO_COLOR",
        "Workspace Outline",
        "Targets (",
        "Tasks (",
        "Needs",
        "Used by",
        "Action Palette",
        "Ctrl-P",
        "scrollbar",
        "drag",
        "mouse:on",
        "mouse:off",
        "mouse:unavailable",
        "clipboard",
        "copy-paste",
        "Environments (",
        "Dependencies (",
        "Execution (",
        "--env",
        "provider",
        "tool hint",
        "(default)",
        "Build b",
        "Actions Ctrl-P",
        "Actions group",
        "Details action bar",
        "Logs action bar",
        "Clear l",
        "default-visible dot directories",
        "Files/Back",
        "[ro]",
        "WriteOutcome",
        "durability best-effort",
        "durability unconfirmed",
        "s/Enter save",
        "d discard",
        "Esc cancel",
        "file is read-only",
        "protected state directory is read-only",
        "file already exists",
        "cannot check file:",
        "ORCA_TERMINAL_HANDLE",
        "ORCA_PANE_KEY",
        "ORCA_APP_VERSION",
        "ORCA_VERSION",
        "ORCA_USER_DATA",
        "ORCA_WORKSPACE_ID",
        "one-cell",
        "clickable",
        "context-aware Action Palette",
        "Files",
        "Main",
        "Logs",
        "Ctrl-E",
        "Show all",
        "pane zoom",
        "folds",
        "double-click",
        "collapsed stubs",
        "W/F rail",
        "never collapsed",
        "protected",
        "FsRoot",
        "memory-only",
        "unsaved",
        "CRLF",
        "dry-run",
        "frozen",
        "edit gate",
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
        "--no-mouse",
        "--no-color",
        "NO_COLOR",
        "Workspace Outline",
        "Targets (",
        "Tasks (",
        "Needs",
        "Used by",
        "Action Palette",
        "Ctrl-P",
        "scrollbar",
        "drag",
        "mouse:on",
        "mouse:off",
        "mouse:unavailable",
        "clipboard",
        "copy-paste",
        "Environments (",
        "Dependencies (",
        "Execution (",
        "--env",
        "provider",
        "tool hint",
        "(default)",
        "Build b",
        "Actions Ctrl-P",
        "Actions group",
        "Details action bar",
        "Logs action bar",
        "Clear l",
        "default-visible dot directories",
        "Files/Back",
        "[ro]",
        "WriteOutcome",
        "durability best-effort",
        "durability unconfirmed",
        "s/Enter save",
        "d discard",
        "Esc cancel",
        "file is read-only",
        "protected state directory is read-only",
        "file already exists",
        "cannot check file:",
        "ORCA_TERMINAL_HANDLE",
        "ORCA_PANE_KEY",
        "ORCA_APP_VERSION",
        "ORCA_VERSION",
        "ORCA_USER_DATA",
        "ORCA_WORKSPACE_ID",
        "one-cell",
        "clickable",
        "context-aware",
        "Files",
        "Main",
        "Logs",
        "Ctrl-E",
        "Show all",
        "pane zoom",
        "folds",
        "double-click",
        "collapsed stubs",
        "W/F rail",
        "never collapsed",
        "protected",
        "FsRoot",
        "memory-only",
        "unsaved",
        "CRLF",
        "dry-run",
        "frozen",
        "edit gate",
    ] {
        assert!(
            tutorials.contains(marker),
            "tutorials.md missing marker {marker:?}"
        );
    }
}

#[test]
fn tui_wrapper_help_contains_required_hardening_markers() {
    let wrapper = fs::read_to_string(repo().join("polyorch.sh")).unwrap();
    for marker in [
        "Actions group",
        "Details action bar",
        "Logs action bar",
        "Clear l",
        "default-visible dot directories",
        "Files/Back",
    ] {
        assert!(
            wrapper.contains(marker),
            "polyorch.sh missing hardening marker {marker:?}"
        );
    }
}

#[test]
fn tui_docs_forbid_stale_fallback_hidden_and_zero_width_claims() {
    for rel in ["docs/derived/cli.md", "docs/tutorials.md", "polyorch.sh"] {
        let text = fs::read_to_string(repo().join(rel)).unwrap();
        for phrase in ["Files hidden", "fallback hides Files", "zero display width"] {
            assert!(
                !text.contains(phrase),
                "{rel} contains stale claim {phrase:?}"
            );
        }
    }
}

#[test]
fn docs_no_stale_targets_only_tui_wording() {
    let files = [
        "docs/derived/cli.md",
        "docs/tutorials.md",
        "docs/derived/outline.md",
        "docs/architecture.md",
        "docs/modules/05-surface-inventory.md",
        "docs/README.md",
        "docs/plans/next-gen-orchestrator/PLAN.md",
        "docs/plans/next-gen-orchestrator/DESIGN.md",
        "docs/plans/next-gen-orchestrator/ARCHITECTURE.md",
        "README.md",
        "README_zh.md",
        "CONTRIBUTING.md",
        "examples/README.md",
        "examples/tutorial/README.md",
    ];
    let forbidden = [
        "targets-only",
        "targets only",
        "tui thin client",
        "line-oriented tui",
        "line-oriented target view",
        "full-screen interactive cmake-style tui is deferred",
        "tui thin prototype",
    ];
    let mut findings = Vec::new();
    for rel in files {
        let text = fs::read_to_string(repo().join(rel))
            .unwrap_or_else(|error| panic!("cannot read {rel}: {error}"))
            .to_lowercase();
        for phrase in forbidden {
            if text.contains(phrase) {
                findings.push(format!("{rel}: stale phrase {phrase:?}"));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "stale TUI wording:\n{}",
        findings.join("\n")
    );
}

#[test]
fn docs_no_forbidden_d82_claims() {
    let files = [
        "docs/derived/cli.md",
        "docs/derived/environment.md",
        "docs/derived/adapters.md",
        "docs/derived/outline.md",
        "docs/tutorials.md",
        "docs/architecture.md",
        "README.md",
        "README_zh.md",
        "examples/README.md",
        "examples/tutorial/README.md",
        "polyorch.sh",
    ];
    let forbidden = [
        "polyorch --offline",
        "provider = \"pip\"",
        "pixi-unpack",
        "prepacked environment",
        "pre-packed environment",
    ];
    let mut findings = Vec::new();
    for rel in files {
        let text = fs::read_to_string(repo().join(rel))
            .unwrap_or_else(|error| panic!("cannot read {rel}: {error}"))
            .to_lowercase();
        for phrase in forbidden {
            if text.contains(phrase) {
                findings.push(format!("{rel}: forbidden D82 claim {phrase:?}"));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "forbidden D82 claims:\n{}",
        findings.join("\n")
    );
}
