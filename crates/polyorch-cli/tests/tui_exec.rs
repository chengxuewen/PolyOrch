//! TUI execution gating and PTY integration: disabled piped execution, real
//! child execution, signal cleanup, streaming logs, and secret redaction.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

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

fn write_workspace(ws: &Path) {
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

[tasks.fail]
kind = "exec"
command = ["/bin/sh", "-c", "echo bad >&2; exit 7"]
outputs = ["fail.txt"]
env_binding = "dev"
exec_binding = "host"

[tasks.noisy]
kind = "exec"
command = ["/bin/sh", "-c", "i=0; while [ $i -lt 4000 ]; do echo noisy-line-$i >&2; i=$((i+1)); done; printf done > noisy.txt"]
outputs = ["noisy.txt"]
env_binding = "dev"
exec_binding = "host"

[tasks.sleepy]
kind = "exec"
command = ["/bin/sh", "-c", "echo $$ > sleepy.pid; exec sleep 30"]
outputs = ["sleepy.pid"]
env_binding = "dev"
exec_binding = "host"

[tasks.secret]
kind = "exec"
command = ["/bin/sh", "-c", "echo $SECRET_VAL; printf secret > secret.txt"]
secrets = ["SECRET_VAL"]
outputs = ["secret.txt"]
env_binding = "dev"
exec_binding = "host"

[tasks.crash]
kind = "exec"
command = ["/bin/sh", "-c", "echo $$ > crash.pid; kill -9 $PPID; exec sleep 30"]
outputs = ["crash.pid"]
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

#[cfg(target_os = "linux")]
mod pty {
    use super::*;
    use std::fs::File;
    use std::io::Read;
    use std::os::fd::{AsRawFd, FromRawFd, RawFd};
    use std::os::unix::process::CommandExt;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread::JoinHandle;
    use std::time::Instant;

    struct PtySession {
        pid: u32,
        child: Option<std::process::Child>,
        master: Option<File>,
        state: Arc<(Mutex<Vec<u8>>, Condvar)>,
        done: Arc<AtomicBool>,
        reader: Option<JoinHandle<()>>,
    }

    unsafe fn set_cloexec(fd: RawFd) {
        let flags = libc::fcntl(fd, libc::F_GETFD);
        if flags >= 0 {
            libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
        }
    }

    unsafe fn configure_slave(fd: RawFd) {
        let mut term: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(fd, &mut term) == 0 {
            term.c_lflag &= !libc::ECHO;
            term.c_oflag &= !libc::ONLCR;
            libc::tcsetattr(fd, libc::TCSANOW, &term);
        }
    }

    fn spawn_tui(ws: &Path, args: &[&str], envs: &[(&str, &str)]) -> PtySession {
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
        unsafe {
            set_cloexec(master_fd);
            set_cloexec(slave_fd);
            configure_slave(slave_fd);
        }
        let master = unsafe { File::from_raw_fd(master_fd) };
        let slave = unsafe { File::from_raw_fd(slave_fd) };
        let stdin_s = slave.try_clone().unwrap();
        let stdout_s = slave.try_clone().unwrap();
        let stderr_s = slave.try_clone().unwrap();
        drop(slave);

        let mut cmd = Command::new(env!("CARGO_BIN_EXE_polyorch"));
        cmd.args(args)
            .current_dir(ws)
            .env_remove("CI")
            .env_remove("POLYORCH_DEV_SOURCE");
        for (key, value) in envs {
            cmd.env(key, value);
        }
        if !envs.iter().any(|(key, _)| *key == "TERM") {
            cmd.env("TERM", "xterm");
        }
        cmd.stdin(Stdio::from(stdin_s))
            .stdout(Stdio::from(stdout_s))
            .stderr(Stdio::from(stderr_s));
        cmd.process_group(0);
        let child = cmd.spawn().expect("spawn TUI");
        drop(cmd);
        let pid = child.id();
        let reader_file = master.try_clone().unwrap();
        let state = Arc::new((Mutex::new(Vec::<u8>::new()), Condvar::new()));
        let done = Arc::new(AtomicBool::new(false));
        let reader_state = Arc::clone(&state);
        let reader_done = Arc::clone(&done);
        let deadline = Instant::now() + Duration::from_secs(25);
        let reader = std::thread::spawn(move || {
            let mut file = reader_file;
            let mut chunk = [0u8; 4096];
            loop {
                if Instant::now() >= deadline {
                    break;
                }
                let mut pfd = libc::pollfd {
                    fd: file.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                let rc = unsafe { libc::poll(&mut pfd, 1, 50) };
                if rc < 0 {
                    if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                        continue;
                    }
                    break;
                }
                if rc == 0 {
                    continue;
                }
                if pfd.revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR | libc::POLLNVAL)
                    != 0
                {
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
            }
            reader_done.store(true, Ordering::SeqCst);
            let _guard = reader_state.0.lock().unwrap();
            reader_state.1.notify_all();
        });
        PtySession {
            pid,
            child: Some(child),
            master: Some(master),
            state,
            done,
            reader: Some(reader),
        }
    }

    impl PtySession {
        fn snapshot(&self) -> String {
            let guard = self.state.0.lock().unwrap();
            String::from_utf8_lossy(&guard).into_owned()
        }

        fn wait_for(&self, needle: &str, timeout: Duration) -> bool {
            let deadline = Instant::now() + timeout;
            let mut guard = self.state.0.lock().unwrap();
            loop {
                if String::from_utf8_lossy(&guard).contains(needle) {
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

        fn expect_for(&self, needle: &str, timeout: Duration) {
            if !self.wait_for(needle, timeout) {
                panic!(
                    "timed out waiting for {needle:?}; output:\n{}",
                    self.snapshot()
                );
            }
        }

        fn send(&mut self, text: &str) {
            let master = self.master.as_mut().expect("master open");
            master.write_all(text.as_bytes()).unwrap();
            master.flush().unwrap();
        }

        fn wait_exit(&mut self, timeout: Duration) -> std::process::ExitStatus {
            let started = Instant::now();
            let mut status = None;
            while started.elapsed() < timeout {
                let found = if let Some(child) = self.child.as_mut() {
                    child.try_wait().unwrap()
                } else {
                    None
                };
                if let Some(found) = found {
                    status = Some(found);
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            if status.is_none() {
                let snapshot = self.snapshot();
                self.terminate();
                panic!("timed out waiting for TUI exit; output:\n{snapshot}");
            }
            self.child.take();
            let deadline = Instant::now() + Duration::from_secs(2);
            while !self.done.load(Ordering::SeqCst) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            status.unwrap()
        }

        fn terminate(&mut self) {
            unsafe {
                libc::kill(-(self.pid as i32), libc::SIGKILL);
            }
            if let Some(mut child) = self.child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    impl Drop for PtySession {
        fn drop(&mut self) {
            self.terminate();
            self.master.take();
            if let Some(reader) = self.reader.take() {
                let _ = reader.join();
            }
        }
    }

    fn wait_for_file(path: &Path, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if path.is_file() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    fn wait_pid_gone(pid: i32, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            let rc = unsafe { libc::kill(pid, 0) };
            if rc != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    fn pty_workspace(tag: &str) -> PathBuf {
        let ws = temp_ws(tag);
        write_workspace(&ws);
        ws
    }

    #[test]
    fn tty_success_executes_and_streams_contract_events() {
        let ws = pty_workspace("success");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_for("execution: enabled", Duration::from_secs(5));
        session.send("run task:hello\nquit\n");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "output:\n{}", session.snapshot());
        let out = session.snapshot();
        for expected in [
            "execution: enabled",
            "run start command=run",
            "task hello start",
            "task hello success exit=0 duration=",
            "run success exitCode=0 tasks=1",
            "runDir=",
            "provenance=",
            "bye",
        ] {
            assert!(out.contains(expected), "missing {expected:?} in:\n{out}");
        }
        assert_eq!(fs::read_to_string(ws.join("hello.txt")).unwrap(), "hi");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_failure_keeps_tui_usable_and_quit_exits_zero() {
        let ws = pty_workspace("failure");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_for("execution: enabled", Duration::from_secs(5));
        session.send("run task:fail\nlist\nquit\n");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "output:\n{}", session.snapshot());
        let out = session.snapshot();
        for expected in [
            "task fail start",
            "task fail failed exit=1",
            "run failed exitCode=1",
            "diagnostic",
            "targets (0): -",
            "bye",
        ] {
            assert!(out.contains(expected), "missing {expected:?} in:\n{out}");
        }
        assert!(
            !out.contains("topsecret123"),
            "unexpected secret marker:\n{out}"
        );
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_large_task_log_streams_without_deadlock() {
        let ws = pty_workspace("noisy");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_for("execution: enabled", Duration::from_secs(5));
        session.send("run task:noisy\nquit\n");
        let status = session.wait_exit(Duration::from_secs(15));
        assert_eq!(status.code(), Some(0), "output:\n{}", session.snapshot());
        let out = session.snapshot();
        assert!(
            out.matches("log noisy stderr:").count() > 100,
            "expected streamed log lines, got:\n{out}"
        );
        assert!(out.contains("run success exitCode=0 tasks=1"), "{out}");
        assert_eq!(fs::read_to_string(ws.join("noisy.txt")).unwrap(), "done");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_gating_matrix_disables_without_writes_and_stays_usable() {
        for (tag, args, envs, reason) in [
            ("dryrun", vec!["--dry-run", "tui"], vec![], "dry-run"),
            ("ci", vec!["tui"], vec![("CI", "1")], "CI"),
            (
                "term",
                vec!["tui"],
                vec![("TERM", "dumb")],
                "TERM unavailable or dumb",
            ),
        ] {
            let ws = pty_workspace(&format!("gate-{tag}"));
            let mut session = spawn_tui(&ws, &args, &envs);
            session.expect_for(
                &format!("execution: disabled ({reason})"),
                Duration::from_secs(5),
            );
            session.send("run task:hello\nschema\nquit\n");
            let status = session.wait_exit(Duration::from_secs(10));
            assert_eq!(status.code(), Some(0), "output:\n{}", session.snapshot());
            let out = session.snapshot();
            let expected_error = format!("error run: execution disabled ({reason})");
            assert!(out.contains(&expected_error), "{out}");
            assert!(out.contains("schema config=1"), "{out}");
            assert!(out.contains("bye"), "{out}");
            assert!(!ws.join("hello.txt").exists());
            assert!(!ws.join("polyorch.lock").exists());
            assert!(!ws.join(".polyorch").exists());
            let _ = fs::remove_dir_all(&ws);
        }
    }

    #[test]
    fn tty_secret_output_stays_redacted() {
        let ws = pty_workspace("secret");
        let mut session = spawn_tui(&ws, &["tui"], &[("SECRET_VAL", "topsecret123")]);
        session.expect_for("execution: enabled", Duration::from_secs(5));
        session.send("run task:secret\nquit\n");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "output:\n{}", session.snapshot());
        let out = session.snapshot();
        assert!(out.contains("<redacted:SECRET_VAL>"), "{out}");
        assert!(!out.contains("topsecret123"), "secret leaked:\n{out}");
        assert!(out.contains("task secret success exit=0"), "{out}");
        assert_eq!(fs::read_to_string(ws.join("secret.txt")).unwrap(), "secret");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_child_crash_falls_back_and_stays_usable() {
        let ws = pty_workspace("crash");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_for("execution: enabled", Duration::from_secs(5));
        session.send("run task:crash\nlist\nquit\n");
        let status = session.wait_exit(Duration::from_secs(15));
        assert_eq!(status.code(), Some(0), "output:\n{}", session.snapshot());
        let out = session.snapshot();
        assert!(
            out.contains("error run: child exited with signal 9 without runFinished"),
            "{out}"
        );
        assert!(out.contains("targets (0): -"), "{out}");
        assert!(out.contains("bye"), "{out}");
        if let Ok(pid_text) = fs::read_to_string(ws.join("crash.pid")) {
            if let Ok(pid) = pid_text.trim().parse::<i32>() {
                assert!(
                    wait_pid_gone(pid, Duration::from_secs(3)),
                    "crash task pid {pid} still alive"
                );
            }
        }
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_ctrl_c_cancels_reaps_and_stays_usable() {
        let ws = pty_workspace("sigint");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_for("execution: enabled", Duration::from_secs(5));
        session.send("run task:sleepy\n");
        session.expect_for("task sleepy start", Duration::from_secs(10));
        assert!(
            wait_for_file(&ws.join("sleepy.pid"), Duration::from_secs(5)),
            "sleepy.pid missing; output:\n{}",
            session.snapshot()
        );
        let task_pid: i32 = fs::read_to_string(ws.join("sleepy.pid"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let rc = unsafe { libc::kill(-(session.pid as i32), libc::SIGINT) };
        assert_eq!(
            rc,
            0,
            "kill SIGINT failed: {}",
            std::io::Error::last_os_error()
        );
        session.expect_for("task sleepy cancelled exit=1", Duration::from_secs(10));
        session.expect_for("run cancelled exitCode=1", Duration::from_secs(10));
        assert!(!ws.join("sleepy.txt").exists());
        assert!(
            wait_pid_gone(task_pid, Duration::from_secs(3)),
            "task pid {task_pid} still alive"
        );
        session.send("list\nquit\n");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "output:\n{}", session.snapshot());
        let out = session.snapshot();
        assert!(out.contains("targets (0): -"), "{out}");
        assert!(out.contains("bye"), "{out}");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_directed_sigterm_cancels_reaps_and_stays_usable() {
        let ws = pty_workspace("sigterm");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_for("execution: enabled", Duration::from_secs(5));
        session.send("run task:sleepy\n");
        session.expect_for("task sleepy start", Duration::from_secs(10));
        assert!(
            wait_for_file(&ws.join("sleepy.pid"), Duration::from_secs(5)),
            "sleepy.pid missing; output:\n{}",
            session.snapshot()
        );
        let task_pid: i32 = fs::read_to_string(ws.join("sleepy.pid"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let rc = unsafe { libc::kill(session.pid as i32, libc::SIGTERM) };
        assert_eq!(
            rc,
            0,
            "kill SIGTERM failed: {}",
            std::io::Error::last_os_error()
        );
        session.expect_for("task sleepy cancelled exit=1", Duration::from_secs(10));
        session.expect_for("run cancelled exitCode=1", Duration::from_secs(10));
        assert!(!ws.join("sleepy.txt").exists());
        assert!(
            wait_pid_gone(task_pid, Duration::from_secs(3)),
            "task pid {task_pid} still alive"
        );
        session.send("list\nquit\n");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "output:\n{}", session.snapshot());
        let out = session.snapshot();
        assert!(out.contains("targets (0): -"), "{out}");
        assert!(out.contains("bye"), "{out}");
        let _ = fs::remove_dir_all(&ws);
    }
}
