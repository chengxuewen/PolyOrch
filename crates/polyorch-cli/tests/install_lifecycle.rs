//! Repeatable/overwrite install lifecycle integration coverage.

use serde_json::Value;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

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
        "polyorch-install-lifecycle-{tag}-{}-{}",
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

fn run(ws: &Path, args: &[&str]) -> Output {
    Command::new(binary())
        .current_dir(ws)
        .env_remove("CI")
        .args(args)
        .output()
        .unwrap()
}

fn run_text(ws: &Path, args: &[&str]) -> (i32, String, String) {
    let out = run(ws, args);
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn bundle_workspace(tag: &str, script_body: &str) -> PathBuf {
    let ws = temp_ws(tag);
    write(
        &ws.join("polyorch.toml"),
        r#"[workspace]
name = "install-bundle"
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

[bundles.b]
layout = "merged"
out_dir = "dist/b"
members = [{ target = "one" }]
"#,
    );
    write(
        &ws.join("process.toml"),
        "[build]\ncommand = [\"/bin/true\"]\n",
    );
    write(&ws.join("scripts/one.js"), script_body);
    ws
}

fn cmake_workspace(tag: &str) -> PathBuf {
    let ws = temp_ws(tag);
    copy_dir(
        &repo().join("tests/fixtures/workspace-min/native"),
        &ws.join("native"),
    );
    write(
        &ws.join("polyorch.toml"),
        r#"[workspace]
name = "install-cmake"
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

fn ledger_files(ws: &Path) -> Vec<PathBuf> {
    let dir = ws.join(".polyorch/state/installs");
    let mut files = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json") {
                files.push(path);
            }
        }
    }
    files
}

#[test]
fn bundle_install_owned_repeat_foreign_noninteractive_and_replace() {
    let ws = bundle_workspace(
        "bundle-lifecycle",
        "polyorch.fs.mkdir('pkg-one', { recursive: true }); polyorch.fs.writeFile('pkg-one/one.txt', 'one');\n",
    );
    let (code, stdout, stderr) = run_text(
        &ws,
        &[
            "install",
            "bundle:b",
            "--prefix",
            "dist/install/b",
            "--json",
        ],
    );
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    assert_eq!(
        fs::read_to_string(ws.join("dist/install/b/one.txt")).unwrap(),
        "one"
    );
    assert!(!ws.join("dist/install/b/.polyorch").exists());
    let ledgers = ledger_files(&ws);
    assert_eq!(ledgers.len(), 1, "{ledgers:?}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&ledgers[0]).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    // Owned unchanged repeat automatically replaces and drops stale owned files.
    fs::remove_file(ws.join("pkg-one/one.txt")).ok();
    let script = "polyorch.fs.mkdir('pkg-one', { recursive: true }); polyorch.fs.writeFile('pkg-one/two.txt', 'two');\n";
    write(&ws.join("scripts/one.js"), script);
    let (code, stdout, stderr) = run_text(
        &ws,
        &[
            "install",
            "bundle:b",
            "--prefix",
            "dist/install/b",
            "--json",
        ],
    );
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    assert_eq!(
        fs::read_to_string(ws.join("dist/install/b/two.txt")).unwrap(),
        "two"
    );
    assert!(!ws.join("dist/install/b/one.txt").exists());

    // Foreign non-empty destination fails closed in --json mode.
    let foreign = ws.join("dist/install/foreign");
    fs::create_dir_all(&foreign).unwrap();
    fs::write(foreign.join("user.txt"), "user").unwrap();
    let (code, stdout, stderr) = run_text(
        &ws,
        &[
            "install",
            "bundle:b",
            "--prefix",
            "dist/install/foreign",
            "--json",
        ],
    );
    assert_ne!(code, 0, "foreign destination must fail: {stdout} {stderr}");
    let combined = format!("{stdout}{stderr}");
    assert!(
        combined.contains("POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED"),
        "{combined}"
    );
    assert!(combined.contains("\"reason\":\"foreign\""), "{combined}");
    assert_eq!(
        fs::read_to_string(foreign.join("user.txt")).unwrap(),
        "user"
    );

    // Explicit --replace succeeds and removes the foreign file.
    let (code, stdout, stderr) = run_text(
        &ws,
        &[
            "install",
            "bundle:b",
            "--prefix",
            "dist/install/foreign",
            "--replace",
            "--json",
        ],
    );
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    assert!(foreign.join("two.txt").is_file());
    assert!(!foreign.join("user.txt").exists());

    // Regular file destination keeps the old non-directory diagnostic.
    let file_dest = ws.join("dist/install/file-dest");
    fs::create_dir_all(file_dest.parent().unwrap()).unwrap();
    fs::write(&file_dest, "not a dir").unwrap();
    let (code, stdout, stderr) = run_text(
        &ws,
        &[
            "install",
            "bundle:b",
            "--prefix",
            "dist/install/file-dest",
            "--json",
        ],
    );
    assert_ne!(code, 0);
    let combined = format!("{stdout}{stderr}");
    assert!(
        combined.contains("POLYORCH_ADAPTER_BUNDLE_DEST_NONEMPTY"),
        "{combined}"
    );
    assert_eq!(fs::read_to_string(&file_dest).unwrap(), "not a dir");
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn noninteractive_foreign_destination_never_reads_stdin() {
    let ws = bundle_workspace(
        "bundle-noninteractive",
        "polyorch.fs.mkdir('pkg-one', { recursive: true }); polyorch.fs.writeFile('pkg-one/a.txt', 'a');\n",
    );
    let foreign = ws.join("dist/install/foreign");
    fs::create_dir_all(&foreign).unwrap();
    fs::write(foreign.join("user.txt"), "user").unwrap();
    let mut child = Command::new(binary())
        .current_dir(&ws)
        .env_remove("CI")
        .args([
            "install",
            "bundle:b",
            "--prefix",
            "dist/install/foreign",
            "--json",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _held_stdin = child.stdin.take();
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            panic!("non-interactive install hung reading stdin");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(!status.success());
    assert_eq!(
        fs::read_to_string(foreign.join("user.txt")).unwrap(),
        "user"
    );
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn cmake_install_repeat_modified_replace_non_directory_and_clean() {
    let ws = cmake_workspace("cmake-lifecycle");
    let prefix = "dist/install/cpp";
    let (code, stdout, stderr) = run_text(
        &ws,
        &["install", "target:cpp_core", "--prefix", prefix, "--json"],
    );
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    assert!(ws.join(prefix).join("include/engine.h").is_file());
    assert!(ws.join(prefix).join("share/licenses/LICENSE").is_file());
    let doctor = run(&ws, &["doctor", "--json"]);
    assert_eq!(
        doctor.status.code().unwrap_or(-1),
        0,
        "doctor failed: {}",
        String::from_utf8_lossy(&doctor.stderr)
    );
    let doc: Value = serde_json::from_slice(&doctor.stdout).unwrap();
    let checks = doc["data"]["checks"].as_array().unwrap();
    for name in ["state-legacy", "state-permissions", "state-symlinks"] {
        let check = checks.iter().find(|c| c["name"] == name).unwrap();
        assert_eq!(check["status"], "ok", "{name}: {check}");
    }

    // Modified owned prefix requires replacement and preserves user bytes.
    fs::write(ws.join(prefix).join("include/engine.h"), "tampered").unwrap();
    fs::write(ws.join(prefix).join("extra.txt"), "extra").unwrap();
    let (code, stdout, stderr) = run_text(
        &ws,
        &["install", "target:cpp_core", "--prefix", prefix, "--json"],
    );
    assert_ne!(code, 0);
    let combined = format!("{stdout}{stderr}");
    assert!(
        combined.contains("POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED"),
        "{combined}"
    );
    assert!(combined.contains("\"reason\":\"modified\""), "{combined}");
    assert_eq!(
        fs::read_to_string(ws.join(prefix).join("include/engine.h")).unwrap(),
        "tampered"
    );

    let (code, stdout, stderr) = run_text(
        &ws,
        &[
            "install",
            "target:cpp_core",
            "--prefix",
            prefix,
            "--replace",
            "--json",
        ],
    );
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    assert!(!ws.join(prefix).join("extra.txt").exists());
    assert_ne!(
        fs::read_to_string(ws.join(prefix).join("include/engine.h")).unwrap(),
        "tampered"
    );

    // Owned unchanged repeat replaces automatically and removes stale owned files.
    let cmake_lists = ws.join("native/CMakeLists.txt");
    let text = fs::read_to_string(&cmake_lists).unwrap();
    let updated = text.replace(
        "install(FILES acme.pc DESTINATION ${CMAKE_INSTALL_LIBDIR}/pkgconfig)",
        "install(FILES acme.pc DESTINATION ${CMAKE_INSTALL_LIBDIR}/pkgconfig-v2)",
    );
    assert_ne!(updated, text);
    fs::write(&cmake_lists, updated).unwrap();
    let (code, stdout, stderr) = run_text(
        &ws,
        &["install", "target:cpp_core", "--prefix", prefix, "--json"],
    );
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    assert!(!ws.join(prefix).join("lib/pkgconfig/acme.pc").exists());
    assert!(ws.join(prefix).join("lib/pkgconfig-v2/acme.pc").is_file());
    assert!(ws.join(prefix).join("include/engine.h").is_file());

    // Clean removes the build tree but never the installed prefix.
    let (code, stdout, stderr) = run_text(&ws, &["clean", "target:cpp_core", "--json"]);
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    assert!(!ws.join(".polyorch/build/cpp_core/release").exists());
    assert!(ws.join(prefix).join("include/engine.h").is_file());

    // Non-directory destination keeps the old adapter diagnostic.
    let file_dest = ws.join("dist/install/file-dest");
    fs::create_dir_all(file_dest.parent().unwrap()).unwrap();
    fs::write(&file_dest, "file").unwrap();
    let (code, stdout, stderr) = run_text(
        &ws,
        &[
            "install",
            "target:cpp_core",
            "--prefix",
            "dist/install/file-dest",
            "--json",
        ],
    );
    assert_ne!(code, 0);
    let combined = format!("{stdout}{stderr}");
    assert!(
        combined.contains("POLYORCH_ADAPTER_INSTALL_DEST_NONEMPTY"),
        "{combined}"
    );
    assert_eq!(fs::read_to_string(&file_dest).unwrap(), "file");
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn process_and_js_custom_install_stay_outside_managed_lifecycle() {
    // Process install with explicit prefix keeps direct env-only behavior even if
    // the destination already exists and --replace is passed.
    let ws = temp_ws("process-install-boundary");
    write(
        &ws.join("polyorch.toml"),
        r#"[workspace]
name = "process-install"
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
manifest = "tool.toml"
"#,
    );
    write(
        &ws.join("tool.toml"),
        "[install]\ncommand = [\"/bin/sh\", \"-c\", \"mkdir -p \\\"$POLYORCH_INSTALL_PREFIX\\\" && printf script > \\\"$POLYORCH_INSTALL_PREFIX/script.txt\\\"\"]\noutputs = [\"dist/install/process/\"]\n",
    );
    fs::create_dir_all(ws.join("dist/install/process")).unwrap();
    fs::write(ws.join("dist/install/process/user.txt"), "user").unwrap();
    let (code, stdout, stderr) = run_text(
        &ws,
        &[
            "install",
            "target:tool",
            "--prefix",
            "dist/install/process",
            "--replace",
            "--json",
        ],
    );
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    assert_eq!(
        fs::read_to_string(ws.join("dist/install/process/script.txt")).unwrap(),
        "script"
    );
    assert!(ws.join("dist/install/process/user.txt").is_file());
    assert!(ledger_files(&ws).is_empty());
    // Even without --replace, a process install stays outside the managed lifecycle.
    let (code, stdout, stderr) = run_text(
        &ws,
        &[
            "install",
            "target:tool",
            "--prefix",
            "dist/install/process",
            "--json",
        ],
    );
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    assert!(ws.join("dist/install/process/user.txt").is_file());
    assert!(ledger_files(&ws).is_empty());
    let _ = fs::remove_dir_all(&ws);
}

#[cfg(target_os = "linux")]
mod pty {
    use super::*;
    use std::os::fd::{AsRawFd, FromRawFd, RawFd};
    use std::os::unix::process::CommandExt;

    pub(super) struct Pty {
        child: Option<std::process::Child>,
        master: Option<std::fs::File>,
        state: Arc<(Mutex<Vec<u8>>, Condvar)>,
        done: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
        reader: Option<std::thread::JoinHandle<()>>,
    }

    impl Pty {
        pub(super) fn spawn(ws: &Path, args: &[&str]) -> Self {
            let mut master_fd: RawFd = 0;
            let mut slave_fd: RawFd = 0;
            let rc = unsafe {
                libc::openpty(
                    &mut master_fd,
                    &mut slave_fd,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            assert_eq!(rc, 0, "openpty failed");
            let master = unsafe { std::fs::File::from_raw_fd(master_fd) };
            let slave = unsafe { std::fs::File::from_raw_fd(slave_fd) };
            let winsize = libc::winsize {
                ws_row: 30,
                ws_col: 100,
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            unsafe {
                libc::ioctl(slave.as_raw_fd(), libc::TIOCSWINSZ as _, &winsize);
            }
            let stdin_s = slave.try_clone().unwrap();
            let stdout_s = slave.try_clone().unwrap();
            let stderr_s = slave.try_clone().unwrap();
            let mut cmd = Command::new(binary());
            cmd.args(args)
                .current_dir(ws)
                .env_remove("CI")
                .env("TERM", "xterm")
                .stdin(Stdio::from(stdin_s))
                .stdout(Stdio::from(stdout_s))
                .stderr(Stdio::from(stderr_s));
            unsafe {
                cmd.pre_exec(|| {
                    if libc::setsid() < 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    if libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
            let child = cmd.spawn().expect("spawn PTY child");
            let state = Arc::new((Mutex::new(Vec::<u8>::new()), Condvar::new()));
            let done = Arc::new(AtomicBool::new(false));
            let stop = Arc::new(AtomicBool::new(false));
            let reader_file = master.try_clone().unwrap();
            let reader_state = Arc::clone(&state);
            let reader_done = Arc::clone(&done);
            let reader_stop = Arc::clone(&stop);
            let reader = std::thread::spawn(move || {
                let mut file = reader_file;
                let mut chunk = [0u8; 4096];
                loop {
                    if reader_stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let mut pfd = libc::pollfd {
                        fd: file.as_raw_fd(),
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    let rc = unsafe { libc::poll(&mut pfd, 1, 50) };
                    if rc < 0 {
                        if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted
                        {
                            continue;
                        }
                        break;
                    }
                    if rc == 0 {
                        continue;
                    }
                    match file.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            let mut guard = reader_state.0.lock().unwrap();
                            guard.extend_from_slice(&chunk[..n]);
                            reader_state.1.notify_all();
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
                reader_done.store(true, Ordering::SeqCst);
                let _guard = reader_state.0.lock().unwrap();
                reader_state.1.notify_all();
            });
            Self {
                child: Some(child),
                master: Some(master),
                state,
                done,
                stop,
                reader: Some(reader),
            }
        }

        pub(super) fn snapshot(&self) -> String {
            let guard = self.state.0.lock().unwrap();
            String::from_utf8_lossy(&guard).into_owned()
        }

        pub(super) fn wait_for(&self, needle: &str, timeout: Duration) -> bool {
            self.wait_for_count(needle, 1, timeout)
        }

        pub(super) fn wait_for_count(&self, needle: &str, count: usize, timeout: Duration) -> bool {
            let deadline = Instant::now() + timeout;
            let mut guard = self.state.0.lock().unwrap();
            loop {
                if String::from_utf8_lossy(&guard).matches(needle).count() >= count {
                    return true;
                }
                let now = Instant::now();
                if now >= deadline {
                    return false;
                }
                let remaining = (deadline - now).min(Duration::from_millis(50));
                let (next, _) = self.state.1.wait_timeout(guard, remaining).unwrap();
                guard = next;
            }
        }

        pub(super) fn send(&mut self, text: &str) {
            let master = self.master.as_mut().expect("master open");
            master.write_all(text.as_bytes()).unwrap();
            master.flush().unwrap();
        }

        pub(super) fn wait_exit(&mut self, timeout: Duration) -> (i32, String) {
            let started = Instant::now();
            let mut status = None;
            while started.elapsed() < timeout {
                if let Some(child) = self.child.as_mut() {
                    if let Some(found) = child.try_wait().unwrap() {
                        status = Some(found);
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            if status.is_none() {
                let snapshot = self.snapshot();
                self.terminate();
                panic!("timed out waiting for PTY child; output:\n{snapshot}");
            }
            self.child.take();
            let deadline = Instant::now() + Duration::from_secs(2);
            while !self.done.load(Ordering::SeqCst) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if !self.done.load(Ordering::SeqCst) {
                self.stop.store(true, Ordering::SeqCst);
            }
            (status.unwrap().code().unwrap_or(-1), self.snapshot())
        }

        fn terminate(&mut self) {
            if let Some(mut child) = self.child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            self.stop.store(true, Ordering::SeqCst);
        }
    }

    impl Drop for Pty {
        fn drop(&mut self) {
            self.terminate();
            self.master.take();
            if let Some(reader) = self.reader.take() {
                let _ = reader.join();
            }
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn cli_interactive_confirmation_accept_cancel_enter_and_ctrl_c() {
    use pty::Pty;
    let ws = bundle_workspace(
        "cli-confirm",
        "polyorch.fs.mkdir('pkg-one', { recursive: true }); polyorch.fs.writeFile('pkg-one/a.txt', 'a');\n",
    );
    let foreign = ws.join("dist/install/foreign");
    fs::create_dir_all(&foreign).unwrap();
    fs::write(foreign.join("user.txt"), "user").unwrap();

    // Cancel with N leaves destination unchanged and exits non-zero.
    let mut session = Pty::spawn(
        &ws,
        &["install", "bundle:b", "--prefix", "dist/install/foreign"],
    );
    assert!(
        session.wait_for("requires replacement", Duration::from_secs(10)),
        "prompt missing:\n{}",
        session.snapshot()
    );
    session.send("n\n");
    let (code, output) = session.wait_exit(Duration::from_secs(10));
    assert_ne!(code, 0, "{output}");
    assert!(output.contains("not confirmed"), "{output}");
    assert_eq!(
        fs::read_to_string(foreign.join("user.txt")).unwrap(),
        "user"
    );

    // Enter defaults to No.
    let mut session = Pty::spawn(
        &ws,
        &["install", "bundle:b", "--prefix", "dist/install/foreign"],
    );
    assert!(session.wait_for("requires replacement", Duration::from_secs(10)));
    session.send("\n");
    let (code, output) = session.wait_exit(Duration::from_secs(10));
    assert_ne!(code, 0, "{output}");
    assert_eq!(
        fs::read_to_string(foreign.join("user.txt")).unwrap(),
        "user"
    );

    // Ctrl-C cancels promptly without hanging.
    let mut session = Pty::spawn(
        &ws,
        &["install", "bundle:b", "--prefix", "dist/install/foreign"],
    );
    assert!(session.wait_for("requires replacement", Duration::from_secs(10)));
    session.send("\x03");
    let (code, output) = session.wait_exit(Duration::from_secs(10));
    assert_ne!(code, 0, "{output}");
    assert_eq!(
        fs::read_to_string(foreign.join("user.txt")).unwrap(),
        "user"
    );

    // Explicit yes replaces.
    let mut session = Pty::spawn(
        &ws,
        &["install", "bundle:b", "--prefix", "dist/install/foreign"],
    );
    assert!(session.wait_for("requires replacement", Duration::from_secs(10)));
    session.send("yes\n");
    let (code, output) = session.wait_exit(Duration::from_secs(15));
    assert_eq!(code, 0, "{output}");
    assert!(foreign.join("a.txt").is_file());
    assert!(!foreign.join("user.txt").exists());
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn fs_copy_and_link_replace_flag_remains_supported() {
    let ws = temp_ws("fs-replace");
    fs::write(ws.join("polyorch.toml"), "[workspace]\nname = \"fs-replace\"\nschema = 1\npolyorch = \">=0.1,<0.2\"\n\n[defaults]\nenv = \"system\"\nexec = \"host\"\n\n[env.system]\nprovider = \"system\"\n\n[exec.host]\nprovider = \"host\"\n").unwrap();
    fs::write(ws.join("src.txt"), "new").unwrap();
    fs::write(ws.join("dst.txt"), "old").unwrap();
    let (code, stdout, stderr) = run_text(
        &ws,
        &[
            "fs",
            "copy",
            "--from",
            "src.txt",
            "--to",
            "dst.txt",
            "--replace",
            "--json",
        ],
    );
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    assert_eq!(fs::read_to_string(ws.join("dst.txt")).unwrap(), "new");
    let (code, stdout, stderr) = run_text(
        &ws,
        &[
            "fs",
            "link",
            "--mode",
            "symlink",
            "--from",
            "src.txt",
            "--to",
            "dst.txt",
            "--replace",
            "--json",
        ],
    );
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    assert!(fs::symlink_metadata(ws.join("dst.txt"))
        .unwrap()
        .file_type()
        .is_symlink());
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn dependencies_example_install_default_prefix_and_explicit_prefix_plans() {
    let ws = temp_ws("dependencies-example");
    copy_dir(&repo().join("examples/dependencies"), &ws);
    fs::remove_dir_all(ws.join(".polyorch")).ok();
    fs::remove_dir_all(ws.join(".pixi")).ok();
    for target in ["vcpkg_smoke", "conan_smoke"] {
        let (code, stdout, stderr) =
            run_text(&ws, &["describe", &format!("target:{target}"), "--json"]);
        assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
        let doc: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(doc["data"]["env"], "pixi", "default env for {target}");
        let install = doc["data"]["actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == "install")
            .unwrap();
        assert_eq!(install["enabled"], true, "{target}: {install}");
        assert!(
            install.get("reason").is_none_or(Value::is_null),
            "{target}: {install}"
        );

        let prefix = format!("dist/install/{target}");
        let (code, stdout, stderr) = run_text(
            &ws,
            &["plan", &format!("target:{target}#install"), "--json"],
        );
        assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
        let doc: Value = serde_json::from_str(&stdout).unwrap();
        let install = doc["data"]["actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == format!("target:{target}#install"))
            .unwrap();
        assert_eq!(install["outputs"], serde_json::json!([prefix]));

        let (code, stdout, stderr) = run_text(
            &ws,
            &[
                "plan",
                &format!("target:{target}#install"),
                "--prefix",
                &prefix,
                "--json",
            ],
        );
        assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
        let doc: Value = serde_json::from_str(&stdout).unwrap();
        let install = doc["data"]["actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == format!("target:{target}#install"))
            .unwrap();
        assert_eq!(install["outputs"], serde_json::json!([prefix]));

        let explicit = format!("dist/install/override-{target}");
        let (code, stdout, stderr) = run_text(
            &ws,
            &[
                "plan",
                &format!("target:{target}#install"),
                "--prefix",
                &explicit,
                "--json",
            ],
        );
        assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
        let doc: Value = serde_json::from_str(&stdout).unwrap();
        let install = doc["data"]["actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == format!("target:{target}#install"))
            .unwrap();
        assert_eq!(install["outputs"], serde_json::json!([explicit]));

        let (code, stdout, stderr) = run_text(
            &ws,
            &["clean", &format!("target:{target}"), "--locked", "--json"],
        );
        assert_eq!(code, 0, "locked clean stdout={stdout} stderr={stderr}");
    }
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn tutorial_cpp_default_install_repeats_and_clean_preserves_prefix() {
    let ws = temp_ws("tutorial-cpp-repeat");
    copy_dir(&repo().join("examples/tutorial"), &ws);
    fs::remove_dir_all(ws.join(".polyorch")).ok();
    fs::remove_dir_all(ws.join(".pixi")).ok();
    fs::remove_dir_all(ws.join("dist")).ok();
    for _ in 0..2 {
        let (code, stdout, stderr) = run_text(&ws, &["install", "target:cpp", "--json"]);
        assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
        assert!(ws.join("dist/install/cpp").is_dir());
    }
    let (code, stdout, stderr) = run_text(
        &ws,
        &[
            "clean",
            "target:cpp",
            "--prefix",
            "dist/install/cpp",
            "--json",
        ],
    );
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    assert!(ws.join("dist/install/cpp").is_dir());
    let _ = fs::remove_dir_all(&ws);
}
