//! Dedicated clean-staging-root command contract tests (Rulings 6-8).

use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_polyorch")
}

fn temp_ws(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "polyorch-staging-cleanup-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("polyorch.toml"),
        r#"[workspace]
name = "clean-test"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
platform_set = "linux"
env = "dev"
exec = "host"

[platform_sets.linux]
platforms = ["linux-x64"]

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[targets.cpp_util]
adapter = "process"
manifest = "process.json"
"#,
    )
    .unwrap();
    let root = dir.join("dist/install/bindings");
    fs::create_dir_all(root.join("bindings")).unwrap();
    fs::write(root.join("bindings/old.txt"), "old").unwrap();
    fs::create_dir_all(root.join("cpp-util")).unwrap();
    fs::write(root.join("cpp-util/sdk.txt"), "old").unwrap();
    fs::create_dir_all(root.join("cpp_util")).unwrap();
    fs::write(root.join("cpp_util/keep.txt"), "keep").unwrap();
    dir
}

fn run(ws: &PathBuf, args: &[&str]) -> (i32, Value) {
    let out: Output = Command::new(binary())
        .current_dir(ws)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let value: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!(
            "invalid json ({e}): stdout={stdout} stderr={}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (code, value)
}

#[test]
fn dry_run_and_flag_clean_only_known_legacy_entries() {
    let ws = temp_ws("clean");
    let root = ws.join("dist/install/bindings");
    let (code, out) = run(&ws, &["clean-staging-root", "--dry-run", "--json"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(out["data"]["dryRun"], true);
    let would: Vec<String> = out["data"]["wouldDelete"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(would, vec!["bindings", "cpp-util"]);
    assert!(root.join("bindings/old.txt").is_file());
    assert!(root.join("cpp_util/keep.txt").is_file());

    let (code, out) = run(&ws, &["clean-staging-root", "--json"]);
    assert_eq!(code, 2, "{out}");
    assert!(out["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_USAGE_STAGING_CLEAN_CONFIRMATION_REQUIRED"));
    assert!(root.join("bindings/old.txt").is_file());

    let (code, out) = run(&ws, &["clean-staging-root", "--clear-stale-dist", "--json"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(out["data"]["dryRun"], false);
    let deleted: Vec<String> = out["data"]["deleted"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(deleted, vec!["bindings", "cpp-util"]);
    assert!(!root.join("bindings").exists());
    assert!(!root.join("cpp-util").exists());
    assert!(root.join("cpp_util/keep.txt").is_file());
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn unknown_entries_and_locked_frozen_fail_closed_without_deleting() {
    let ws = temp_ws("refuse");
    let root = ws.join("dist/install/bindings");
    fs::write(root.join("foreign.txt"), "foreign").unwrap();
    let (code, out) = run(&ws, &["clean-staging-root", "--clear-stale-dist", "--json"]);
    assert_eq!(code, 1, "{out}");
    assert!(out["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_USAGE_STAGING_CLEAN_REFUSED"));
    assert!(root.join("bindings/old.txt").is_file());
    assert!(root.join("foreign.txt").is_file());
    fs::remove_file(root.join("foreign.txt")).unwrap();

    for flag in ["--locked", "--frozen"] {
        let (code, out) = run(
            &ws,
            &["clean-staging-root", "--clear-stale-dist", flag, "--json"],
        );
        assert_ne!(code, 0, "{flag}: {out}");
        assert!(out["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "POLYORCH_USAGE_STAGING_CLEAN_REFUSED"));
        assert!(root.join("bindings/old.txt").is_file());
    }

    #[cfg(unix)]
    {
        fs::remove_dir_all(root.join("bindings")).unwrap();
        std::os::unix::fs::symlink(root.join("cpp_util"), root.join("bindings")).unwrap();
        let (code, out) = run(&ws, &["clean-staging-root", "--clear-stale-dist", "--json"]);
        assert_eq!(code, 1, "{out}");
        assert!(root
            .join("bindings")
            .symlink_metadata()
            .unwrap()
            .file_type()
            .is_symlink());
        assert!(root.join("cpp_util/keep.txt").is_file());
    }
    let _ = fs::remove_dir_all(&ws);
}

#[cfg(unix)]
fn spawn_cleanup_pty(ws: &PathBuf, args: &[&str]) -> (std::process::Child, std::fs::File) {
    use std::fs::File;
    use std::os::fd::FromRawFd;
    use std::os::unix::process::CommandExt;
    let mut master_fd = 0;
    let mut slave_fd = 0;
    let rc = unsafe {
        libc::openpty(
            &mut master_fd,
            &mut slave_fd,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    assert_eq!(rc, 0, "openpty failed");
    let slave = unsafe { File::from_raw_fd(slave_fd) };
    let master = unsafe { File::from_raw_fd(master_fd) };
    let child = Command::new(binary())
        .current_dir(ws)
        .args(args)
        .stdin(std::process::Stdio::from(slave.try_clone().unwrap()))
        .stdout(std::process::Stdio::from(slave.try_clone().unwrap()))
        .stderr(std::process::Stdio::from(slave))
        .process_group(0)
        .spawn()
        .unwrap();
    (child, master)
}

#[cfg(unix)]
fn read_until_prompt(master: &mut std::fs::File, needle: &str) {
    use std::io::Read;
    use std::os::fd::AsRawFd;
    let mut out = Vec::new();
    let mut buf = [0u8; 512];
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        let mut pfd = libc::pollfd {
            fd: master.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let ready = unsafe { libc::poll(&mut pfd, 1, 100) };
        if ready > 0 && (pfd.revents & libc::POLLIN) != 0 {
            let n = master.read(&mut buf).unwrap_or(0);
            if n > 0 {
                out.extend_from_slice(&buf[..n]);
                if String::from_utf8_lossy(&out).contains(needle) {
                    return;
                }
            }
        }
    }
    panic!(
        "timed out waiting for prompt {needle:?}; output: {}",
        String::from_utf8_lossy(&out)
    );
}

#[cfg(unix)]
fn wait_child(child: &mut std::process::Child) -> i32 {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if let Some(status) = child.try_wait().unwrap() {
            return status.code().unwrap_or(-1);
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let _ = child.kill();
    panic!("timed out waiting for cleanup process");
}

#[cfg(unix)]
#[test]
fn tty_prompt_defaults_to_no_and_yes_deletes_legacy_only() {
    use std::io::Write;
    let ws = temp_ws("tty");
    let root = ws.join("dist/install/bindings");
    let (mut child, mut master) = spawn_cleanup_pty(&ws, &["clean-staging-root"]);
    read_until_prompt(&mut master, "[y/N]");
    master.write_all(b"\n").unwrap();
    master.flush().unwrap();
    assert_ne!(wait_child(&mut child), 0);
    assert!(
        root.join("bindings/old.txt").is_file(),
        "default No deleted files"
    );

    let (mut child, mut master) = spawn_cleanup_pty(&ws, &["clean-staging-root"]);
    read_until_prompt(&mut master, "[y/N]");
    master.write_all(b"yes\n").unwrap();
    master.flush().unwrap();
    assert_eq!(wait_child(&mut child), 0);
    assert!(!root.join("bindings").exists());
    assert!(!root.join("cpp-util").exists());
    assert!(root.join("cpp_util/keep.txt").is_file());
    let _ = fs::remove_dir_all(&ws);
}
