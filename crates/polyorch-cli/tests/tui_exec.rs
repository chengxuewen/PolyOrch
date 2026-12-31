//! TUI execution gating and PTY integration: disabled piped execution, real
//! child execution, signal cleanup, streaming logs, and secret redaction.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

static PTY_SERIAL_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
thread_local! {
    static PTY_SERIAL_GUARD: std::cell::RefCell<Option<std::sync::MutexGuard<'static, ()>>> =
        const { std::cell::RefCell::new(None) };
}

fn pty_serial_guard() {
    PTY_SERIAL_GUARD.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            *slot = Some(
                PTY_SERIAL_LOCK
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
            );
        }
    });
}

fn temp_ws(tag: &str) -> PathBuf {
    pty_serial_guard();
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
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::process::CommandExt;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread::JoinHandle;
    use std::time::Instant;

    #[derive(Clone)]
    struct Screen {
        rows: usize,
        cols: usize,
        cells: Vec<Vec<char>>,
        row: usize,
        col: usize,
    }

    impl Screen {
        fn new(rows: usize, cols: usize) -> Self {
            Self {
                rows,
                cols,
                cells: vec![vec![' '; cols]; rows],
                row: 0,
                col: 0,
            }
        }

        fn put(&mut self, ch: char) {
            if self.rows == 0 || self.cols == 0 {
                return;
            }
            if self.row >= self.rows || self.col >= self.cols {
                return;
            }
            self.cells[self.row][self.col] = ch;
            self.col += 1;
        }

        fn newline(&mut self) {
            if self.rows == 0 {
                return;
            }
            self.col = 0;
            if self.row + 1 < self.rows {
                self.row += 1;
            } else {
                self.cells.remove(0);
                self.cells.push(vec![' '; self.cols]);
            }
        }

        #[allow(clippy::collapsible_match)]
        fn csi(&mut self, final_ch: char, nums: &[usize]) {
            let n0 = nums.first().copied().unwrap_or(0);
            let count = if n0 == 0 { 1 } else { n0 };
            match final_ch {
                'H' | 'f' => {
                    let row = if n0 == 0 { 1 } else { n0 };
                    let col = nums.get(1).copied().unwrap_or(0);
                    let col = if col == 0 { 1 } else { col };
                    self.row = (row - 1).min(self.rows.saturating_sub(1));
                    self.col = (col - 1).min(self.cols.saturating_sub(1));
                }
                'A' => self.row = self.row.saturating_sub(count),
                'B' => self.row = (self.row + count).min(self.rows.saturating_sub(1)),
                'C' => self.col = (self.col + count).min(self.cols.saturating_sub(1)),
                'D' => self.col = self.col.saturating_sub(count),
                'G' => self.col = (count - 1).min(self.cols.saturating_sub(1)),
                'd' => self.row = (count - 1).min(self.rows.saturating_sub(1)),
                'J' => match n0 {
                    2 | 3 => {
                        for row in &mut self.cells {
                            for cell in row.iter_mut() {
                                *cell = ' ';
                            }
                        }
                    }
                    0 => {
                        let row = self.row.min(self.rows.saturating_sub(1));
                        let col = self.col.min(self.cols.saturating_sub(1));
                        if row < self.rows {
                            for cell in self.cells[row].iter_mut().skip(col) {
                                *cell = ' ';
                            }
                            for r in self.cells.iter_mut().skip(row + 1) {
                                for cell in r.iter_mut() {
                                    *cell = ' ';
                                }
                            }
                        }
                    }
                    1 => {
                        if self.row < self.rows {
                            for r in 0..self.row {
                                for cell in self.cells[r].iter_mut() {
                                    *cell = ' ';
                                }
                            }
                            for cell in self.cells[self.row]
                                .iter_mut()
                                .take(self.col.min(self.cols))
                            {
                                *cell = ' ';
                            }
                        }
                    }
                    _ => {}
                },
                'K' => {
                    if self.row < self.rows {
                        let col = self.col.min(self.cols);
                        match n0 {
                            2 => {
                                for cell in self.cells[self.row].iter_mut() {
                                    *cell = ' ';
                                }
                            }
                            0 => {
                                for cell in self.cells[self.row].iter_mut().skip(col) {
                                    *cell = ' ';
                                }
                            }
                            1 => {
                                for cell in self.cells[self.row].iter_mut().take(col) {
                                    *cell = ' ';
                                }
                            }
                            _ => {}
                        }
                    }
                }
                'X' => {
                    if self.row < self.rows {
                        let col = self.col.min(self.cols);
                        for cell in self.cells[self.row].iter_mut().skip(col).take(count) {
                            *cell = ' ';
                        }
                    }
                }
                _ => {}
            }
        }

        fn feed(&mut self, bytes: &[u8]) {
            let text = String::from_utf8_lossy(bytes);
            let chars: Vec<char> = text.chars().collect();
            let mut i = 0;
            while i < chars.len() {
                let ch = chars[i];
                if ch == '\x1b' {
                    if i + 1 >= chars.len() {
                        break;
                    }
                    match chars[i + 1] {
                        '[' => {
                            let mut j = i + 2;
                            let mut params = String::new();
                            while j < chars.len() && !('\u{40}'..='\u{7e}').contains(&chars[j]) {
                                params.push(chars[j]);
                                j += 1;
                            }
                            if j >= chars.len() {
                                break;
                            }
                            let final_ch = chars[j];
                            let private = params.starts_with('?')
                                || params.starts_with('>')
                                || params.starts_with('!');
                            let clean = if private {
                                &params[1..]
                            } else {
                                params.as_str()
                            };
                            let nums: Vec<usize> = clean
                                .split(';')
                                .map(|part| part.parse::<usize>().unwrap_or(0))
                                .collect();
                            if !private {
                                self.csi(final_ch, &nums);
                            }
                            i = j + 1;
                        }
                        ']' => {
                            let mut j = i + 2;
                            while j < chars.len() {
                                if chars[j] == '\x07' {
                                    j += 1;
                                    break;
                                }
                                if chars[j] == '\x1b' && j + 1 < chars.len() && chars[j + 1] == '\\'
                                {
                                    j += 2;
                                    break;
                                }
                                j += 1;
                            }
                            i = j;
                        }
                        _ => i += 2,
                    }
                } else {
                    match ch {
                        '\r' => self.col = 0,
                        '\n' => self.newline(),
                        '\x08' => self.col = self.col.saturating_sub(1),
                        c if (c as u32) >= 0x20 && c != '\x7f' => self.put(c),
                        _ => {}
                    }
                    i += 1;
                }
            }
        }

        fn text(&self) -> String {
            self.cells
                .iter()
                .map(|row| row.iter().collect::<String>().trim_end().to_string())
                .collect::<Vec<_>>()
                .join("\n")
        }
    }

    struct PtySession {
        pid: u32,
        child: Option<std::process::Child>,
        master: Option<File>,
        state: Arc<(Mutex<Vec<u8>>, Condvar)>,
        done: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
        reader: Option<JoinHandle<()>>,
        slave: Option<File>,
        baseline: libc::termios,
        last_termios: Option<libc::termios>,
        size: std::cell::Cell<(u16, u16)>,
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
        let winsize = libc::winsize {
            ws_row: 30,
            ws_col: 100,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        libc::ioctl(fd, libc::TIOCSWINSZ as _, &winsize);
    }

    fn spawn_tui(ws: &Path, args: &[&str], envs: &[(&str, &str)]) -> PtySession {
        spawn_program(Path::new(env!("CARGO_BIN_EXE_polyorch")), ws, args, envs)
    }

    fn spawn_program(
        program: &Path,
        ws: &Path,
        args: &[&str],
        envs: &[(&str, &str)],
    ) -> PtySession {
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
        let mut winsize: libc::winsize = unsafe { std::mem::zeroed() };
        let winsize_ok = unsafe {
            libc::ioctl(master.as_raw_fd(), libc::TIOCGWINSZ as _, &mut winsize) == 0
                && winsize.ws_row == 30
                && winsize.ws_col == 100
        };
        assert!(winsize_ok, "PTY winsize not 100x30");
        let mut baseline: libc::termios = unsafe { std::mem::zeroed() };
        let baseline_ok = unsafe { libc::tcgetattr(slave.as_raw_fd(), &mut baseline) } == 0;
        assert!(baseline_ok, "tcgetattr failed on PTY slave");
        let stdin_s = slave.try_clone().unwrap();
        let stdout_s = slave.try_clone().unwrap();
        let stderr_s = slave.try_clone().unwrap();

        let mut cmd = Command::new(program);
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
        let child = cmd.spawn().expect("spawn TUI");
        drop(cmd);
        let pid = child.id();
        let pgrp_deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let mut fg: libc::pid_t = 0;
            let rc = unsafe { libc::ioctl(master.as_raw_fd(), libc::TIOCGPGRP as _, &mut fg) };
            if rc == 0 && fg == pid as i32 {
                break;
            }
            if Instant::now() >= pgrp_deadline {
                panic!("controlling TTY pgrp mismatch: expected {pid}, got {fg} (rc={rc})");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let reader_file = master.try_clone().unwrap();
        let state = Arc::new((Mutex::new(Vec::<u8>::new()), Condvar::new()));
        let done = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let reader_state = Arc::clone(&state);
        let reader_done = Arc::clone(&done);
        let reader_stop = Arc::clone(&stop);
        let deadline = Instant::now() + Duration::from_secs(25);
        let reader = std::thread::spawn(move || {
            let mut file = reader_file;
            let mut chunk = [0u8; 4096];
            loop {
                if Instant::now() >= deadline || reader_stop.load(Ordering::SeqCst) {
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
            stop,
            reader: Some(reader),
            slave: Some(slave),
            baseline,
            last_termios: None,
            size: std::cell::Cell::new((100, 30)),
        }
    }

    impl PtySession {
        fn snapshot(&self) -> String {
            let guard = self.state.0.lock().unwrap();
            String::from_utf8_lossy(&guard).into_owned()
        }

        fn screen(&self) -> String {
            let bytes = {
                let guard = self.state.0.lock().unwrap();
                guard.clone()
            };
            let (cols, rows) = self.size.get();
            let mut screen = Screen::new(rows as usize, cols as usize);
            screen.feed(&bytes);
            screen.text()
        }

        fn wait_screen_for(&self, needle: &str, timeout: Duration) -> bool {
            let deadline = Instant::now() + timeout;
            loop {
                if self.screen().contains(needle) {
                    return true;
                }
                if Instant::now() >= deadline {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        fn expect_screen_for(&self, needle: &str, timeout: Duration) {
            if !self.wait_screen_for(needle, timeout) {
                panic!(
                    "timed out waiting for screen token {needle:?}; screen:\n{}\nraw:\n{}",
                    self.screen(),
                    self.snapshot()
                );
            }
        }

        fn wait_screen_not_for(&self, needle: &str, timeout: Duration) -> bool {
            let deadline = Instant::now() + timeout;
            loop {
                if !self.screen().contains(needle) {
                    return true;
                }
                if Instant::now() >= deadline {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        fn expect_screen_not_for(&self, needle: &str, timeout: Duration) {
            if !self.wait_screen_not_for(needle, timeout) {
                panic!(
                    "screen still contains {needle:?}; screen:\n{}",
                    self.screen()
                );
            }
        }

        fn resize(&self, cols: u16, rows: u16) {
            let winsize = libc::winsize {
                ws_row: rows,
                ws_col: cols,
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            let master = self.master.as_ref().expect("master open");
            let rc = unsafe { libc::ioctl(master.as_raw_fd(), libc::TIOCSWINSZ as _, &winsize) };
            assert_eq!(rc, 0, "TIOCSWINSZ failed");
            self.size.set((cols, rows));
            let rc = unsafe { libc::kill(self.pid as i32, libc::SIGWINCH) };
            assert_eq!(rc, 0, "kill SIGWINCH failed");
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
            if let Some(slave) = self.slave.as_ref() {
                let mut term: libc::termios = unsafe { std::mem::zeroed() };
                if unsafe { libc::tcgetattr(slave.as_raw_fd(), &mut term) } == 0 {
                    self.last_termios = Some(term);
                }
            }
            self.slave.take();
            let deadline = Instant::now() + Duration::from_secs(2);
            while !self.done.load(Ordering::SeqCst) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if !self.done.load(Ordering::SeqCst) {
                self.stop.store(true, Ordering::SeqCst);
            }
            status.unwrap()
        }

        fn termios_restored(&self) -> bool {
            let Some(last) = self.last_termios.as_ref() else {
                return false;
            };
            last.c_iflag == self.baseline.c_iflag
                && last.c_oflag == self.baseline.c_oflag
                && last.c_cflag == self.baseline.c_cflag
                && last.c_lflag == self.baseline.c_lflag
                && last.c_cc == self.baseline.c_cc
        }

        fn termios_currently_restored(&self) -> bool {
            let Some(slave) = self.slave.as_ref() else {
                return false;
            };
            let mut term: libc::termios = unsafe { std::mem::zeroed() };
            if unsafe { libc::tcgetattr(slave.as_raw_fd(), &mut term) } != 0 {
                return false;
            }
            term.c_iflag == self.baseline.c_iflag
                && term.c_oflag == self.baseline.c_oflag
                && term.c_cflag == self.baseline.c_cflag
                && term.c_lflag == self.baseline.c_lflag
                && term.c_cc == self.baseline.c_cc
        }

        fn raw_count(&self, needle: &str) -> usize {
            self.snapshot().matches(needle).count()
        }

        fn wait_raw_count(&self, needle: &str, count: usize, timeout: Duration) -> bool {
            let deadline = Instant::now() + timeout;
            loop {
                if self.raw_count(needle) >= count {
                    return true;
                }
                if Instant::now() >= deadline {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        fn terminate(&mut self) {
            unsafe {
                libc::kill(-(self.pid as i32), libc::SIGKILL);
            }
            if let Some(mut child) = self.child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            self.slave.take();
            self.stop.store(true, Ordering::SeqCst);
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

    fn wait_stopped(session: &PtySession, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            let mut status = 0;
            let rc = unsafe {
                libc::waitpid(
                    session.pid as i32,
                    &mut status,
                    libc::WUNTRACED | libc::WNOHANG,
                )
            };
            if rc == session.pid as i32 {
                return libc::WIFSTOPPED(status);
            }
            if rc < 0 {
                return false;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn assert_restore_order(raw: &str, label: &str) {
        let tokens = [
            "\x1b[?1006l",
            "\x1b[?1015l",
            "\x1b[?1002l",
            "\x1b[?1000l",
            "\x1b[?25h",
            "\x1b[?1049l",
        ];
        let mut positions = Vec::new();
        for token in tokens {
            let Some(position) = raw.rfind(token) else {
                panic!("{label}: missing restore token {token:?} in raw:\n{raw:?}");
            };
            positions.push(position);
        }
        assert!(
            positions.windows(2).all(|pair| pair[0] < pair[1]),
            "{label}: restore order wrong {positions:?} raw:\n{raw:?}"
        );
        let first_disable = raw
            .find("\x1b[?1006l")
            .unwrap_or_else(|| panic!("{label}: missing mouse disable before restore"));
        let first_leave = raw
            .find("\x1b[?1049l")
            .unwrap_or_else(|| panic!("{label}: missing alt leave"));
        assert!(
            first_disable < first_leave,
            "{label}: mouse disable emitted after first alt leave"
        );
    }

    fn pty_workspace(tag: &str) -> PathBuf {
        let ws = temp_ws(tag);
        write_workspace(&ws);
        ws
    }

    fn write_fs_workspace(ws: &Path) {
        fs::write(
            ws.join("alpha.toml"),
            "[build]\ncommand = [\"/bin/sh\", \"-c\", \"printf alpha > alpha.txt\"]\n[test]\ncommand = [\"/bin/true\"]\n[pack]\ncommand = [\"/bin/true\"]\n[run]\ncommand = [\"/bin/true\"]\n[clean]\ncommand = [\"/bin/true\"]\n",
        )
        .unwrap();
        fs::write(
            ws.join("beta.toml"),
            "[build]\ncommand = [\"/bin/sh\", \"-c\", \"printf beta > beta.txt\"]\n[test]\ncommand = [\"/bin/true\"]\n[pack]\ncommand = [\"/bin/true\"]\n[run]\ncommand = [\"/bin/true\"]\n[clean]\ncommand = [\"/bin/true\"]\n",
        )
        .unwrap();
        fs::write(
            ws.join("polyorch.toml"),
            r#"[workspace]
name = "fullscreen-test"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[targets.alpha]
adapter = "process"
manifest = "alpha.toml"

[targets.beta]
adapter = "process"
manifest = "beta.toml"
needs = ["target:alpha"]
"#,
        )
        .unwrap();
    }

    fn write_outline_workspace(ws: &Path) {
        for (name, text) in [("app", "app"), ("core", "core"), ("tool", "tool")] {
            fs::write(
                ws.join(format!("{name}.toml")),
                format!(
                    "[build]\ncommand = [\"/bin/sh\", \"-c\", \"printf {text} > {name}.txt\"]\n[test]\ncommand = [\"/bin/true\"]\n[pack]\ncommand = [\"/bin/true\"]\n[run]\ncommand = [\"/bin/true\"]\n[clean]\ncommand = [\"/bin/true\"]\n"
                ),
            )
            .unwrap();
        }
        fs::write(
            ws.join("polyorch.toml"),
            r#"[workspace]
name = "outline-test"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[targets.app]
adapter = "process"
manifest = "app.toml"
needs = ["target:core", "task:prep"]

[targets.core]
adapter = "process"
manifest = "core.toml"

[targets.tool]
adapter = "process"
manifest = "tool.toml"
needs = ["artifact:core/out"]

[tasks.prep]
kind = "exec"
command = ["/bin/sh", "-c", "printf prep > prep.txt"]
outputs = ["prep.txt"]
env_binding = "dev"
exec_binding = "host"
"#,
        )
        .unwrap();
    }

    fn write_many_workspace(ws: &Path, count: usize) {
        fs::write(ws.join("t.toml"), "[build]\ncommand = [\"/bin/true\"]\n").unwrap();
        let mut config = String::from(
            r#"[workspace]
name = "many-targets"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "system"

[exec.host]
provider = "host"
"#,
        );
        for i in 0..count {
            config.push_str(&format!(
                "\n[targets.t{i:02}]\nadapter = \"process\"\nmanifest = \"t.toml\"\n"
            ));
        }
        fs::write(ws.join("polyorch.toml"), config).unwrap();
    }

    fn many_workspace(tag: &str, count: usize) -> PathBuf {
        let ws = temp_ws(tag);
        write_many_workspace(&ws, count);
        ws
    }

    fn write_many_needs_workspace(ws: &Path, count: usize) {
        fs::write(ws.join("t.toml"), "[build]\ncommand = [\"/bin/true\"]\n").unwrap();
        let ids: Vec<String> = (0..count).map(|i| format!("t{i:03}")).collect();
        let needs = ids
            .iter()
            .map(|id| format!("\"target:{id}\""))
            .collect::<Vec<_>>()
            .join(", ");
        let mut config = format!(
            r#"[workspace]
name = "many-needs"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[targets.aaa]
adapter = "process"
manifest = "t.toml"
needs = [{needs}]
"#
        );
        for id in &ids {
            config.push_str(&format!(
                "\n[targets.{id}]\nadapter = \"process\"\nmanifest = \"t.toml\"\n"
            ));
        }
        fs::write(ws.join("polyorch.toml"), config).unwrap();
    }

    fn sgr_mouse(button: u8, col: u16, row: u16, release: bool) -> String {
        format!(
            "\x1b[<{};{};{}{}",
            button,
            col + 1,
            row + 1,
            if release { 'm' } else { 'M' }
        )
    }

    fn mouse_down(col: u16, row: u16) -> String {
        sgr_mouse(0, col, row, false)
    }
    fn mouse_drag(col: u16, row: u16) -> String {
        sgr_mouse(32, col, row, false)
    }
    fn mouse_up(col: u16, row: u16) -> String {
        sgr_mouse(0, col, row, true)
    }
    fn wheel_up(col: u16, row: u16) -> String {
        sgr_mouse(64, col, row, false)
    }
    fn wheel_down(col: u16, row: u16) -> String {
        sgr_mouse(65, col, row, false)
    }

    fn outline_workspace(tag: &str) -> PathBuf {
        let ws = temp_ws(tag);
        write_outline_workspace(&ws);
        ws
    }

    fn fs_workspace(tag: &str) -> PathBuf {
        let ws = temp_ws(tag);
        write_fs_workspace(&ws);
        ws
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

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap()
    }

    fn python_workspace(tag: &str, uv_body: &str) -> (PathBuf, String) {
        let ws = temp_ws(tag);
        copy_dir(
            &repo_root().join("tests/fixtures/languages/python"),
            &ws.join("python"),
        );
        let fakebin = ws.join("fakebin");
        write_executable(&fakebin.join("uv"), uv_body);
        fs::write(
            ws.join("polyorch.toml"),
            r#"[workspace]
name = "fullscreen-python"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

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
        let path = format!(
            "{}:{}",
            fakebin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        (ws, path)
    }

    fn process_workspace(
        tag: &str,
        target_id: &str,
        process_body: &str,
        extra_config: &str,
        target_extra: &str,
    ) -> PathBuf {
        let ws = temp_ws(tag);
        fs::write(ws.join(format!("{target_id}.toml")), process_body).unwrap();
        fs::write(
            ws.join("polyorch.toml"),
            format!(
                r#"[workspace]
name = "fullscreen-process"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "system"

[exec.host]
provider = "host"
{extra_config}
[targets.{target_id}]
adapter = "process"
manifest = "{target_id}.toml"
{target_extra}
"#
            ),
        )
        .unwrap();
        ws
    }

    #[derive(Clone, Copy)]
    struct IdeState;

    impl IdeState {
        fn normal() -> Self {
            Self
        }
    }

    type IdeRect = (u16, u16, u16, u16);

    fn ide_inner(rect: IdeRect) -> IdeRect {
        if rect.2 < 2 || rect.3 < 2 {
            (0, 0, 0, 0)
        } else {
            (rect.0 + 1, rect.1 + 1, rect.2 - 2, rect.3 - 2)
        }
    }

    /// Local focus-aware mirror of the default IDE layout geometry for PTY coordinates.
    fn ide_rect(w: u16, h: u16, focus: &str, _state: IdeState) -> [IdeRect; 4] {
        let header = if h >= 12 {
            3
        } else if h >= 8 {
            2
        } else {
            1
        }
        .min(h);
        let remaining = h - header;
        let footer = if remaining >= 4 {
            2
        } else if remaining >= 1 {
            1
        } else {
            0
        };
        let body_h = remaining - footer;
        let mut panes = [(0u16, 0u16, 0u16, 0u16); 4];
        if w >= 100 && body_h >= 18 {
            let sidebar_w = (((w as u32) * 30 / 100).clamp(28, 48) as u16).min(w);
            let main_w = w - sidebar_w;
            let workspace_h = (body_h as u32 * 55 / 100) as u16;
            panes[0] = (0, header, sidebar_w, workspace_h);
            panes[1] = (0, header + workspace_h, sidebar_w, body_h - workspace_h);
            let main_h = (body_h as u32 * 60 / 100) as u16;
            panes[2] = (sidebar_w, header, main_w, main_h);
            panes[3] = (sidebar_w, header + main_h, main_w, body_h - main_h);
        } else if w >= 64 && body_h >= 5 {
            let a = w * 28 / 100;
            let b = w * 30 / 100;
            panes[0] = (0, header, a, body_h);
            panes[2] = (a, header, b, body_h);
            panes[3] = (a + b, header, w - a - b, body_h);
        } else if w < 64 && body_h >= 9 {
            let a = body_h * 30 / 100;
            let b = body_h * 30 / 100;
            panes[0] = (0, header, w, a);
            panes[2] = (0, header + a, w, b);
            panes[3] = (0, header + a + b, w, body_h - a - b);
        } else {
            let idx = match focus {
                "Workspace" | "Files" => 0,
                "Main" => 2,
                "Logs" => 3,
                _ => 0,
            };
            panes[idx] = (0, header, w, body_h);
        }
        panes
    }

    fn oracle_guard_sep() -> &'static str {
        let is_orca = [
            "ORCA_TERMINAL_HANDLE",
            "ORCA_PANE_KEY",
            "ORCA_APP_VERSION",
            "ORCA_VERSION",
            "ORCA_USER_DATA",
            "ORCA_WORKSPACE_ID",
        ]
        .iter()
        .any(|key| std::env::var_os(key).is_some());
        if is_orca {
            "\u{2800}"
        } else {
            " "
        }
    }

    fn ide_title_button(rect: IdeRect, tool: bool, collapse: bool) -> (u16, u16) {
        let total = if tool { 6 } else { 3 };
        let start = rect.0 + rect.2 - 1 - total;
        let offset = match (tool, collapse) {
            (true, true) => 0,
            (true, false) => 3,
            (false, _) => 0,
        };
        (start + offset + 1, rect.1)
    }

    #[test]
    fn tty_success_executes_and_streams_contract_events() {
        let ws = pty_workspace("success");
        let mut session = spawn_tui(&ws, &["--plain", "tui"], &[]);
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
            "runDir",
            "provenance",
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
        let mut session = spawn_tui(&ws, &["--plain", "tui"], &[]);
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
        let mut session = spawn_tui(&ws, &["--plain", "tui"], &[]);
        session.expect_for("execution: enabled", Duration::from_secs(5));
        session.send("run task:noisy\nquit\n");
        let status = session.wait_exit(Duration::from_secs(15));
        assert_eq!(status.code(), Some(0), "output:\n{}", session.snapshot());
        let out = session.snapshot();
        assert!(
            out.matches("log noisy stderr").count() > 100,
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
        let mut session = spawn_tui(&ws, &["--plain", "tui"], &[("SECRET_VAL", "topsecret123")]);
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
        let mut session = spawn_tui(&ws, &["--plain", "tui"], &[]);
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
        let mut session = spawn_tui(&ws, &["--plain", "tui"], &[]);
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
        let mut session = spawn_tui(&ws, &["--plain", "tui"], &[]);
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

    #[test]
    fn screen_parser_handles_private_modes_osc_and_redraw() {
        let mut screen = Screen::new(4, 20);
        screen.feed(b"\x1b[?1049h\x1b[?25lHello\x1b[2;3HWorld");
        let text = screen.text();
        assert!(text.contains("Hello"), "{text}");
        assert!(text.contains("  World"), "{text}");
        screen.feed(b"\x1b]0;title\x07\x1b[1;1H\x1b[KNew\x1b[?25h");
        let text = screen.text();
        assert!(text.starts_with("New"), "{text}");
        assert!(!text.contains("Hello"), "{text}");
        screen.feed(b"\x1b[2J\x1b[HReset");
        assert!(screen.text().starts_with("Reset"), "{}", screen.text());
        screen.feed(b"\x1b]8;;http://x\x1b\\Link\x1b]8;;\x1b\\");
        assert!(screen.text().contains("Link"), "{}", screen.text());
    }

    #[test]
    fn pty_spawn_verifies_controlling_tty_and_winsize() {
        let ws = pty_workspace("pty-contract");
        let mut session = spawn_tui(&ws, &["--plain", "tui"], &[]);
        session.expect_for("execution: enabled", Duration::from_secs(5));
        session.send("quit\n");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0));
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_renders_workspace_and_restores() {
        let ws = fs_workspace("fullscreen-render");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        for token in [
            "PolyOrch TUI",
            "targets: 2  tasks: 0  envs: 1",
            "execution: enabled",
            "Targets (2)",
            "Details",
            "Logs (0 lines)",
        ] {
            session.expect_screen_for(token, Duration::from_secs(5));
        }
        session.expect_screen_for("selector: target:alpha", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049h"), "missing alt enter: {raw:?}");
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave: {raw:?}");
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_idle_ctrl_c_exits_zero() {
        let ws = fs_workspace("fullscreen-ctrlc");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.send("\x03");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored(), "termios not restored");
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_missing_manifest_fails_before_terminal() {
        let ws = temp_ws("fullscreen-missing");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(2), "screen:\n{}", session.screen());
        let raw = session.snapshot();
        assert!(
            raw.contains("POLYORCH_USAGE_MANIFEST_NOT_FOUND") || raw.contains("not found"),
            "raw:\n{raw}"
        );
        assert!(!raw.contains("\x1b[?1049"), "alt screen entered:\n{raw:?}");
        assert!(!raw.contains("\x1b[?25l"), "cursor hidden:\n{raw:?}");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_empty_workspace_usable() {
        let ws = temp_ws("fullscreen-empty");
        fs::write(
            ws.join("polyorch.toml"),
            r#"[workspace]
name = "empty-ws"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "system"

[exec.host]
provider = "host"
"#,
        )
        .unwrap();
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (0)", Duration::from_secs(5));
        session.expect_screen_for("Environments (1)", Duration::from_secs(5));
        session.expect_screen_for("Dependencies (0)", Duration::from_secs(5));
        session.send("jb");
        session.expect_screen_for("no target selected", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_panic_restores_terminal() {
        let ws = fs_workspace("fullscreen-panic");
        let mut session = spawn_tui(&ws, &["tui"], &[("POLYORCH_TUI_TEST_PANIC", "1")]);
        let status = session.wait_exit(Duration::from_secs(10));
        assert_ne!(status.code(), Some(0), "screen:\n{}", session.screen());
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049h"), "missing alt enter");
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave: {raw:?}");
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_wrapper_tui_enters_fullscreen() {
        let ws = fs_workspace("wrapper-tui");
        let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap();
        let wrapper = repo.join("polyorch.sh");
        let manifest = ws.join("polyorch.toml");
        let manifest_text = manifest.to_string_lossy().into_owned();
        let bin = env!("CARGO_BIN_EXE_polyorch");
        let mut session = spawn_program(
            &wrapper,
            &ws,
            &["tui", "--manifest", &manifest_text],
            &[("POLYORCH_BIN", bin)],
        );
        session.expect_screen_for("PolyOrch TUI", Duration::from_secs(10));
        session.expect_screen_for("Targets (2)", Duration::from_secs(10));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049h"), "missing alt enter");
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave");
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_line_fallback_never_enters_alt_screen() {
        let ws = fs_workspace("line-fallback");
        let mut session = spawn_tui(&ws, &["--plain", "tui"], &[]);
        session.expect_for("PolyOrch TUI (thin frontend)", Duration::from_secs(5));
        session.expect_for("execution: enabled", Duration::from_secs(5));
        session.send("quit\n");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "output:\n{}", session.snapshot());
        let raw = session.snapshot();
        assert!(!raw.contains("\x1b[?1049"), "alt screen entered:\n{raw:?}");
        assert!(raw.contains("bye"), "{raw}");
        assert!(session.termios_restored(), "termios changed");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_navigates_help_and_resizes() {
        let ws = fs_workspace("fullscreen-nav");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("selector: target:alpha", Duration::from_secs(5));
        session.send("j");
        session.expect_screen_for("selector: target:beta", Duration::from_secs(5));
        session.expect_screen_for("needs: target:alpha", Duration::from_secs(5));
        session.send("?");
        session.expect_screen_for("Keybindings", Duration::from_secs(5));
        session.send("?");
        session.expect_screen_not_for("Keybindings", Duration::from_secs(5));
        session.resize(60, 18);
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.expect_screen_for("Details", Duration::from_secs(5));
        session.expect_screen_for("m:on", Duration::from_secs(5));
        session.resize(40, 10);
        session.expect_screen_for("[1/4]", Duration::from_secs(5));
        session.resize(100, 30);
        session.expect_screen_for("selector: target:beta", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave");
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_executes_targets_and_updates_state() {
        let ws = fs_workspace("fullscreen-exec");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("selector: target:alpha", Duration::from_secs(5));
        session.send("j");
        session.expect_screen_for("selector: target:beta", Duration::from_secs(5));
        session.send("b");
        session.expect_screen_for("build target:beta exited 0", Duration::from_secs(15));
        session.expect_screen_for("beta [ok build]", Duration::from_secs(5));
        assert!(wait_for_file(&ws.join("alpha.txt"), Duration::from_secs(5)));
        assert!(wait_for_file(&ws.join("beta.txt"), Duration::from_secs(5)));
        assert_eq!(fs::read_to_string(ws.join("alpha.txt")).unwrap(), "alpha");
        assert_eq!(fs::read_to_string(ws.join("beta.txt")).unwrap(), "beta");
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave");
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_failure_target_stays_usable() {
        let ws = process_workspace(
            "fullscreen-fail",
            "bad",
            "[build]\ncommand = [\"/bin/sh\", \"-c\", \"exit 7\"]\n",
            "",
            "",
        );
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("b");
        session.expect_screen_for("build target:bad exited 1", Duration::from_secs(15));
        session.expect_screen_for("bad [failed build]", Duration::from_secs(5));
        let screen = session.screen();
        assert!(
            screen.contains("failed") || screen.contains("diagnostic"),
            "missing failure evidence:\n{screen}"
        );
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave");
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    fn uv_pid_script(ws: &Path, body: &str) -> String {
        body.replace("__PID__", &shell_quote(&ws.join("uv.pid")))
            .replace("__GRAND__", &shell_quote(&ws.join("grand.pid")))
    }

    fn wait_pid_file(path: &Path, timeout: Duration) -> i32 {
        assert!(
            wait_for_file(path, timeout),
            "pid file {} missing",
            path.display()
        );
        let deadline = Instant::now() + timeout;
        loop {
            if let Ok(text) = fs::read_to_string(path) {
                if let Ok(pid) = text.trim().parse::<i32>() {
                    return pid;
                }
            }
            if Instant::now() >= deadline {
                panic!("pid file {} did not contain a pid", path.display());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn basic_uv_script(ws: &Path) -> String {
        uv_pid_script(
            ws,
            "#!/bin/sh\nprintf '%s' \"$$\" > __PID__\necho \"fake uv started\" >&2\nexec sleep 30\n",
        )
    }

    #[test]
    fn tty_fullscreen_cancel_x_stays_usable() {
        let (ws, _) = python_workspace("cancel-x", "");
        let body = basic_uv_script(&ws);
        write_executable(&ws.join("fakebin/uv"), &body);
        let path_env = format!(
            "{}:{}",
            ws.join("fakebin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path_env.as_str())]);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("b");
        let pid = wait_pid_file(&ws.join("uv.pid"), Duration::from_secs(10));
        session.send("x");
        session.expect_screen_for("cancelled", Duration::from_secs(10));
        assert!(
            wait_pid_gone(pid, Duration::from_secs(5)),
            "uv pid {pid} alive"
        );
        session.expect_screen_for("PolyOrch TUI", Duration::from_secs(5));
        session.send("?");
        session.expect_screen_for("Keybindings", Duration::from_secs(5));
        session.send("?");
        session.expect_screen_not_for("Keybindings", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave");
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_cancel_ctrl_c_stays_usable() {
        let (ws, _) = python_workspace("cancel-ctrlc", "");
        let body = basic_uv_script(&ws);
        write_executable(&ws.join("fakebin/uv"), &body);
        let path_env = format!(
            "{}:{}",
            ws.join("fakebin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path_env.as_str())]);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("b");
        let pid = wait_pid_file(&ws.join("uv.pid"), Duration::from_secs(10));
        session.send("\x03");
        session.expect_screen_for("cancelled", Duration::from_secs(10));
        assert!(
            wait_pid_gone(pid, Duration::from_secs(5)),
            "uv pid {pid} alive"
        );
        session.expect_screen_for("PolyOrch TUI", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_q_during_run_cancels_and_reaps_exits_zero() {
        let (ws, _) = python_workspace("cancel-q", "");
        let body = basic_uv_script(&ws);
        write_executable(&ws.join("fakebin/uv"), &body);
        let path_env = format!(
            "{}:{}",
            ws.join("fakebin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path_env.as_str())]);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("b");
        let pid = wait_pid_file(&ws.join("uv.pid"), Duration::from_secs(10));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(
            wait_pid_gone(pid, Duration::from_secs(5)),
            "uv pid {pid} alive"
        );
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave");
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_early_cancel_after_b_still_cancels() {
        let (ws, _) = python_workspace("cancel-early", "");
        let body = basic_uv_script(&ws);
        write_executable(&ws.join("fakebin/uv"), &body);
        let path_env = format!(
            "{}:{}",
            ws.join("fakebin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path_env.as_str())]);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("bx");
        session.expect_screen_for("cancelled", Duration::from_secs(10));
        if let Ok(text) = fs::read_to_string(ws.join("uv.pid")) {
            if let Ok(pid) = text.trim().parse::<i32>() {
                assert!(
                    wait_pid_gone(pid, Duration::from_secs(5)),
                    "uv pid {pid} alive"
                );
            }
        }
        session.expect_screen_for("PolyOrch TUI", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_cancel_ignores_sigint_and_escalates_or_sweeps_group() {
        let (ws, _) = python_workspace("cancel-ignore", "");
        let body = uv_pid_script(
            &ws,
            "#!/bin/sh\ntrap '' INT TERM\nprintf '%s' \"$$\" > __PID__\n( trap '' INT TERM; printf '%s' \"$$\" > __GRAND__; exec sleep 30 ) &\nwait\n",
        );
        write_executable(&ws.join("fakebin/uv"), &body);
        let path_env = format!(
            "{}:{}",
            ws.join("fakebin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path_env.as_str())]);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("b");
        let uv_pid = wait_pid_file(&ws.join("uv.pid"), Duration::from_secs(10));
        let grand_pid = wait_pid_file(&ws.join("grand.pid"), Duration::from_secs(10));
        session.send("x");
        session.expect_screen_for("cancelled", Duration::from_secs(12));
        assert!(
            wait_pid_gone(uv_pid, Duration::from_secs(5)),
            "uv pid {uv_pid} alive"
        );
        assert!(
            wait_pid_gone(grand_pid, Duration::from_secs(5)),
            "grandchild pid {grand_pid} alive"
        );
        session.expect_screen_for("PolyOrch TUI", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_pipe_holding_descendant_bounded_done() {
        let (ws, _) = python_workspace("cancel-pipe", "");
        let body = uv_pid_script(
            &ws,
            "#!/bin/sh\ntrap '' INT TERM\n( trap '' HUP INT TERM; printf '%s' \"$$\" > __GRAND__; exec sleep 30 ) &\nprintf '%s' \"$$\" > __PID__\nexit 0\n",
        );
        write_executable(&ws.join("fakebin/uv"), &body);
        let path_env = format!(
            "{}:{}",
            ws.join("fakebin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path_env.as_str())]);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("b");
        let grand_pid = wait_pid_file(&ws.join("grand.pid"), Duration::from_secs(10));
        let started = Instant::now();
        session.send("x");
        session.expect_screen_for("exited", Duration::from_secs(10));
        assert!(
            started.elapsed() < Duration::from_secs(8),
            "pipe-holding descendant delayed Done: {:?}",
            started.elapsed()
        );
        assert!(
            wait_pid_gone(grand_pid, Duration::from_secs(5)),
            "grandchild pid {grand_pid} alive"
        );
        session.expect_screen_for("PolyOrch TUI", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_secret_canary_stays_redacted() {
        let ws = process_workspace(
            "fullscreen-secret",
            "secret",
            "[build]\ncommand = [\"/bin/sh\", \"-c\", \"printf built > secret-target.txt\"]\n",
            r#"
[tasks.secret]
kind = "exec"
command = ["/bin/sh", "-c", "echo $SECRET_VAL; printf secret > secret.txt"]
secrets = ["SECRET_VAL"]
outputs = ["secret.txt"]
env_binding = "dev"
exec_binding = "host"
"#,
            "needs = [\"task:secret\"]\n",
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("SECRET_VAL", "topsecret123")]);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.resize(160, 50);
        std::thread::sleep(Duration::from_millis(150));
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("b");
        session.expect_screen_for("build target:secret exited 0", Duration::from_secs(15));
        session.expect_screen_for("<redacted:SECRET_VAL>", Duration::from_secs(5));
        let screen = session.screen();
        assert!(!screen.contains("topsecret123"), "secret leaked:\n{screen}");
        assert!(
            !session.snapshot().contains("topsecret123"),
            "secret leaked in raw stream"
        );
        assert_eq!(
            fs::read_to_string(ws.join("secret-target.txt")).unwrap(),
            "built"
        );
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_safety_sanitizes_control_and_non_utf8_output() {
        let body = "[build]\ncommand = [\"/bin/sh\", \"-c\", 'printf \"ansi \\033[31m\\nosc \\033]0;x\\007\\nc1 \\302\\233\\ncr\\rX\\nbidi \\342\\200\\256\\nnonutf \\377\\n\"; printf done > noise.txt']\n";
        let ws = process_workspace("fullscreen-safety", "bytes", body, "", "");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.resize(160, 50);
        std::thread::sleep(Duration::from_millis(150));
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("b");
        session.expect_screen_for("build target:bytes exited 0", Duration::from_secs(15));
        let screen = session.screen();
        for expected in [
            "ansi",
            "\\x1b[31m",
            "\\u{009B}",
            "\\rX",
            "\\u{202E}",
            "nonutf \u{FFFD}",
        ] {
            assert!(
                screen.contains(expected),
                "missing {expected:?} in:\n{screen}"
            );
        }
        assert!(!screen.contains('\x1b'), "raw ESC in screen:\n{screen}");
        assert!(!screen.contains('\u{009b}'), "raw C1 in screen:\n{screen}");
        assert!(
            !screen.contains('\u{202e}'),
            "raw bidi in screen:\n{screen}"
        );
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_child_crash_fallback_remains_usable() {
        let ws = process_workspace(
            "fullscreen-crash",
            "crash",
            "[build]\ncommand = [\"/bin/sh\", \"-c\", \"kill -9 $PPID; sleep 30\"]\n",
            "",
            "",
        );
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("b");
        session.expect_screen_for(
            "error build: child exited with signal 9",
            Duration::from_secs(15),
        );
        session.expect_screen_for("crash [failed build]", Duration::from_secs(5));
        session.expect_screen_for("PolyOrch TUI", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_external_signals_idle_exit_one_and_restore() {
        for (tag, signal) in [
            ("sigint", libc::SIGINT),
            ("sigterm", libc::SIGTERM),
            ("sighup", libc::SIGHUP),
        ] {
            let ws = fs_workspace(&format!("fullscreen-signal-idle-{tag}"));
            let mut session = spawn_tui(&ws, &["tui"], &[]);
            session.expect_screen_for("Targets (2)", Duration::from_secs(5));
            let rc = unsafe { libc::kill(session.pid as i32, signal) };
            assert_eq!(rc, 0, "kill {signal} failed");
            let status = session.wait_exit(Duration::from_secs(10));
            assert_eq!(
                status.code(),
                Some(1),
                "signal {signal} screen:\n{}",
                session.screen()
            );
            let raw = session.snapshot();
            assert!(
                raw.contains("\x1b[?1049l"),
                "missing alt leave for {signal}"
            );
            assert!(
                session.termios_restored(),
                "termios not restored for {signal}"
            );
            let _ = fs::remove_dir_all(&ws);
        }
    }

    #[test]
    fn tty_fullscreen_external_sigterm_active_reaps_group() {
        let (ws, _) = python_workspace("external-active", "");
        let body = basic_uv_script(&ws);
        write_executable(&ws.join("fakebin/uv"), &body);
        let path_env = format!(
            "{}:{}",
            ws.join("fakebin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path_env.as_str())]);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("b");
        let uv_pid = wait_pid_file(&ws.join("uv.pid"), Duration::from_secs(10));
        let rc = unsafe { libc::kill(session.pid as i32, libc::SIGTERM) };
        assert_eq!(rc, 0, "kill SIGTERM failed");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(1), "screen:\n{}", session.screen());
        assert!(
            wait_pid_gone(uv_pid, Duration::from_secs(5)),
            "uv pid {uv_pid} alive"
        );
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave");
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_worker_panic_cleans_group_and_stays_usable() {
        let (ws, _) = python_workspace("worker-panic", "");
        let body = basic_uv_script(&ws);
        write_executable(&ws.join("fakebin/uv"), &body);
        let path_env = format!(
            "{}:{}",
            ws.join("fakebin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(
            &ws,
            &["tui"],
            &[
                ("PATH", path_env.as_str()),
                ("POLYORCH_TUI_TEST_WORKER_PANIC", "1"),
            ],
        );
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("b");
        session.expect_screen_for("worker panic", Duration::from_secs(10));
        session.expect_screen_for("build target:python exited 1", Duration::from_secs(10));
        session.expect_screen_for("python [failed build]", Duration::from_secs(5));
        if let Ok(text) = fs::read_to_string(ws.join("uv.pid")) {
            if let Ok(pid) = text.trim().parse::<i32>() {
                assert!(
                    wait_pid_gone(pid, Duration::from_secs(5)),
                    "uv pid {pid} alive after worker panic"
                );
            }
        }
        session.expect_screen_for("PolyOrch TUI", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave");
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_ui_panic_after_child_start_restores_and_kills_group() {
        let (ws, _) = python_workspace("ui-panic", "");
        let body = basic_uv_script(&ws);
        write_executable(&ws.join("fakebin/uv"), &body);
        let path_env = format!(
            "{}:{}",
            ws.join("fakebin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(
            &ws,
            &["tui"],
            &[
                ("PATH", path_env.as_str()),
                ("POLYORCH_TUI_TEST_PANIC", "after-child-start"),
            ],
        );
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("b");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_ne!(status.code(), Some(0), "screen:\n{}", session.screen());
        let pid = wait_pid_file(&ws.join("uv.pid"), Duration::from_secs(2));
        assert!(
            wait_pid_gone(pid, Duration::from_secs(5)),
            "uv pid {pid} alive after UI panic"
        );
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave");
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_continuous_output_stays_responsive() {
        let ws = process_workspace(
            "fullscreen-noisy",
            "noisy",
            "[build]\ncommand = [\"/bin/sh\", \"-c\", \"i=0; while [ $i -lt 20000 ]; do echo noisy-line-$i; i=$((i+1)); done; printf done > noisy.txt\"]\n",
            "",
            "",
        );
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.resize(160, 40);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("b");
        session.expect_screen_for("noisy-line-", Duration::from_secs(10));
        let started = Instant::now();
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(
            started.elapsed() < Duration::from_secs(8),
            "continuous output blocked quit: {:?}",
            started.elapsed()
        );
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_draw_error_restores_terminal() {
        let ws = fs_workspace("fullscreen-draw-error");
        let mut session = spawn_tui(&ws, &["tui"], &[("POLYORCH_TUI_TEST_DRAW_ERROR", "1")]);
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(1), "screen:\n{}", session.screen());
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049h"), "missing alt enter");
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave");
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_draw_error_after_start_aborts_child_group() {
        let (ws, _) = python_workspace("draw-error-after-start", "");
        let body = uv_pid_script(
            &ws,
            "#!/bin/sh\nprintf '%s' \"$$\" > __PID__\ntrap '' TERM HUP INT\necho \"fake uv started\" >&2\nexec sleep 30\n",
        );
        write_executable(&ws.join("fakebin/uv"), &body);
        let path_env = format!(
            "{}:{}",
            ws.join("fakebin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(
            &ws,
            &["tui"],
            &[
                ("PATH", path_env.as_str()),
                ("POLYORCH_TUI_TEST_DRAW_ERROR_AFTER_START", "1"),
            ],
        );
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("b");
        let pid = wait_pid_file(&ws.join("uv.pid"), Duration::from_secs(5));
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(1), "screen:\n{}", session.screen());
        assert!(
            wait_pid_gone(pid, Duration::from_millis(100)),
            "uv pid {pid} alive after draw error"
        );
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave");
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_poll_error_after_start_aborts_child_group() {
        let (ws, _) = python_workspace("poll-error-after-start", "");
        let body = uv_pid_script(
            &ws,
            "#!/bin/sh\nprintf '%s' \"$$\" > __PID__\ntrap '' TERM HUP INT\necho \"fake uv started\" >&2\nexec sleep 30\n",
        );
        write_executable(&ws.join("fakebin/uv"), &body);
        let path_env = format!(
            "{}:{}",
            ws.join("fakebin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(
            &ws,
            &["tui"],
            &[
                ("PATH", path_env.as_str()),
                ("POLYORCH_TUI_TEST_POLL_ERROR_AFTER_START", "1"),
            ],
        );
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("b");
        let pid = wait_pid_file(&ws.join("uv.pid"), Duration::from_secs(5));
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(1), "screen:\n{}", session.screen());
        assert!(
            wait_pid_gone(pid, Duration::from_millis(100)),
            "uv pid {pid} alive after poll error"
        );
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave");
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_workspace_outline_tasks() {
        let ws = outline_workspace("outline-tasks");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        for token in [
            "Targets (3)",
            "Tasks (1)",
            "selector: target:app",
            "needs: target:core, task:prep",
        ] {
            session.expect_screen_for(token, Duration::from_secs(5));
        }
        session.send("\r");
        session.expect_screen_for("Needs", Duration::from_secs(5));
        session.expect_screen_for("target:core", Duration::from_secs(5));
        session.expect_screen_for("task:prep", Duration::from_secs(5));
        session.send("\x1b[D");
        session.expect_screen_not_for("Needs", Duration::from_secs(5));
        session.send("j");
        session.expect_screen_for("selector: target:core", Duration::from_secs(5));
        session.expect_screen_for("dependents: target:app,", Duration::from_secs(5));
        session.expect_screen_for("tool", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("Used by", Duration::from_secs(5));
        session.expect_screen_for("target:tool", Duration::from_secs(5));
        session.send("\x1b[D");
        session.expect_screen_not_for("Used by", Duration::from_secs(5));
        session.send("j");
        session.expect_screen_for("selector: target:tool", Duration::from_secs(5));
        session.send("jj");
        session.expect_screen_for("selector: task:prep", Duration::from_secs(5));
        session.expect_screen_for("kind: task", Duration::from_secs(5));
        session.expect_screen_for("adapter: -", Duration::from_secs(5));
        session.send("b");
        session.expect_screen_for("task supports run only (r)", Duration::from_secs(5));
        assert!(!ws.join("prep.txt").exists(), "task build must not spawn");
        session.send("r");
        session.expect_screen_for("run task:prep exited 0", Duration::from_secs(15));
        session.expect_screen_for("prep [ok]", Duration::from_secs(5));
        assert!(wait_for_file(&ws.join("prep.txt"), Duration::from_secs(5)));
        assert_eq!(fs::read_to_string(ws.join("prep.txt")).unwrap(), "prep");
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_filter_refresh_tasks() {
        let ws = outline_workspace("filter-refresh");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (3)", Duration::from_secs(5));
        session.send("j");
        session.expect_screen_for("selector: target:core", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("Used by", Duration::from_secs(5));
        session.send("/");
        session.send("core");
        session.expect_screen_for("Targets (1/3)", Duration::from_secs(5));
        session.expect_screen_for("Tasks (0/1)", Duration::from_secs(5));
        session.expect_screen_for("Used by", Duration::from_secs(5));
        session.expect_screen_for("target:tool", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("Targets (1/3)", Duration::from_secs(5));
        session.send("\x1b");
        session.expect_screen_for("Targets (3)", Duration::from_secs(5));
        session.expect_screen_for("selector: target:app", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("Needs", Duration::from_secs(5));
        session.send("/");
        session.send("app");
        session.expect_screen_for("Targets (1/3)", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("Needs", Duration::from_secs(5));
        session.send("\x12");
        session.expect_screen_for("refreshed", Duration::from_secs(5));
        session.expect_screen_for("Targets (1/3)", Duration::from_secs(5));
        session.expect_screen_for("Needs", Duration::from_secs(5));
        session.expect_screen_for("selector: target:app", Duration::from_secs(5));
        assert!(!ws.join("polyorch.lock").exists());
        assert!(!ws.join(".polyorch").exists());
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let _ = fs::remove_dir_all(&ws);

        let (ws, _) = python_workspace("refresh-running", "");
        let body = basic_uv_script(&ws);
        write_executable(&ws.join("fakebin/uv"), &body);
        let path_env = format!(
            "{}:{}",
            ws.join("fakebin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path_env.as_str())]);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("b");
        let pid = wait_pid_file(&ws.join("uv.pid"), Duration::from_secs(10));
        session.send("\x12");
        session.expect_screen_for("execution already running", Duration::from_secs(5));
        session.send("x");
        session.expect_screen_for("cancelled", Duration::from_secs(10));
        assert!(wait_pid_gone(pid, Duration::from_secs(5)));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_no_mouse_fallback() {
        let ws = fs_workspace("no-mouse");
        let mut session = spawn_tui(&ws, &["tui", "--no-mouse"], &[]);
        session.expect_screen_for("mouse:off (--no-mouse)", Duration::from_secs(5));
        session.expect_screen_for("selector: target:alpha", Duration::from_secs(5));
        session.send("j");
        session.expect_screen_for("selector: target:beta", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let raw = session.snapshot();
        for token in [
            "?1000h", "?1002h", "?1015h", "?1006h", "?1006l", "?1015l", "?1002l", "?1000l",
        ] {
            assert!(!raw.contains(token), "no-mouse emitted {token}: {raw:?}");
        }
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_no_mouse_panic_has_no_mouse_bytes() {
        let ws = fs_workspace("no-mouse-panic");
        let mut session = spawn_tui(
            &ws,
            &["tui", "--no-mouse"],
            &[("POLYORCH_TUI_TEST_PANIC", "1")],
        );
        let status = session.wait_exit(Duration::from_secs(10));
        assert_ne!(status.code(), Some(0), "screen:\n{}", session.screen());
        let raw = session.snapshot();
        for token in [
            "?1000h", "?1002h", "?1015h", "?1006h", "?1006l", "?1015l", "?1002l", "?1000l",
        ] {
            assert!(
                !raw.contains(token),
                "no-mouse panic emitted {token}: {raw:?}"
            );
        }
        assert!(raw.contains("\x1b[?25h"), "missing cursor restore");
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave");
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_mouse_capture_failure_falls_back() {
        let ws = fs_workspace("mouse-fail");
        let mut session = spawn_tui(&ws, &["tui"], &[("POLYORCH_TUI_TEST_MOUSE_FAIL", "1")]);
        session.expect_screen_for("mouse unavailable; keyboard only", Duration::from_secs(5));
        session.expect_screen_for("mouse:unavailable (keys)", Duration::from_secs(5));
        session.expect_screen_for("selector: target:alpha", Duration::from_secs(5));
        let raw = session.snapshot();
        let first = raw.find("\x1b[?1000h").expect("first partial enable");
        let mut last = first;
        for token in ["\x1b[?1006l", "\x1b[?1015l", "\x1b[?1002l", "\x1b[?1000l"] {
            let position = raw
                .find(token)
                .unwrap_or_else(|| panic!("missing {token:?}"));
            assert!(last < position, "cleanup order wrong: {raw:?}");
            last = position;
        }
        session.send("j");
        session.expect_screen_for("selector: target:beta", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_restore_disables_all_mouse_modes() {
        let ws = fs_workspace("restore-normal");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.send("q");
        assert_eq!(session.wait_exit(Duration::from_secs(10)).code(), Some(0));
        assert_restore_order(&session.snapshot(), "normal");
        assert!(session.termios_restored(), "normal termios not restored");
        let _ = fs::remove_dir_all(&ws);

        let ws = fs_workspace("restore-panic");
        let mut session = spawn_tui(&ws, &["tui"], &[("POLYORCH_TUI_TEST_PANIC", "1")]);
        assert_ne!(session.wait_exit(Duration::from_secs(10)).code(), Some(0));
        assert_restore_order(&session.snapshot(), "panic");
        assert!(session.termios_restored(), "panic termios not restored");
        let _ = fs::remove_dir_all(&ws);

        let ws = fs_workspace("restore-draw");
        let mut session = spawn_tui(&ws, &["tui"], &[("POLYORCH_TUI_TEST_DRAW_ERROR", "1")]);
        assert_eq!(session.wait_exit(Duration::from_secs(10)).code(), Some(1));
        assert_restore_order(&session.snapshot(), "draw-error");
        assert!(
            session.termios_restored(),
            "draw-error termios not restored"
        );
        let _ = fs::remove_dir_all(&ws);

        for (tag, signal) in [
            ("sigint", libc::SIGINT),
            ("sigterm", libc::SIGTERM),
            ("sighup", libc::SIGHUP),
        ] {
            let ws = fs_workspace(&format!("restore-signal-{tag}"));
            let mut session = spawn_tui(&ws, &["tui"], &[]);
            session.expect_screen_for("Targets (2)", Duration::from_secs(5));
            assert_eq!(unsafe { libc::kill(session.pid as i32, signal) }, 0);
            assert_eq!(
                session.wait_exit(Duration::from_secs(10)).code(),
                Some(1),
                "signal {signal}"
            );
            assert_restore_order(&session.snapshot(), tag);
            assert!(
                session.termios_restored(),
                "signal {tag} termios not restored"
            );
            let _ = fs::remove_dir_all(&ws);
        }
    }

    #[test]
    fn tty_fullscreen_focus_cycle_and_footer_hints() {
        let ws = fs_workspace("focus-footer");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        for token in [
            "Tab focus",
            "Actions Ctrl-P",
            "? help",
            "q quit",
            "Build b",
            "mouse:on",
        ] {
            session.expect_screen_for(token, Duration::from_secs(5));
        }
        session.send("\t");
        session.expect_screen_for("▸ Files", Duration::from_secs(5));
        session.expect_screen_for("Open Enter", Duration::from_secs(5));
        session.send("\t");
        session.expect_screen_for("▸ Details", Duration::from_secs(5));
        session.expect_screen_for("Wrap w", Duration::from_secs(5));
        session.expect_screen_for("mouse:on", Duration::from_secs(5));
        session.send("\t");
        session.expect_screen_for("▸ Logs (0 lines)", Duration::from_secs(5));
        session.expect_screen_for("Follow f", Duration::from_secs(5));
        session.send("\t");
        session.expect_screen_for("▸ Workspace", Duration::from_secs(5));
        session.resize(60, 18);
        session.expect_screen_for("m:on", Duration::from_secs(5));
        session.resize(40, 10);
        session.expect_screen_for("[1/4]", Duration::from_secs(5));
        session.expect_screen_for("m:on", Duration::from_secs(5));
        session.resize(100, 30);
        session.expect_screen_for("mouse:on", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_footer_mouse_click_actions_and_filter() {
        let ws = fs_workspace("footer-mouse");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.expect_screen_for("Actions Ctrl-P", Duration::from_secs(5));
        // 100x30 footer hints row y=29; Actions Ctrl-P starts x=11, Filter / x=67.
        session.send(&mouse_down(12, 29));
        session.send(&mouse_up(12, 29));
        session.expect_screen_for("Actions (", Duration::from_secs(5));
        session.send("\x1b");
        session.expect_screen_not_for("Actions (", Duration::from_secs(5));
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.send(&mouse_down(70, 29));
        session.send(&mouse_up(70, 29));
        session.expect_screen_for("filter: _", Duration::from_secs(5));
        session.send("\x1b");
        session.expect_screen_not_for("filter:", Duration::from_secs(5));
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_help_scroll_and_key_precedence() {
        let ws = fs_workspace("help-scroll");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.send("?");
        session.expect_screen_for("Keybindings", Duration::from_secs(5));
        session.expect_screen_for("Help  1/", Duration::from_secs(5));
        session.send("j");
        session.expect_screen_for("Help  2/", Duration::from_secs(5));
        session.send("q");
        assert!(
            session
                .child
                .as_mut()
                .unwrap()
                .try_wait()
                .unwrap()
                .is_none(),
            "q quit while help modal open"
        );
        session.expect_screen_for("Help  2/", Duration::from_secs(5));
        session.send("\x1b");
        session.expect_screen_not_for("Help  2/", Duration::from_secs(5));
        session.send("?");
        session.expect_screen_for("Help  1/", Duration::from_secs(5));
        session.expect_screen_for("Keybindings", Duration::from_secs(5));
        session.send("\x1b[F");
        session.expect_screen_not_for("Help  1/", Duration::from_secs(5));
        session.send("\x1b[H");
        session.expect_screen_for("Help  1/", Duration::from_secs(5));
        session.send("?");
        session.expect_screen_not_for("Help  1/", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_outline_mouse_select_expand_reference() {
        let ws = outline_workspace("outline-mouse");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (3)", Duration::from_secs(5));
        // Outline inner starts at x=1,y=4; rows: 0 Targets,1 app,2 core,3 tool,4 Tasks,5 prep.
        session.send(&mouse_down(8, 7));
        session.send(&mouse_up(8, 7));
        session.expect_screen_for("selector: target:tool", Duration::from_secs(5));
        session.send("\t\t");
        session.expect_screen_for("▸ Details", Duration::from_secs(5));
        session.send(&mouse_down(8, 5));
        session.send(&mouse_up(8, 5));
        session.expect_screen_for("selector: target:app", Duration::from_secs(5));
        session.expect_screen_for("▸ Workspace", Duration::from_secs(5));
        // Indented expander glyph at inner.x + 2 = 3 on app row y=5.
        session.send(&mouse_down(3, 5));
        session.send(&mouse_up(3, 5));
        session.expect_screen_for("Needs", Duration::from_secs(5));
        // Rows now: 0 Targets, 1 app, 2 Actions, 3 Needs, 4 target:core, 5 task:prep,
        // 6 core, 7 tool, 8 Tasks, 9 prep.
        session.send(&mouse_down(10, 8));
        session.send(&mouse_up(10, 8));
        session.expect_screen_for("selector: target:core", Duration::from_secs(5));
        // Display-only Needs group at row 3 -> y=7 is a no-op.
        session.send(&mouse_down(10, 7));
        session.send(&mouse_up(10, 7));
        session.expect_screen_for("selector: target:core", Duration::from_secs(5));
        // Core node row 6 -> y=10; indented expander toggles Used by.
        session.send(&mouse_down(3, 10));
        session.send(&mouse_up(3, 10));
        session.expect_screen_for("Used by", Duration::from_secs(5));
        // Reference row target:tool at row 10 -> y=14 jumps to tool.
        session.send(&mouse_down(10, 14));
        session.send(&mouse_up(10, 14));
        session.expect_screen_for("selector: target:tool", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_mouse_wheel_and_scrollbar_drag_track_click() {
        let ws = many_workspace("mouse-scroll", 31);
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (31)", Duration::from_secs(5));
        session.expect_screen_for("selector: target:t00", Duration::from_secs(5));
        // 100x30 IDE: Workspace outer 30x13, inner x=1,y=4,w=28,h=11; scrollbar x=28.
        // Thumb starts at track row 0 (y=4), height 3. Press at y=5, drag to y=8.
        session.send(&mouse_down(28, 5));
        session.send(&mouse_drag(28, 8));
        session.expect_screen_for("t07", Duration::from_secs(5));
        session.expect_screen_for("selector: target:t00", Duration::from_secs(5));
        session.send(&mouse_up(28, 8));
        // Track click at bottom row y=14 scrolls to the bottom of the outline.
        session.send(&mouse_down(28, 14));
        session.send(&mouse_up(28, 14));
        session.expect_screen_for("Execution (1)", Duration::from_secs(5));
        session.expect_screen_for("selector: target:t00", Duration::from_secs(5));
        // Wheel over the outline moves selection without changing focus.
        session.send("\t\t");
        session.expect_screen_for("▸ Details", Duration::from_secs(5));
        session.send(&wheel_down(10, 10));
        session.expect_screen_for("selector: target:t01", Duration::from_secs(5));
        session.expect_screen_for("▸ Details", Duration::from_secs(5));
        session.send(&wheel_up(10, 10));
        session.expect_screen_for("selector: target:t00", Duration::from_secs(5));
        session.expect_screen_for("▸ Details", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_no_mouse_scrollbar_indicator_and_drag_ignored() {
        let ws = many_workspace("no-mouse-scroll", 31);
        let mut session = spawn_tui(&ws, &["tui", "--no-mouse"], &[]);
        session.expect_screen_for("Targets (31)", Duration::from_secs(5));
        session.expect_screen_for("selector: target:t00", Duration::from_secs(5));
        session.expect_screen_for("█", Duration::from_secs(5));
        session.expect_screen_for("mouse:off (--no-mouse)", Duration::from_secs(5));
        session.send(&mouse_down(22, 6));
        session.send(&mouse_drag(22, 27));
        session.send(&mouse_up(22, 27));
        session.send(&mouse_down(22, 27));
        session.send(&mouse_up(22, 27));
        session.expect_screen_for("selector: target:t00", Duration::from_secs(5));
        session.send("j");
        session.expect_screen_for("selector: target:t01", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_log_follow_wrap_and_details_scroll() {
        let ws = process_workspace(
            "log-ui",
            "log",
            "[build]\ncommand = [\"/bin/sh\", \"-c\", \"i=0; while [ $i -lt 100 ]; do echo log-line-$i; i=$((i+1)); done; echo last-marker; printf ok > log.txt\"]\n",
            "",
            "",
        );
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("b");
        session.expect_screen_for("build target:log exited 0", Duration::from_secs(15));
        session.send("\t\t\t");
        session.expect_screen_for("▸ Logs (", Duration::from_secs(5));
        session.expect_screen_for("[follow] [wrap]", Duration::from_secs(5));
        session.send("w");
        session.expect_screen_for("log wrap off", Duration::from_secs(5));
        session.expect_screen_for("[nowrap]", Duration::from_secs(5));
        session.send("w");
        session.expect_screen_for("log wrap on", Duration::from_secs(5));
        session.expect_screen_for("[wrap]", Duration::from_secs(5));
        session.send("\x1b[5~");
        session.expect_screen_for("[paused]", Duration::from_secs(5));
        session.send("\x1b[F");
        session.expect_screen_for("[follow]", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let _ = fs::remove_dir_all(&ws);

        let ws = temp_ws("details-scroll");
        write_many_needs_workspace(&ws, 80);
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("selector: target:aaa", Duration::from_secs(5));
        session.send("\t\t");
        session.expect_screen_for("▸ Details", Duration::from_secs(5));
        session.send("j");
        session.expect_screen_not_for("selector: target:aaa", Duration::from_secs(5));
        session.send("\x1b[H");
        session.expect_screen_for("selector: target:aaa", Duration::from_secs(5));
        session.send("\x1b[F");
        session.expect_screen_not_for("selector: target:aaa", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_environment_nodes_and_active_env() {
        let ws = temp_ws("fullscreen-env");
        fs::write(
            ws.join("alpha.toml"),
            "[build]\ncommand = [\"/bin/sh\", \"-c\", \"printf alpha > alpha.txt\"]\n",
        )
        .unwrap();
        fs::write(
            ws.join("polyorch.toml"),
            r#"[workspace]
name = "env-nodes"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "system"

[env.alt]
provider = "system"

[exec.host]
provider = "host"

[targets.alpha]
adapter = "process"
manifest = "alpha.toml"
"#,
        )
        .unwrap();
        let mut session = spawn_tui(&ws, &["tui", "--env", "alt"], &[]);
        session.expect_screen_for("Environments (2)", Duration::from_secs(5));
        session.expect_screen_for("alt [active]", Duration::from_secs(5));
        session.expect_screen_for("Dependencies (0)", Duration::from_secs(5));
        session.expect_screen_for("Execution (1)", Duration::from_secs(5));
        // Move from target alpha to the protected alt env row (alt is active via --env).
        for _ in 0..3 {
            session.send("j");
        }
        session.expect_screen_for("selector: env:alt", Duration::from_secs(5));
        session.expect_screen_for("provider: system", Duration::from_secs(5));
        session.expect_screen_for("active: true [active]", Duration::from_secs(5));
        session.send("b");
        session.expect_screen_for("read-only config node selected", Duration::from_secs(5));
        assert!(!ws.join("alpha.txt").exists());
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(!ws.join("polyorch.lock").exists());
        assert!(!ws.join(".polyorch").exists());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_action_palette_keyboard_and_mouse() {
        let ws = outline_workspace("palette-ui");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (3)", Duration::from_secs(5));
        session.expect_screen_for("selector: target:app", Duration::from_secs(5));
        session.send("\x10");
        session.expect_screen_for("Actions (56/56)", Duration::from_secs(5));
        session.expect_screen_for("Configure target", Duration::from_secs(5));
        session.send("q/j/r");
        session.expect_screen_for("> q/j/r_", Duration::from_secs(5));
        assert!(
            session
                .child
                .as_mut()
                .unwrap()
                .try_wait()
                .unwrap()
                .is_none(),
            "palette typing quit the process"
        );
        session.send("\x15");
        session.send("refresh");
        session.expect_screen_for("Actions (2/56)", Duration::from_secs(5));
        session.expect_screen_for("Refresh workspace", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("refreshed", Duration::from_secs(5));
        session.expect_screen_not_for("Actions (", Duration::from_secs(5));

        session.send(":");
        session.expect_screen_for("Actions (56/56)", Duration::from_secs(5));
        session.send("follow");
        session.send("\r");
        session.expect_screen_for("[paused]", Duration::from_secs(5));
        session.send("\x10");
        session.send("wrap");
        session.send("\r");
        session.expect_screen_for("log wrap off", Duration::from_secs(5));
        session.expect_screen_for("[nowrap]", Duration::from_secs(5));

        session.send("\x10");
        session.send("cancel");
        session.expect_screen_for("(disabled: no running execution)", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("Actions (1/56)", Duration::from_secs(5));
        session.send("\x1b");
        session.expect_screen_for(
            "action disabled: no running execution",
            Duration::from_secs(5),
        );
        session.send("\x10");
        session.send("zz");
        session.expect_screen_for("Actions (0/56)", Duration::from_secs(5));
        session.expect_screen_for("No matching actions", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("Actions (0/56)", Duration::from_secs(5));
        session.send("\x1b");
        session.expect_screen_not_for("Actions (", Duration::from_secs(5));

        session.send("\x10");
        session.send("clean");
        session.send("\r");
        session.expect_screen_for(
            "Clean target:app? Y/Enter confirm, N/Esc cancel",
            Duration::from_secs(5),
        );
        session.send("\x1b");
        session.expect_screen_not_for("Clean target:app?", Duration::from_secs(5));

        // Click outside the palette closes it without selecting the outline row underneath.
        session.send("\x10");
        session.expect_screen_for("Actions (56/56)", Duration::from_secs(5));
        session.send(&mouse_down(2, 2));
        session.send(&mouse_up(2, 2));
        session.expect_screen_not_for("Actions (", Duration::from_secs(5));
        session.expect_screen_for("selector: target:app", Duration::from_secs(5));

        // Click the first filtered action row (popup inner row 1 -> y=7 in 100x30).
        session.send("\x10");
        session.send("refresh");
        session.expect_screen_for("Actions (2/56)", Duration::from_secs(5));
        session.send(&mouse_down(14, 7));
        session.send(&mouse_up(14, 7));
        session.expect_screen_for("refreshed", Duration::from_secs(5));
        session.expect_screen_not_for("Actions (", Duration::from_secs(5));

        // Run a task via palette after selecting the task row.
        session.send("\x1b[F");
        session.expect_screen_for("selector: exec:host", Duration::from_secs(5));
        for _ in 0..5 {
            session.send("k");
        }
        session.expect_screen_for("selector: task:prep", Duration::from_secs(5));
        session.send("\x10");
        session.send("run task");
        session.expect_screen_for("Actions (1/56)", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("run task:prep exited 0", Duration::from_secs(15));
        session.expect_screen_for("prep [ok]", Duration::from_secs(5));
        assert!(wait_for_file(&ws.join("prep.txt"), Duration::from_secs(5)));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let _ = fs::remove_dir_all(&ws);

        // --no-mouse keyboard palette works and mouse events are ignored.
        let ws = fs_workspace("palette-no-mouse");
        let mut session = spawn_tui(&ws, &["tui", "--no-mouse"], &[]);
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.send("\x10");
        session.expect_screen_for("Actions (56/56)", Duration::from_secs(5));
        session.expect_screen_for("mouse:off (--no-mouse)", Duration::from_secs(5));
        session.send(&mouse_down(2, 2));
        session.send(&mouse_up(2, 2));
        session.expect_screen_for("Actions (56/56)", Duration::from_secs(5));
        session.send("\x15");
        session.send("refresh");
        session.send("\r");
        session.expect_screen_for("refreshed", Duration::from_secs(5));
        session.expect_screen_not_for("Actions (", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_filter_input_and_modal_keys() {
        let ws = fs_workspace("filter-modal");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.send("/");
        session.send("qjkrbpc?:");
        session.expect_screen_for("filter: qjkrbpc?:", Duration::from_secs(5));
        session.expect_screen_for("no matches", Duration::from_secs(5));
        assert!(
            session
                .child
                .as_mut()
                .unwrap()
                .try_wait()
                .unwrap()
                .is_none(),
            "filter typing quit the process"
        );
        session.send("\x15");
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.send("alpha");
        session.send("\r");
        session.expect_screen_for("Targets (1/2)", Duration::from_secs(5));
        session.expect_screen_for("selector: target:alpha", Duration::from_secs(5));

        session.send("?");
        session.expect_screen_for("Help  1/", Duration::from_secs(5));
        session.send("\x10");
        session.expect_screen_not_for("Actions (", Duration::from_secs(2));
        session.send("q");
        assert!(
            session
                .child
                .as_mut()
                .unwrap()
                .try_wait()
                .unwrap()
                .is_none(),
            "q quit while help modal open"
        );
        session.expect_screen_for("Help  1/", Duration::from_secs(5));
        session.send("\x03");
        session.expect_screen_not_for("Help  1/", Duration::from_secs(5));
        assert!(
            session
                .child
                .as_mut()
                .unwrap()
                .try_wait()
                .unwrap()
                .is_none(),
            "Ctrl-C idle in Help exited"
        );

        session.send(":");
        session.expect_screen_for("Actions (56/56)", Duration::from_secs(5));
        session.send("\x03");
        session.expect_screen_not_for("Actions (", Duration::from_secs(5));
        assert!(
            session
                .child
                .as_mut()
                .unwrap()
                .try_wait()
                .unwrap()
                .is_none(),
            "Ctrl-C idle in Palette exited"
        );

        session.send("/");
        session.expect_screen_for("filter:", Duration::from_secs(5));
        session.send("\x03");
        session.expect_screen_not_for("filter:", Duration::from_secs(5));
        assert!(
            session
                .child
                .as_mut()
                .unwrap()
                .try_wait()
                .unwrap()
                .is_none(),
            "Ctrl-C idle in Filter exited"
        );
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));

        // Help click outside closes consumed.
        session.send("?");
        session.expect_screen_for("Keybindings", Duration::from_secs(5));
        session.send(&mouse_down(2, 2));
        session.send(&mouse_up(2, 2));
        session.expect_screen_not_for("Keybindings", Duration::from_secs(5));
        session.expect_screen_for("selector: target:alpha", Duration::from_secs(5));

        session.send("\x03");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_suspend_resume_ctrl_z_and_sigtstp() {
        let ws = fs_workspace("suspend-resume");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.send("\x1a");
        assert!(
            wait_stopped(&session, Duration::from_secs(5)),
            "Ctrl-Z did not stop process; raw:\n{}",
            session.snapshot()
        );
        assert!(
            session.termios_currently_restored(),
            "termios not restored while stopped"
        );
        assert_restore_order(&session.snapshot(), "ctrl-z stop");
        assert_eq!(unsafe { libc::kill(session.pid as i32, libc::SIGCONT) }, 0);
        assert!(
            session.wait_raw_count("\x1b[?1049h", 2, Duration::from_secs(5)),
            "Ctrl-Z resume did not re-enter alt screen; raw:\n{}",
            session.snapshot()
        );
        session.expect_screen_for("PolyOrch TUI", Duration::from_secs(5));
        session.send("j");
        session.expect_screen_for("selector: target:beta", Duration::from_secs(5));

        assert_eq!(unsafe { libc::kill(session.pid as i32, libc::SIGTSTP) }, 0);
        assert!(
            wait_stopped(&session, Duration::from_secs(5)),
            "SIGTSTP did not stop process"
        );
        assert!(session.termios_currently_restored());
        assert_eq!(unsafe { libc::kill(session.pid as i32, libc::SIGCONT) }, 0);
        assert!(
            session.wait_raw_count("\x1b[?1049h", 3, Duration::from_secs(5)),
            "SIGTSTP resume did not re-enter alt screen; raw:\n{}",
            session.snapshot()
        );
        session.expect_screen_for("PolyOrch TUI", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_suspend_resume_sigterm_while_stopped() {
        let ws = fs_workspace("suspend-term");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.send("\x1a");
        assert!(wait_stopped(&session, Duration::from_secs(5)));
        assert_eq!(unsafe { libc::kill(session.pid as i32, libc::SIGTERM) }, 0);
        assert_eq!(unsafe { libc::kill(session.pid as i32, libc::SIGCONT) }, 0);
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(1), "screen:\n{}", session.screen());
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave");
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_suspend_running_refused() {
        let (ws, _) = python_workspace("suspend-running", "");
        let body = basic_uv_script(&ws);
        write_executable(&ws.join("fakebin/uv"), &body);
        let path_env = format!(
            "{}:{}",
            ws.join("fakebin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path_env.as_str())]);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("b");
        let pid = wait_pid_file(&ws.join("uv.pid"), Duration::from_secs(10));
        session.send("\x1a");
        session.expect_screen_for(
            "cannot suspend while execution is running; cancel first",
            Duration::from_secs(5),
        );
        let mut stop_status = 0;
        let rc = unsafe {
            libc::waitpid(
                session.pid as i32,
                &mut stop_status,
                libc::WUNTRACED | libc::WNOHANG,
            )
        };
        assert_eq!(rc, 0, "TUI stopped while execution was running");
        session.send("x");
        session.expect_screen_for("cancelled", Duration::from_secs(10));
        assert!(wait_pid_gone(pid, Duration::from_secs(5)));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_ide_layout_navigation_preview_mouse_and_toggles() {
        let ws = fs_workspace("ide-pty-nav");
        fs::write(ws.join(".hidden"), "h").unwrap();
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        for token in [
            "Workspace",
            "Files",
            "Details",
            "Logs (0 lines)",
            "edit:off  all:off  zoom:none",
        ] {
            session.expect_screen_for(token, Duration::from_secs(5));
        }
        let panes = ide_rect(100, 30, "Workspace", IdeState::normal());
        let files_inner = ide_inner(panes[1]);
        // Click first Files row (alpha.toml) then open preview with Enter.
        session.send(&mouse_down(files_inner.0 + 2, files_inner.1));
        session.send(&mouse_up(files_inner.0 + 2, files_inner.1));
        session.send("\r");
        session.expect_screen_for(
            &format!("Preview:{}alpha.toml", oracle_guard_sep()),
            Duration::from_secs(5),
        );
        session.expect_screen_for("PolyOrch", Duration::from_secs(5));
        session.send("\x1b");
        session.expect_screen_for("▸ Files", Duration::from_secs(5));
        // Ctrl-E toggles edit gate, a Show all reveals dotfiles.
        session.send("\x05");
        session.expect_screen_for("edit:on", Duration::from_secs(5));
        session.send("a");
        session.expect_screen_for("all:on", Duration::from_secs(5));
        session.expect_screen_for(".hidden", Duration::from_secs(5));
        // Workspace title collapse button -> one-line stub; click stub expands.
        let (wx, wy) = ide_title_button(panes[0], true, true);
        session.send(&mouse_down(wx, wy));
        session.send(&mouse_up(wx, wy));
        session.expect_screen_for("Workspace [collapsed]", Duration::from_secs(5));
        session.send(&mouse_down(2, panes[0].1));
        session.send(&mouse_up(2, panes[0].1));
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        // Files title collapse button -> bottom stub; click stub expands.
        let (fx, fy) = ide_title_button(panes[1], true, true);
        session.send(&mouse_down(fx, fy));
        session.send(&mouse_up(fx, fy));
        session.expect_screen_for("Files [collapsed]", Duration::from_secs(5));
        let files_stub_y = panes[1].1 + panes[1].3 - 1;
        session.send(&mouse_down(2, files_stub_y));
        session.send(&mouse_up(2, files_stub_y));
        session.expect_screen_for("alpha.toml", Duration::from_secs(5));
        // Logs title collapse button -> bottom stub; click stub expands.
        let (lx, ly) = ide_title_button(panes[3], true, true);
        session.send(&mouse_down(lx, ly));
        session.send(&mouse_up(lx, ly));
        session.expect_screen_for("Logs (0 lines) [collapsed]", Duration::from_secs(5));
        let logs_stub_y = panes[3].1 + panes[3].3 - 1;
        session.send(&mouse_down(panes[3].0 + 2, logs_stub_y));
        session.send(&mouse_up(panes[3].0 + 2, logs_stub_y));
        session.expect_screen_for("Logs (0 lines) [follow]", Duration::from_secs(5));
        // z key zooms focused Logs; restore, then Main zoom title button toggles zoom.
        session.send("z");
        session.expect_screen_for("zoom:Logs", Duration::from_secs(5));
        session.send("z");
        session.expect_screen_for("zoom:none", Duration::from_secs(5));
        let (mx, my) = ide_title_button(panes[2], false, false);
        session.send(&mouse_down(mx, my));
        session.send(&mouse_up(mx, my));
        session.expect_screen_for("zoom:Main", Duration::from_secs(5));
        session.send("z");
        session.expect_screen_for("zoom:none", Duration::from_secs(5));
        // Collapse both sidebar panes -> rail; click F restores Files.
        let (wx, wy) = ide_title_button(panes[0], true, true);
        session.send(&mouse_down(wx, wy));
        session.send(&mouse_up(wx, wy));
        session.expect_screen_for("collapsed Workspace", Duration::from_secs(5));
        session.send("h");
        session.expect_screen_for("collapsed Files", Duration::from_secs(5));
        session.send(&mouse_down(0, panes[0].1 + 2));
        session.send(&mouse_up(0, panes[0].1 + 2));
        session.expect_screen_for("alpha.toml", Duration::from_secs(5));
        // Expand the remaining Workspace stub and verify wheel keeps Main focus.
        session.send(&mouse_down(2, panes[0].1));
        session.send(&mouse_up(2, panes[0].1));
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        let panes_now = ide_rect(100, 30, "Main", IdeState::normal());
        let main_inner = ide_inner(panes_now[2]);
        session.send(&mouse_down(main_inner.0 + 2, main_inner.1 + 1));
        session.send(&mouse_up(main_inner.0 + 2, main_inner.1 + 1));
        session.expect_screen_for(
            &format!("▸ Preview:{}alpha.toml", oracle_guard_sep()),
            Duration::from_secs(5),
        );
        let logs_inner = ide_inner(panes_now[3]);
        session.send(&wheel_down(logs_inner.0 + 2, logs_inner.1 + 2));
        session.expect_screen_for(
            &format!("▸ Preview:{}alpha.toml", oracle_guard_sep()),
            Duration::from_secs(5),
        );
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_files_mouse_expand_collapse() {
        let ws = fs_workspace("ide-pty-files-mouse");
        fs::create_dir_all(ws.join("sub")).unwrap();
        fs::write(ws.join("sub/inside.txt"), "inside").unwrap();
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Files", Duration::from_secs(5));
        session.expect_screen_for("sub", Duration::from_secs(5));
        let panes = ide_rect(100, 30, "Workspace", IdeState::normal());
        let files_inner = ide_inner(panes[1]);
        // Click the first Files row (`sub`) to expand it.
        session.send(&mouse_down(files_inner.0 + 2, files_inner.1));
        session.send(&mouse_up(files_inner.0 + 2, files_inner.1));
        session.expect_screen_for("inside.txt", Duration::from_secs(5));
        // Click the same directory row again to collapse it.
        session.send(&mouse_down(files_inner.0 + 2, files_inner.1));
        session.send(&mouse_up(files_inner.0 + 2, files_inner.1));
        session.expect_screen_not_for("inside.txt", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_files_double_click_opens_preview_in_main() {
        let ws = fs_workspace("ide-pty-files-dblclick");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Files", Duration::from_secs(5));
        session.expect_screen_for("alpha.toml", Duration::from_secs(5));
        let panes = ide_rect(100, 30, "Workspace", IdeState::normal());
        let files_inner = ide_inner(panes[1]);
        let x = files_inner.0 + 2;
        let y = files_inner.1;
        for _ in 0..2 {
            session.send(&mouse_down(x, y));
            session.send(&mouse_up(x, y));
        }
        session.expect_screen_for(
            &format!("▸ Preview:{}alpha.toml", oracle_guard_sep()),
            Duration::from_secs(5),
        );
        session.expect_screen_for("PolyOrch", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_details_actions_mouse_clean_and_keyboard_build() {
        let ws = fs_workspace("ide-pty-details-actions");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        for token in ["[C]", "[b]", "[t]", "[p]", "[r]", "[c]", "[i]", "[D]"] {
            session.expect_screen_for(token, Duration::from_secs(5));
        }
        let panes = ide_rect(100, 30, "Workspace", IdeState::normal());
        let main_inner = ide_inner(panes[2]);
        // Clean is the sixth compact button `[c]`: offsets start 0/4/8/12/16/20.
        let clean_x = main_inner.0 + 21;
        let bar_y = main_inner.1;
        session.send(&mouse_down(clean_x, bar_y));
        session.send(&mouse_up(clean_x, bar_y));
        session.expect_screen_for(
            "Clean target:alpha? Y/Enter confirm, N/Esc cancel",
            Duration::from_secs(5),
        );
        session.send("\x1b");
        session.expect_screen_not_for("Clean target:alpha?", Duration::from_secs(5));
        // Clicking the Details action focused Main; Right focuses Build, Esc clears
        // focus without leaving Main.
        session.expect_screen_for("▸ Details", Duration::from_secs(5));
        session.send("\x1b[C");
        session.send("\x1b");
        std::thread::sleep(Duration::from_millis(50));
        session.expect_screen_for("▸ Details", Duration::from_secs(5));
        session.send("\x1b[C");
        session.send("\x1b[C");
        std::thread::sleep(Duration::from_millis(20));
        session.send("\r");
        session.expect_screen_for("build target:alpha exited 0", Duration::from_secs(15));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_logs_actions_mouse_clear_wrap_and_focus() {
        let ws = fs_workspace("ide-pty-logs-actions");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        for token in [
            "[Clear l]",
            "[Follow f]",
            "[Wrap w]",
            "[Top g]",
            "[Bottom G]",
        ] {
            session.expect_screen_for(token, Duration::from_secs(5));
        }
        session.send("b");
        session.expect_screen_for("build target:alpha exited 0", Duration::from_secs(15));
        assert!(ws.join(".polyorch/runs").is_dir());
        let runs_before = fs::read_dir(ws.join(".polyorch/runs")).unwrap().count();
        assert!(runs_before > 0);
        let panes = ide_rect(100, 30, "Workspace", IdeState::normal());
        let logs_inner = ide_inner(panes[3]);
        // Full Logs bar offsets: Clear 0, Follow 10, Wrap 21, Top 30, Bottom 38.
        session.send(&mouse_down(logs_inner.0 + 23, logs_inner.1));
        session.send(&mouse_up(logs_inner.0 + 23, logs_inner.1));
        session.expect_screen_for("log wrap off", Duration::from_secs(5));
        session.expect_screen_for("[nowrap]", Duration::from_secs(5));
        session.send(&mouse_down(logs_inner.0 + 2, logs_inner.1));
        session.send(&mouse_up(logs_inner.0 + 2, logs_inner.1));
        session.expect_screen_for("logs cleared", Duration::from_secs(5));
        session.expect_screen_for("Logs (0 lines)", Duration::from_secs(5));
        assert_eq!(
            fs::read_dir(ws.join(".polyorch/runs")).unwrap().count(),
            runs_before,
            "clear logs must not delete run artifacts"
        );
        // Clicking Clear focused the disabled Clear button; Enter reports the
        // disabled reason, Esc clears focus without leaving Logs.
        session.send("\r");
        session.expect_screen_for("action disabled: no logs to clear", Duration::from_secs(5));
        session.send("\x1b");
        session.expect_screen_for("▸ Logs", Duration::from_secs(5));
        session.send("w");
        session.expect_screen_for("log wrap on", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_target_actions_group_keyboard_mouse_and_capability() {
        let ws = fs_workspace("ide-pty-target-actions");
        fs::write(
            ws.join("alpha.toml"),
            "[build]\ncommand = [\"/bin/sh\", \"-c\", \"printf alpha > alpha.txt\"]\n",
        )
        .unwrap();
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.expect_screen_for("selector: target:alpha", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("Actions", Duration::from_secs(5));
        session.send("j");
        session.send("\r");
        session.expect_screen_for("Test t (disabled", Duration::from_secs(5));
        session.expect_screen_for("Build b", Duration::from_secs(5));
        // Actions group -> Configure -> Build -> Test; Enter reports disabled reason.
        for _ in 0..3 {
            session.send("j");
            std::thread::sleep(Duration::from_millis(30));
        }
        session.send("\r");
        session.expect_screen_for(
            "action disabled: adapter does not support verb `test`",
            Duration::from_secs(5),
        );
        // Up to Build; Enter runs target:alpha#build.
        session.send("k");
        session.send("\r");
        session.expect_screen_for("build target:alpha exited 0", Duration::from_secs(15));
        // Collapse alpha, expand beta Actions, click Test row (screen row 11 -> mouse y=10).
        session.send("kkk");
        session.send("\r");
        session.send("j");
        session.send("\r");
        session.send("j");
        session.send("\r");
        session.expect_screen_for("Clean c", Duration::from_secs(5));
        session.send(&mouse_down(7, 10));
        session.send(&mouse_up(7, 10));
        session.expect_screen_for("test target:beta exited 0", Duration::from_secs(15));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_install_prefix_capability_disabled_and_enabled() {
        let ws = temp_ws("ide-pty-install-prefix");
        write_fs_workspace(&ws);
        fs::write(
            ws.join("alpha.toml"),
            "[build]\ncommand = [\"/bin/sh\", \"-c\", \"printf alpha > alpha.txt\"]\n[install]\ncommand = [\"/bin/sh\", \"-c\", \"printf installed > installed.txt\"]\n",
        )
        .unwrap();
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.resize(180, 40);
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.send("\r");
        session.send("j");
        session.send("\r");
        session.expect_screen_for("Install i (disabled:", Duration::from_secs(5));
        session.send("i");
        session.expect_screen_for(
            "action disabled: install prefix is not configured: pass --prefix",
            Duration::from_secs(5),
        );
        assert!(!ws.join("installed.txt").exists());
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());

        let mut enabled = spawn_tui(&ws, &["tui", "--prefix", "dist/install"], &[]);
        enabled.resize(180, 40);
        enabled.expect_screen_for("Targets (2)", Duration::from_secs(5));
        enabled.send("\r");
        enabled.send("j");
        enabled.send("\r");
        enabled.expect_screen_for("Install i", Duration::from_secs(5));
        enabled.send("i");
        enabled.expect_screen_for("install target:alpha exited 0", Duration::from_secs(15));
        assert!(ws.join("installed.txt").is_file());
        enabled.send("q");
        let status = enabled.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", enabled.screen());
        assert!(enabled.termios_restored());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_install_overwrite_modal_cancel_and_confirm_worker_boundary() {
        let ws = temp_ws("ide-pty-install-overwrite");
        let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap();
        copy_dir(
            &repo.join("tests/fixtures/workspace-min/native"),
            &ws.join("native"),
        );
        fs::write(
            ws.join("polyorch.toml"),
            r#"[workspace]
name = "pty-install-overwrite"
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

[targets.cpp_core.actions.install]
prefix = "dist/install/cpp"
"#,
        )
        .unwrap();
        fs::create_dir_all(ws.join("dist/install/cpp")).unwrap();
        fs::write(ws.join("dist/install/cpp/user.txt"), "user").unwrap();

        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.resize(180, 40);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("\r");
        session.send("j");
        session.send("\r");
        session.expect_screen_for("Install i", Duration::from_secs(5));
        session.send("i");
        session.expect_screen_for("Replace install prefix", Duration::from_secs(5));
        assert_eq!(
            fs::read_to_string(ws.join("dist/install/cpp/user.txt")).unwrap(),
            "user"
        );
        session.send("n");
        session.expect_screen_for("install replacement cancelled", Duration::from_secs(5));
        assert_eq!(
            fs::read_to_string(ws.join("dist/install/cpp/user.txt")).unwrap(),
            "user"
        );
        assert!(
            !ws.join(".polyorch/runs").exists()
                || fs::read_dir(ws.join(".polyorch/runs"))
                    .unwrap()
                    .next()
                    .is_none(),
            "cancel must not spawn a worker run"
        );
        session.send("i");
        session.expect_screen_for("Replace install prefix", Duration::from_secs(5));
        session.send("y");
        session.expect_screen_for("install target:cpp_core exited 0", Duration::from_secs(30));
        assert!(ws.join("dist/install/cpp/include/engine.h").is_file());
        assert!(!ws.join("dist/install/cpp/user.txt").exists());
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_release_warning_and_stderr_log_projection() {
        let ws = fs_workspace("ide-pty-log-projection");
        fs::write(
            ws.join("alpha.toml"),
            "[build]\ncommand = [\"/bin/sh\", \"-c\", \"echo stderr-canary-line >&2; printf alpha > alpha.txt\"]\n[test]\ncommand = [\"/bin/true\"]\n[pack]\ncommand = [\"/bin/true\"]\n[run]\ncommand = [\"/bin/true\"]\n[clean]\ncommand = [\"/bin/true\"]\n",
        )
        .unwrap();
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.resize(160, 45);
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.send("b");
        session.expect_screen_for("build target:alpha exited 0", Duration::from_secs(20));
        session.expect_screen_for("POLYORCH_RELEASE_NO_GIT", Duration::from_secs(5));
        session.expect_screen_for("warning", Duration::from_secs(5));
        session.expect_screen_for("stderr-canary-line", Duration::from_secs(5));
        let screen = session.screen();
        assert!(
            screen
                .lines()
                .any(|line| line.contains("diagnostic warning")),
            "release warning must render with warning token:\n{screen}"
        );
        assert!(
            !screen.lines().any(|line| line.contains("diagnostic error")),
            "warning rendered as error:\n{screen}"
        );
        assert!(
            screen.lines().any(|line| {
                line.contains("log alpha")
                    && line.contains("stderr")
                    && line.contains("stderr-canary-line")
            }),
            "child stderr stream row missing:\n{screen}"
        );
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_prerequisite_failure_renders_install_skipped() {
        let ws = temp_ws("ide-pty-prereq-skip");
        fs::write(
            ws.join("polyorch.toml"),
            r#"[workspace]
name = "pty-prereq-skip"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[targets.tool]
adapter = "process"
manifest = "tool.toml"

[targets.tool.actions.install]
prefix = "dist/install"
requires = ["pack"]
"#,
        )
        .unwrap();
        fs::write(
            ws.join("tool.toml"),
            "[pack]\ncommand = [\"/bin/sh\", \"-c\", \"exit 7\"]\n[install]\ncommand = [\"/bin/sh\", \"-c\", \"printf installed > installed.txt\"]\n",
        )
        .unwrap();
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("\r");
        session.send("j");
        session.send("\r");
        session.expect_screen_for("Install i", Duration::from_secs(5));
        session.send("i");
        session.expect_screen_for("install target:tool exited 1", Duration::from_secs(15));
        session.expect_screen_for("Install i [skipped", Duration::from_secs(5));
        session.expect_screen_not_for("Install i [failed", Duration::from_secs(1));
        assert!(!ws.join("installed.txt").exists());
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_edit_save_new_rename_delete_and_unsaved_guard() {
        let ws = fs_workspace("ide-pty-edit");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Files", Duration::from_secs(5));
        session.send("\x05");
        session.expect_screen_for("edit:on", Duration::from_secs(5));
        session.send("\t");
        session.expect_screen_for("▸ Files", Duration::from_secs(5));
        // New file draft: Enter name, type text, Esc guard, save then exit.
        session.send("n");
        session.expect_screen_for("new file in", Duration::from_secs(5));
        session.send("note.txt\r");
        session.expect_screen_for(
            &format!("Edit:{}{}", oracle_guard_sep(), "note.txt"),
            Duration::from_secs(5),
        );
        assert!(!ws.join("note.txt").exists(), "draft created file early");
        session.send("hello");
        session.send("\x1b");
        session.expect_screen_for("unsaved changes", Duration::from_secs(5));
        session.send("s");
        session.expect_screen_for("saved note.txt", Duration::from_secs(5));
        assert!(wait_for_file(&ws.join("note.txt"), Duration::from_secs(3)));
        assert_eq!(fs::read_to_string(ws.join("note.txt")).unwrap(), "hello");
        // Discard new draft leaves no file.
        let panes = ide_rect(100, 30, "Main", IdeState::normal());
        let files_title_y = panes[1].1 + 1;
        session.send(&mouse_down(panes[1].0 + 2, files_title_y));
        session.send(&mouse_up(panes[1].0 + 2, files_title_y));
        session.send("n");
        session.send("note2.txt\r");
        session.expect_screen_for(
            &format!("Edit:{}{}", oracle_guard_sep(), "note2.txt"),
            Duration::from_secs(5),
        );
        session.send("x\x1b");
        session.expect_screen_for("unsaved changes", Duration::from_secs(5));
        session.send("d");
        session.expect_screen_not_for("unsaved changes", Duration::from_secs(5));
        assert!(!ws.join("note2.txt").exists());
        // Rename note.txt via filter then F2.
        session.send(&mouse_down(panes[1].0 + 2, files_title_y));
        session.send(&mouse_up(panes[1].0 + 2, files_title_y));
        session.send("/");
        session.send("note.txt\r");
        session.send("\x1bOQ");
        session.expect_screen_for("rename note.txt to:", Duration::from_secs(5));
        session.send("renamed.txt\r");
        session.expect_screen_for("renamed to renamed.txt", Duration::from_secs(5));
        assert!(wait_for_file(
            &ws.join("renamed.txt"),
            Duration::from_secs(3)
        ));
        assert!(!ws.join("note.txt").exists());
        // Delete renamed file after confirmation.
        session.send("/");
        session.send("\x15renamed.txt\r");
        session.send("\x1b[3~");
        session.expect_screen_for("delete renamed.txt?", Duration::from_secs(5));
        session.send("y");
        session.expect_screen_for("deleted renamed.txt", Duration::from_secs(5));
        assert!(!ws.join("renamed.txt").exists());
        // Unsaved guard with Ctrl-C cancel then discard.
        session.send("/");
        session.send("\x15beta.toml\r");
        session.send("e");
        session.expect_screen_for(
            &format!("Edit:{}{}", oracle_guard_sep(), "beta.toml"),
            Duration::from_secs(5),
        );
        session.send("x");
        session.send("\x03");
        session.expect_screen_for("unsaved changes", Duration::from_secs(5));
        session.send("\x1b");
        session.expect_screen_not_for("unsaved changes", Duration::from_secs(5));
        session.send("\x1b");
        session.expect_screen_for("unsaved changes", Duration::from_secs(5));
        session.send("d");
        session.expect_screen_not_for("unsaved changes", Duration::from_secs(5));
        assert_eq!(
            fs::read_to_string(ws.join("beta.toml")).unwrap(),
            "[build]\ncommand = [\"/bin/sh\", \"-c\", \"printf beta > beta.txt\"]\n[test]\ncommand = [\"/bin/true\"]\n[pack]\ncommand = [\"/bin/true\"]\n[run]\ncommand = [\"/bin/true\"]\n[clean]\ncommand = [\"/bin/true\"]\n"
        );
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_frozen_edit_lock_and_no_mouse_tiny_modal_fallback() {
        let ws = fs_workspace("ide-pty-frozen");
        let mut session = spawn_tui(&ws, &["tui", "--frozen"], &[]);
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.expect_screen_for("edit:off", Duration::from_secs(5));
        session.send("\x05");
        session.expect_screen_for("editing disabled in this mode", Duration::from_secs(5));
        session.send("\t");
        session.expect_screen_for("▸ Files", Duration::from_secs(5));
        session.send("e");
        session.expect_screen_for("editing disabled in this mode", Duration::from_secs(5));
        session.expect_screen_not_for(
            &format!("Edit:{}alpha.toml", oracle_guard_sep()),
            Duration::from_secs(2),
        );
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let _ = fs::remove_dir_all(&ws);

        let ws = fs_workspace("ide-pty-tiny");
        let mut session = spawn_tui(&ws, &["tui", "--no-mouse"], &[]);
        session.expect_screen_for("mouse:off (--no-mouse)", Duration::from_secs(5));
        session.send("\x05");
        session.send("\t");
        session.expect_screen_for("▸ Files", Duration::from_secs(5));
        session.send("\x1b[3~");
        session.expect_screen_for("delete alpha.toml?", Duration::from_secs(5));
        session.resize(20, 4);
        session.expect_screen_for("delete alpha.toml?", Duration::from_secs(5));
        session.expect_screen_not_for("Confirm", Duration::from_secs(2));
        session.send("n");
        session.expect_screen_not_for("delete alpha.toml?", Duration::from_secs(5));
        assert!(ws.join("alpha.toml").exists());
        session.resize(100, 30);
        session.expect_screen_for("Tab focus", Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(50));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_resize_ide_compact_back_focus_and_single_tab_cycle() {
        let ws = fs_workspace("ide-pty-resize");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("┌Files", Duration::from_secs(5));
        session.expect_screen_for("Logs (0 lines)", Duration::from_secs(5));
        session.resize(70, 20);
        session.expect_screen_not_for("┌Files", Duration::from_secs(5));
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.send("\t");
        session.expect_screen_for("Files [2/4]", Duration::from_secs(5));
        session.expect_screen_for("Back", Duration::from_secs(5));
        session.send("\t");
        session.expect_screen_for("▸ Details", Duration::from_secs(5));
        session.send("\t");
        session.expect_screen_for("▸ Logs (0 lines)", Duration::from_secs(5));
        session.send("\x1b[Z");
        session.expect_screen_for("▸ Details", Duration::from_secs(5));
        session.send("z");
        session.expect_screen_for(
            "action disabled: layout controls require",
            Duration::from_secs(5),
        );
        session.resize(40, 10);
        session.expect_screen_for("Details", Duration::from_secs(5));
        for _ in 0..4 {
            session.send("\t");
            session.expect_screen_for("PolyOrch TUI", Duration::from_secs(5));
        }
        session.resize(100, 30);
        session.expect_screen_for("┌Files", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_narrow_files_focus_footer_toggle_and_edit_entry() {
        let ws = fs_workspace("ide-pty-narrow-files");
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.resize(80, 24);
        session.expect_screen_for("Files", Duration::from_secs(5));
        session.send(&mouse_down(6, 23));
        session.send(&mouse_up(6, 23));
        session.expect_screen_for("Files [2/4]", Duration::from_secs(5));
        session.expect_screen_for("alpha.toml", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for(
            &format!("Preview:{}alpha.toml", oracle_guard_sep()),
            Duration::from_secs(5),
        );
        session.send(&mouse_down(6, 23));
        session.send(&mouse_up(6, 23));
        session.expect_screen_for("Files [2/4]", Duration::from_secs(5));
        session.send(&mouse_down(6, 23));
        session.send(&mouse_up(6, 23));
        session.expect_screen_for(
            &format!("Preview:{}alpha.toml", oracle_guard_sep()),
            Duration::from_secs(5),
        );
        session.send("\x05");
        session.expect_screen_for("edit:on", Duration::from_secs(5));
        session.send("e");
        session.expect_screen_for(
            &format!("Edit:{}alpha.toml", oracle_guard_sep()),
            Duration::from_secs(5),
        );
        session.send("\x1b");
        session.expect_screen_for(
            &format!("Preview:{}alpha.toml", oracle_guard_sep()),
            Duration::from_secs(5),
        );
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_relative_and_symlinked_manifest_root() {
        let ws = fs_workspace("ide-pty-root");
        let subdir = ws.join("sub");
        fs::create_dir_all(&subdir).unwrap();
        std::os::unix::fs::symlink(ws.join("polyorch.toml"), ws.join("link.toml")).unwrap();
        let bin = Path::new(env!("CARGO_BIN_EXE_polyorch"));
        let mut session = spawn_program(
            bin,
            &subdir,
            &["tui", "--manifest", "../polyorch.toml"],
            &[],
        );
        session.expect_screen_for("Files", Duration::from_secs(5));
        session.expect_screen_for("alpha.toml", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let _ = fs::remove_dir_all(&ws);

        let ws = fs_workspace("ide-pty-root-link");
        std::os::unix::fs::symlink(ws.join("polyorch.toml"), ws.join("link.toml")).unwrap();
        let mut session = spawn_tui(&ws, &["tui", "--manifest", "link.toml"], &[]);
        session.expect_screen_for("Files", Duration::from_secs(5));
        session.expect_screen_for("alpha.toml", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let _ = fs::remove_dir_all(&ws);
    }
    #[test]
    fn tty_fullscreen_deps_install_action_stream_and_cancel() {
        let ws = temp_ws("ide-pty-deps-action");
        fs::write(
            ws.join("alpha.toml"),
            "[build]\ncommand = [\"/bin/true\"]\n",
        )
        .unwrap();
        fs::write(
            ws.join("vcpkg.json"),
            r#"{"name":"acme","version-string":"1.0.0","builtin-baseline":"0000000000000000000000000000000000000000","dependencies":[]}"#,
        )
        .unwrap();
        fs::write(
            ws.join("polyorch.toml"),
            r#"[workspace]
name = "deps-tui"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "sys"
exec = "host"

[env.sys]
provider = "system"

[exec.host]
provider = "host"

[targets.alpha]
adapter = "process"
manifest = "alpha.toml"
deps = "vp"

[deps.vp]
provider = "vcpkg"
manifest = "vcpkg.json"
triplet = "x64-linux"
"#,
        )
        .unwrap();
        let fakebin = ws.join("fakebin");
        write_executable(
            &fakebin.join("vcpkg"),
            "#!/bin/sh\nprintf 'dep-stream-start\\n'\n/bin/sleep 5\nroot=''\nfor arg in \"$@\"; do case \"$arg\" in --x-install-root=*) root=\"${arg#--x-install-root=}\";; esac; done\n[ -n \"$root\" ] && /bin/mkdir -p \"$root/vcpkg\" \"$root/x64-linux\" && echo ok > \"$root/vcpkg/status\" && echo ok > \"$root/x64-linux/.installed\"\nprintf 'dep-stream-end\\n'\nexit 0\n",
        );
        fs::write(fakebin.join(".vcpkg-root"), b"").unwrap();
        let path = format!(
            "{}:{}",
            fakebin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path.as_str())]);
        session.resize(160, 40);
        session.expect_screen_for("Dependencies (1)", Duration::from_secs(5));
        session.send("\x1b[F");
        session.expect_screen_for("selector: exec:host", Duration::from_secs(5));
        session.send("kk");
        session.expect_screen_for("selector: deps:vp", Duration::from_secs(5));
        session.expect_screen_for("[Install i]", Duration::from_secs(5));
        session.expect_screen_for("[Verify v]", Duration::from_secs(5));
        session.send("i");
        session.expect_screen_for("running deps-install vp", Duration::from_secs(5));
        session.expect_screen_for("task deps-vp start", Duration::from_secs(5));
        session.expect_screen_for(
            "log deps-vp stdout: dep-stream-start",
            Duration::from_secs(5),
        );
        session.send("x");
        session.expect_screen_for("deps-install vp cancelled", Duration::from_secs(10));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave");
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }
    #[test]
    fn tty_fullscreen_env_activate_and_reset_session_override() {
        let ws = temp_ws("ide-pty-env-session");
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/workspace-min");
        fs::copy(fixture.join("pixi.toml"), ws.join("pixi.toml")).unwrap();
        fs::copy(fixture.join("pixi.lock"), ws.join("pixi.lock")).unwrap();
        fs::write(
            ws.join("alpha.toml"),
            "[build]\ncommand = [\"/bin/true\"]\n",
        )
        .unwrap();
        fs::write(
            ws.join("polyorch.toml"),
            r#"[workspace]
name = "env-session"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "sys"
toolchain = "sys"
exec = "host"

[env.pixi]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[env.sys]
provider = "system"

[exec.host]
provider = "host"

[targets.alpha]
adapter = "process"
manifest = "alpha.toml"
"#,
        )
        .unwrap();
        let config_before = fs::read(ws.join("polyorch.toml")).unwrap();
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("Environments (2)", Duration::from_secs(5));
        for _ in 0..3 {
            session.send("j");
        }
        session.expect_screen_for("selector: env:pixi", Duration::from_secs(5));
        session.expect_screen_for("[Activate a]", Duration::from_secs(5));
        session.send("a");
        session.expect_screen_for(
            "environment activated: pixi (session override)",
            Duration::from_secs(5),
        );
        session.expect_screen_for("session override: pixi", Duration::from_secs(5));
        session.expect_screen_for("pixi [active]", Duration::from_secs(5));
        session.expect_screen_for("[Reset d]", Duration::from_secs(5));
        session.send("d");
        session.expect_screen_for(
            "environment reset to startup default",
            Duration::from_secs(5),
        );
        assert!(
            !session.wait_screen_for("session override: pixi", Duration::from_millis(200)),
            "session override marker persisted after reset; screen:\n{}",
            session.screen()
        );
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave");
        assert!(session.termios_restored(), "termios not restored");
        assert_eq!(fs::read(ws.join("polyorch.toml")).unwrap(), config_before);
        assert!(!ws.join("polyorch.lock").exists());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_build_streams_deps_logs_live() {
        let ws = temp_ws("ide-pty-build-deps-live");
        fs::write(
            ws.join("alpha.toml"),
            "[build]\ncommand = [\"/bin/true\"]\n",
        )
        .unwrap();
        fs::write(
            ws.join("vcpkg.json"),
            r#"{"name":"acme","version-string":"1.0.0","builtin-baseline":"0000000000000000000000000000000000000000","dependencies":[]}"#,
        )
        .unwrap();
        fs::write(
            ws.join("polyorch.toml"),
            r#"[workspace]
name = "deps-build-live"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "sys"
exec = "host"

[env.sys]
provider = "system"

[exec.host]
provider = "host"

[targets.alpha]
adapter = "process"
manifest = "alpha.toml"
deps = "vp"

[deps.vp]
provider = "vcpkg"
manifest = "vcpkg.json"
triplet = "x64-linux"
"#,
        )
        .unwrap();
        let fakebin = ws.join("fakebin");
        write_executable(
            &fakebin.join("vcpkg"),
            "#!/bin/sh\nprintf 'dep-live-start\\n'\n/bin/sleep 5\nroot=''\nfor arg in \"$@\"; do case \"$arg\" in --x-install-root=*) root=\"${arg#--x-install-root=}\";; esac; done\n[ -n \"$root\" ] && /bin/mkdir -p \"$root/vcpkg\" \"$root/x64-linux\" && echo ok > \"$root/vcpkg/status\" && echo ok > \"$root/x64-linux/.installed\"\nprintf 'dep-live-end\\n'\nexit 0\n",
        );
        fs::write(fakebin.join(".vcpkg-root"), b"").unwrap();
        let path = format!(
            "{}:{}",
            fakebin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path.as_str())]);
        session.resize(160, 40);
        session.expect_screen_for("selector: target:alpha", Duration::from_secs(5));
        session.send("b");
        session.expect_screen_for("running build target:alpha", Duration::from_secs(5));
        session.expect_screen_for("task deps-vp start", Duration::from_secs(5));
        session.expect_screen_for("log deps-vp stdout: dep-live-start", Duration::from_secs(5));
        session.send("x");
        session.expect_screen_for("build target:alpha cancelled", Duration::from_secs(10));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let raw = session.snapshot();
        assert!(raw.contains("\x1b[?1049l"), "missing alt leave");
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    fn process_build_manifest(script: &str) -> String {
        format!(
            "[build]\ncommand = [\"/bin/sh\", \"-c\", {}]\noutputs = []\n",
            serde_json::to_string(script).unwrap()
        )
    }

    #[test]
    fn tty_live_task_output_appears_in_open_block_before_exit() {
        let ws = process_workspace(
            "ide-pty-live-sentinel",
            "live",
            &process_build_manifest(
                "printf 'live-sentinel-one\\n'; while [ ! -f go.flag ]; do /bin/sleep 0.02; done; printf 'live-sentinel-two\\n'",
            ),
            "",
            "",
        );
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.resize(160, 40);
        session.expect_screen_for("selector: target:live", Duration::from_secs(5));
        session.send("b");
        session.expect_screen_for("live-sentinel-one", Duration::from_secs(10));
        let screen = session.screen();
        assert!(screen.contains("┌ task live#build start"), "{screen}");
        assert!(
            !screen.contains("task live#build success"),
            "task finished before sentinel was released:\n{screen}"
        );
        fs::write(ws.join("go.flag"), b"go").unwrap();
        session.expect_screen_for("live-sentinel-two", Duration::from_secs(10));
        session.expect_screen_for("task live#build success", Duration::from_secs(10));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_live_blocks_survive_scroll_follow_resize_and_cancel() {
        let ws = process_workspace(
            "ide-pty-live-scroll",
            "live",
            &process_build_manifest(
                "i=0; while [ $i -lt 60 ]; do printf 'live-scroll-line-%s\\n' \"$i\"; i=$((i+1)); done; echo ready > ready.flag; /bin/sleep 30",
            ),
            "",
            "",
        );
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.resize(160, 40);
        session.expect_screen_for("selector: target:live", Duration::from_secs(5));
        session.send("b");
        session.expect_screen_for("live-scroll-line-", Duration::from_secs(10));
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ws.join("ready.flag").exists() {
            assert!(Instant::now() < deadline, "script never reached sleep");
            std::thread::sleep(Duration::from_millis(20));
        }
        session.send("\t\t\t");
        session.expect_screen_for("▸ Logs", Duration::from_secs(5));
        session.send("w");
        session.expect_screen_for("log wrap", Duration::from_secs(5));
        session.send("g");
        session.expect_screen_for("live-scroll-line-0", Duration::from_secs(5));
        session.expect_screen_for("[paused]", Duration::from_secs(5));
        session.send("G");
        session.expect_screen_for("live-scroll-line-59", Duration::from_secs(5));
        session.expect_screen_for("[follow]", Duration::from_secs(5));
        session.resize(130, 32);
        session.expect_screen_for("live-scroll-line-59", Duration::from_secs(5));
        session.resize(160, 40);
        session.expect_screen_for("▸ Logs", Duration::from_secs(5));
        session.send("x");
        session.expect_screen_for("build target:live cancelled", Duration::from_secs(15));
        session.expect_screen_for("task live#build cancelled", Duration::from_secs(15));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_live_high_volume_output_stays_responsive() {
        let ws = process_workspace(
            "ide-pty-live-high-volume",
            "live",
            &process_build_manifest(
                "i=0; while [ $i -lt 20000 ]; do printf 'live-hv-line-%s\\n' \"$i\"; i=$((i+1)); done; printf done > hv.done",
            ),
            "",
            "",
        );
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.resize(160, 40);
        session.expect_screen_for("selector: target:live", Duration::from_secs(5));
        session.send("b");
        session.expect_screen_for("live-hv-line-", Duration::from_secs(10));
        session.expect_screen_for("task live#build success", Duration::from_secs(20));
        session.expect_screen_for("run success exitCode=0 tasks=", Duration::from_secs(10));
        let started = Instant::now();
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(
            started.elapsed() < Duration::from_secs(8),
            "high-volume live output blocked quit: {:?}",
            started.elapsed()
        );
        assert!(session.termios_restored());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_parallel_settings_cancel_no_write_and_worker_flags() {
        let ws = temp_ws("parallel-modal-pty");
        write_fs_workspace(&ws);
        let manifest = ws.join("polyorch.toml");
        let before = fs::read(&manifest).unwrap();
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("selector: target:alpha", Duration::from_secs(5));

        // Open Parallel settings, then Esc cancels without writing config.
        session.send("\x10");
        session.expect_screen_for("Actions (56/56)", Duration::from_secs(5));
        session.send("parallel");
        session.send("\r");
        session.expect_screen_for(
            "parallel settings: jobs[auto] workers[auto]",
            Duration::from_secs(5),
        );
        session.send("\x1b");
        session.expect_screen_not_for("parallel settings: jobs[", Duration::from_secs(5));
        assert_eq!(fs::read(&manifest).unwrap(), before);
        assert!(session.screen().contains("P:8/8") || session.screen().contains("P:"));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());

        // Reopen, set jobs=4/workers=2 with session-only override and run build.
        let mut session = spawn_tui(&ws, &["tui"], &[]);
        session.expect_screen_for("selector: target:alpha", Duration::from_secs(5));
        session.send("\x10");
        session.send("parallel");
        session.send("\r");
        session.expect_screen_for(
            "parallel settings: jobs[auto] workers[auto]",
            Duration::from_secs(5),
        );
        session.send("\x15");
        session.send("4");
        session.send("\t");
        session.send("\x15");
        session.send("2");
        session.send("\r");
        session.expect_screen_for(
            "parallel settings applied to this session: 4 jobs, 2 workers",
            Duration::from_secs(5),
        );
        session.expect_screen_for("P:4/2 session", Duration::from_secs(5));
        assert_eq!(fs::read(&manifest).unwrap(), before);
        session.send("b");
        session.expect_screen_for("task alpha#build success", Duration::from_secs(15));
        session.expect_screen_for("run success exitCode=0 tasks=", Duration::from_secs(10));
        // Worker received session override as CLI flags.
        let runs = ws.join(".polyorch/runs");
        let mut newest = None;
        for entry in fs::read_dir(&runs).unwrap() {
            let path = entry.unwrap().path();
            if path.join("events.ndjson").is_file() {
                newest = Some(path);
            }
        }
        let run_dir = newest.expect("run dir");
        let events = fs::read_to_string(run_dir.join("events.ndjson")).unwrap();
        let started: serde_json::Value = events
            .lines()
            .find_map(|line| {
                let v: serde_json::Value = serde_json::from_str(line).ok()?;
                (v["type"] == "runStarted").then_some(v)
            })
            .expect("runStarted event");
        assert_eq!(started["parallel"]["jobs"], 4, "{started}");
        assert_eq!(started["parallel"]["workers"], 2, "{started}");
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert_eq!(fs::read(&manifest).unwrap(), before);
        let _ = fs::remove_dir_all(&ws);
    }

    fn write_device_workspace(ws: &Path, adb_script: &str, emulator_script: &str) -> PathBuf {
        fs::write(
            ws.join("app.toml"),
            "[build]\ncommand = [\"/bin/true\"]\n[test]\ncommand = [\"/bin/true\"]\n[pack]\ncommand = [\"/bin/true\"]\n[run]\ncommand = [\"/bin/true\"]\n[clean]\ncommand = [\"/bin/true\"]\n",
        )
        .unwrap();
        fs::write(
            ws.join("polyorch.toml"),
            r#"[workspace]
name = "device-tui"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[devices.pixel_avd]
provider = "android"
kind = "emulator"
selector = { avd = "Pixel_8_API_35" }
timeout_secs = 1

[targets.app]
adapter = "process"
manifest = "app.toml"

[targets.app.device]
device = "pixel_avd"
artifact = { kind = "apk", verb = "build", ref = "artifact:app/app-debug.apk" }
app_id = "com.example.app"
activity = ".MainActivity"
"#,
        )
        .unwrap();
        fs::write(ws.join("app-debug.apk"), b"fake-apk").unwrap();
        let bin = ws.join("fakebin");
        write_executable(&bin.join("adb"), adb_script);
        write_executable(&bin.join("emulator"), emulator_script);
        bin
    }

    fn android_scripts(log: &Path) -> (String, String) {
        let log = shell_quote(log);
        let adb = format!(
            r#"#!/bin/sh
echo "adb $@" >> {log}
case "$*" in
  "devices -l") printf 'List of devices attached\nemulator-5554\tdevice product:sdk model:Pixel_8 device:emu\n' ;;
  "-s emulator-5554 emu avd name") printf 'Pixel_8_API_35\nOK\n' ;;
  "-s emulator-5554 shell getprop sys.boot_completed") printf '1\n' ;;
  "-s emulator-5554 emu kill") printf 'OK\n' ;;
  *"install -r"*) printf 'Success\n' ;;
  *"uninstall "*) printf 'Success\n' ;;
  *"am start"*) printf 'Starting: Intent\n' ;;
  *) exit 0 ;;
esac
"#
        );
        let emulator = format!(
            r#"#!/bin/sh
echo "emulator $@" >> {log}
case "$1" in
  -list-avds) printf 'Pixel_8_API_35\n' ;;
  *) exit 0 ;;
esac
"#
        );
        (adb, emulator)
    }

    #[test]
    fn tty_fullscreen_run_on_device_palette_executes_cli_and_renders_events() {
        let ws = temp_ws("device-run");
        let log = ws.join("calls.log");
        let (adb, emulator) = android_scripts(&log);
        let bin = write_device_workspace(&ws, &adb, &emulator);
        let path_env = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path_env.as_str())]);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.expect_screen_for("selector: target:app", Duration::from_secs(5));
        session.send("\x10");
        session.send("Run on device");
        session.expect_screen_for("Actions (1/56)", Duration::from_secs(5));
        session.expect_screen_for("Run on device", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("device-run target:app exited 0", Duration::from_secs(15));
        session.expect_screen_for("kind=device", Duration::from_secs(5));
        session.expect_screen_for("run success exitCode=0 tasks=3", Duration::from_secs(5));
        let calls = fs::read_to_string(&log).unwrap_or_default();
        assert!(calls.contains("adb -s emulator-5554 install -r"), "{calls}");
        assert!(
            calls.contains(
                "adb -s emulator-5554 shell am start -W -S -n com.example.app/.MainActivity"
            ),
            "{calls}"
        );
        let runs = ws.join(".polyorch/runs");
        let events = fs::read_dir(&runs)
            .unwrap()
            .flatten()
            .map(|entry| entry.path().join("events.ndjson"))
            .find(|path| path.is_file())
            .map(|path| fs::read_to_string(path).unwrap())
            .expect("device run record");
        assert!(events.contains("\"kind\":\"device\""), "{events}");
        assert!(events.contains("\"type\":\"runFinished\""), "{events}");
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(!ws.join("polyorch.lock").exists());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_run_on_device_cancel_stays_usable() {
        let ws = temp_ws("device-cancel");
        let log = ws.join("calls.log");
        let log_s = shell_quote(&log);
        let adb = format!(
            r#"#!/bin/sh
echo "adb $@" >> {log_s}
case "$*" in
  "devices -l") sleep 30 ;;
  *) exit 0 ;;
esac
"#
        );
        let emulator = "#!/bin/sh\nexit 0\n".to_string();
        let bin = write_device_workspace(&ws, &adb, &emulator);
        let path_env = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path_env.as_str())]);
        session.expect_screen_for("Targets (1)", Duration::from_secs(5));
        session.send("\x10");
        session.send("Run on device");
        session.expect_screen_for("Actions (1/56)", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("running device-run target:app", Duration::from_secs(5));
        session.send("x");
        session.expect_screen_for("cancelled", Duration::from_secs(10));
        session.expect_screen_for("PolyOrch TUI", Duration::from_secs(5));
        session.send("?");
        session.expect_screen_for("Keybindings", Duration::from_secs(5));
        session.send("?");
        session.expect_screen_not_for("Keybindings", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    fn write_device_ui_config(ws: &Path, default_device: Option<&str>, devices_extra: &str) {
        let device_line = default_device
            .map(|device| format!("device = \"{device}\"\n"))
            .unwrap_or_default();
        fs::write(
            ws.join("polyorch.toml"),
            format!(
                r#"[workspace]
name = "device-ui"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[devices.pixel_avd]
provider = "android"
kind = "emulator"
selector = {{ avd = "Pixel_8_API_35" }}
timeout_secs = 1
{devices_extra}
[targets.app]
adapter = "process"
manifest = "app.toml"

[targets.app.device]
{device_line}artifact = {{ kind = "apk", verb = "build", ref = "artifact:app/app-debug.apk" }}
app_id = "com.example.app"
activity = ".MainActivity"
"#
            ),
        )
        .unwrap();
    }

    const EXTRA_DEVICES: &str = r#"
[devices.tablet_avd]
provider = "android"
kind = "emulator"
selector = { avd = "Tablet_API_35" }
timeout_secs = 1

[devices.iphone_sim]
provider = "ios"
kind = "simulator"
selector = { match = { name = "iPhone 15", runtime = "iOS-17" } }
timeout_secs = 1
"#;

    #[test]
    fn tty_fullscreen_devices_chooser_refresh_scope_and_session_switch() {
        let ws = temp_ws("device-choice");
        let log = ws.join("calls.log");
        let (adb, emulator) = android_scripts(&log);
        let bin = write_device_workspace(&ws, &adb, &emulator);
        write_device_ui_config(&ws, None, EXTRA_DEVICES);
        let before = fs::read(ws.join("polyorch.toml")).unwrap();
        let path_env = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path_env.as_str())]);
        session.expect_screen_for("Devices (3)", Duration::from_secs(5));
        session.expect_screen_for("device:(not selected)", Duration::from_secs(5));
        session.expect_screen_for("? iphone_sim", Duration::from_secs(5));
        assert!(
            fs::read_to_string(&log).unwrap_or_default().is_empty(),
            "TUI startup must not query device tools"
        );

        // Workspace refresh outside device context never queries devices.
        session.send("\x12");
        session.expect_screen_for("refreshed", Duration::from_secs(5));
        assert!(
            fs::read_to_string(&log).unwrap_or_default().is_empty(),
            "workspace refresh must not query device tools"
        );

        // No effective device: app action opens explicit chooser.
        session.send("\x10");
        session.send("Run on device");
        session.expect_screen_for("Actions (1/56)", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("Select device for app", Duration::from_secs(5));
        session.expect_screen_for("iphone_sim", Duration::from_secs(5));
        session.expect_screen_for("(disabled: artifact mismatch)", Duration::from_secs(5));
        session.expect_screen_for("(selected)", Duration::from_secs(5));
        assert!(
            !fs::read_to_string(&log).unwrap_or_default().is_empty(),
            "opening chooser performs explicit device query"
        );
        session.send("\r");
        session.expect_screen_for("device-run target:app exited 0", Duration::from_secs(15));
        session.expect_screen_for("device:pixel_avd (session)", Duration::from_secs(5));
        let calls = fs::read_to_string(&log).unwrap_or_default();
        assert!(calls.contains("install -r"), "{calls}");

        // Change device switches only the session and skips incompatible rows.
        session.send("\x10");
        session.send("Change device");
        session.expect_screen_for("Actions (1/56)", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("Select device for app", Duration::from_secs(5));
        session.send("j");
        session.expect_screen_for("tablet_avd", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("device:tablet_avd (session)", Duration::from_secs(5));
        assert_eq!(fs::read(ws.join("polyorch.toml")).unwrap(), before);
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_device_mouse_refresh_confirm_revalidation_pair_and_compact() {
        let ws = temp_ws("device-confirm-pty");
        let log = ws.join("calls.log");
        let (adb, emulator) = android_scripts(&log);
        let bin = write_device_workspace(&ws, &adb, &emulator);
        write_device_ui_config(&ws, Some("pixel_avd"), "");
        let path_env = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path_env.as_str())]);
        session.expect_screen_for("Devices (1)", Duration::from_secs(5));
        session.expect_screen_for("device:pixel_avd (default)", Duration::from_secs(5));
        // Outline inner starts at x=1,y=4; rows: Targets, app, Tasks, -, Devices, pixel_avd.
        session.send(&mouse_down(8, 9));
        session.send(&mouse_up(8, 9));
        session.expect_screen_for("device: pixel_avd", Duration::from_secs(5));
        assert!(fs::read_to_string(&log).unwrap_or_default().is_empty());

        // Refresh in Devices context queries inventory and shows fresh state.
        session.send("\x1b[15~");
        session.expect_screen_for("devices refreshed", Duration::from_secs(10));
        session.expect_screen_for("state: ready (queried", Duration::from_secs(5));
        assert!(!fs::read_to_string(&log).unwrap_or_default().is_empty());

        // Stop device requires confirmation; cancel spawns nothing.
        session.send("\x10");
        session.send("Stop device");
        session.expect_screen_for("Actions (1/56)", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("Confirm device stop", Duration::from_secs(5));
        session.expect_screen_for("Y/Enter confirm", Duration::from_secs(5));
        let before_kill = fs::read_to_string(&log).unwrap_or_default();
        assert!(!before_kill.contains("emu kill"), "{before_kill}");
        session.send("n");
        session.expect_screen_for("device action cancelled", Duration::from_secs(5));
        let cancelled = fs::read_to_string(&log).unwrap_or_default();
        assert!(!cancelled.contains("emu kill"), "{cancelled}");

        // Confirm appends --confirm and runs stop.
        session.send("\x10");
        session.send("Stop device");
        session.send("\r");
        session.expect_screen_for("Confirm device stop", Duration::from_secs(5));
        session.send("y");
        session.expect_screen_for("device-stop pixel_avd exited 0", Duration::from_secs(15));
        let calls = fs::read_to_string(&log).unwrap_or_default();
        assert!(calls.contains("emu kill"), "{calls}");

        // Config change between prompt and confirm revalidation: spawn nothing.
        fs::write(&log, "").unwrap();
        session.send("\x10");
        session.send("Stop device");
        session.expect_screen_for("Actions (1/56)", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("Confirm device stop", Duration::from_secs(5));
        write_device_ui_config_without_devices(&ws);
        session.send("y");
        session.expect_screen_for("device confirmation invalidated", Duration::from_secs(5));
        let after = fs::read_to_string(&log).unwrap_or_default();
        assert!(
            after.is_empty(),
            "invalidated confirm must not spawn: {after}"
        );

        // Pair entry is visible but disabled (CLI-only).
        session.send("\x10");
        session.send("Pair device");
        session.expect_screen_for("Pair device", Duration::from_secs(5));
        session.expect_screen_for(
            "(disabled: requires interactive terminal; use CLI)",
            Duration::from_secs(5),
        );
        session.send("\r");
        session.expect_screen_for("Actions (1/56)", Duration::from_secs(5));
        session.send("\x1b");
        session.expect_screen_not_for("Actions (", Duration::from_secs(5));

        // Compact/narrow layout stays usable.
        session.resize(60, 18);
        session.expect_screen_for("edit:off", Duration::from_secs(5));
        session.expect_screen_for("m:on", Duration::from_secs(5));
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        assert!(session.termios_restored(), "termios not restored");
        let _ = fs::remove_dir_all(&ws);
    }

    fn write_device_ui_config_without_devices(ws: &Path) {
        fs::write(
            ws.join("polyorch.toml"),
            r#"[workspace]
name = "device-ui"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[targets.app]
adapter = "process"
manifest = "app.toml"
"#,
        )
        .unwrap();
    }

    #[test]
    fn tty_fullscreen_device_refresh_error_empty_plain_and_frozen() {
        let ws = temp_ws("device-errors");
        let log = ws.join("calls.log");
        let (adb, emulator) = android_scripts(&log);
        let _bin = write_device_workspace(&ws, &adb, &emulator);
        write_device_ui_config(&ws, Some("pixel_avd"), "");
        let empty_bin = ws.join("emptybin");
        fs::create_dir_all(&empty_bin).unwrap();
        let mut session = spawn_tui(
            &ws,
            &["tui"],
            &[("PATH", empty_bin.to_string_lossy().as_ref())],
        );
        session.expect_screen_for("Devices (1)", Duration::from_secs(5));
        for _ in 0..3 {
            session.send("j");
        }
        session.expect_screen_for("device: pixel_avd", Duration::from_secs(5));
        session.send("\x12");
        session.expect_screen_for("devices refreshed", Duration::from_secs(10));
        session.expect_screen_for("state: unknown (stale)", Duration::from_secs(5));
        session.expect_screen_for(
            "reason: POLYORCH_DEVICE_TOOL_MISSING",
            Duration::from_secs(5),
        );
        session.send("q");
        let status = session.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", session.screen());
        let _ = fs::remove_dir_all(&ws);

        // Empty workspace has no Devices section.
        let empty = fs_workspace("device-empty");
        let mut session = spawn_tui(&empty, &["tui"], &[]);
        session.expect_screen_for("Targets (2)", Duration::from_secs(5));
        session.expect_screen_not_for("Devices (", Duration::from_secs(2));
        session.send("q");
        assert_eq!(session.wait_exit(Duration::from_secs(10)).code(), Some(0));
        let _ = fs::remove_dir_all(&empty);

        // --plain line mode hides Devices.
        let ws = temp_ws("device-plain");
        let log = ws.join("calls.log");
        let (adb, emulator) = android_scripts(&log);
        let bin = write_device_workspace(&ws, &adb, &emulator);
        write_device_ui_config(&ws, Some("pixel_avd"), "");
        let path_env = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut plain = spawn_tui(&ws, &["tui", "--plain"], &[("PATH", path_env.as_str())]);
        plain.expect_screen_for("PolyOrch TUI", Duration::from_secs(5));
        assert!(!plain.screen().contains("Devices"), "{}", plain.screen());
        plain.send("quit\n");
        assert_eq!(plain.wait_exit(Duration::from_secs(10)).code(), Some(0));

        // --frozen disables device actions and keeps zero device tool calls.
        fs::write(&log, "").unwrap();
        let mut frozen = spawn_tui(&ws, &["tui", "--frozen"], &[("PATH", path_env.as_str())]);
        frozen.expect_screen_for("Devices (1)", Duration::from_secs(5));
        for _ in 0..3 {
            frozen.send("j");
        }
        frozen.expect_screen_for("device: pixel_avd", Duration::from_secs(5));
        frozen.send("\x12");
        frozen.expect_screen_for("action disabled: frozen", Duration::from_secs(5));
        assert!(
            fs::read_to_string(&log).unwrap_or_default().is_empty(),
            "frozen device refresh must not call tools"
        );
        frozen.send("\x10");
        frozen.send("Run on device");
        frozen.expect_screen_for("(disabled: frozen)", Duration::from_secs(5));
        frozen.send("\r");
        frozen.expect_screen_for("Actions (1/56)", Duration::from_secs(5));
        frozen.send("\x1b");
        frozen.expect_screen_not_for("Actions (", Duration::from_secs(5));
        frozen.send("q");
        let status = frozen.wait_exit(Duration::from_secs(10));
        assert_eq!(status.code(), Some(0), "screen:\n{}", frozen.screen());
        assert!(fs::read_to_string(&log).unwrap_or_default().is_empty());
        let _ = fs::remove_dir_all(&ws);
    }

    fn lifecycle_scripts(ws: &Path, log: &Path) -> (String, String, String) {
        let log_s = shell_quote(log);
        let marker = shell_quote(&ws.join("running.marker"));
        let adb = format!(
            r#"#!/bin/sh
echo "adb $@" >> {log_s}
case "$*" in
  "devices -l")
    printf 'List of devices attached\n'
    if [ -f {marker} ]; then printf 'emulator-5554\tdevice product:sdk model:Pixel_8 device:emu\n'; fi
    ;;
  "-s emulator-5554 emu avd name") printf 'Pixel_8_API_35\nOK\n' ;;
  "-s emulator-5554 shell getprop sys.boot_completed") printf '1\n' ;;
  "-s emulator-5554 emu kill") rm -f {marker}; printf 'OK\n' ;;
  *"install -r"*) printf 'Success\n' ;;
  *"uninstall "*) printf 'Success\n' ;;
  *"am start"*) printf 'Starting: Intent\n' ;;
  *) exit 0 ;;
esac
"#
        );
        let emulator = format!(
            r#"#!/bin/sh
echo "emulator $@" >> {log_s}
case "$1" in
  -list-avds) printf 'Pixel_8_API_35\n' ;;
  -avd) touch {marker} ;;
  -wipe-data) touch {marker} ;;
  *) exit 0 ;;
esac
"#
        );
        let avdmanager = format!(
            r#"#!/bin/sh
echo "avdmanager $@" >> {log_s}
exit 0
"#
        );
        (adb, emulator, avdmanager)
    }

    #[test]
    fn tty_fullscreen_device_chooser_f5_keeps_pending_action() {
        let ws = temp_ws("device-choice-refresh");
        let log = ws.join("calls.log");
        let (adb, emulator) = android_scripts(&log);
        let bin = write_device_workspace(&ws, &adb, &emulator);
        write_device_ui_config(&ws, None, EXTRA_DEVICES);
        let path_env = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path_env.as_str())]);
        session.expect_screen_for("Devices (3)", Duration::from_secs(5));
        session.send("\x10");
        session.send("Run on device");
        session.expect_screen_for("Actions (1/56)", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("Select device for app", Duration::from_secs(5));
        let before = fs::read_to_string(&log).unwrap_or_default().lines().count();
        session.send("\x1b[15~");
        session.expect_screen_for("devices refreshed", Duration::from_secs(10));
        session.expect_screen_for("Select device for app", Duration::from_secs(5));
        let after_f5 = fs::read_to_string(&log).unwrap_or_default().lines().count();
        assert!(after_f5 > before, "chooser F5 did not refresh devices");
        session.send("\x12");
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let lines = fs::read_to_string(&log).unwrap_or_default().lines().count();
            if lines > after_f5 {
                break;
            }
            if std::time::Instant::now() >= deadline {
                panic!("chooser Ctrl-R did not refresh devices");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        session.send("\r");
        session.expect_screen_for("device-run target:app exited 0", Duration::from_secs(15));
        session.send("q");
        assert_eq!(session.wait_exit(Duration::from_secs(10)).code(), Some(0));
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn tty_fullscreen_device_start_erase_delete_and_uninstall_actions() {
        // Start device: stopped -> detached spawn -> ready poll.
        let ws = temp_ws("device-start");
        let log = ws.join("calls.log");
        let (adb, emulator, avdmanager) = lifecycle_scripts(&ws, &log);
        let bin = write_device_workspace(&ws, &adb, &emulator);
        write_executable(&bin.join("avdmanager"), &avdmanager);
        write_device_ui_config(&ws, Some("pixel_avd"), "");
        let path_env = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path_env.as_str())]);
        session.expect_screen_for("Devices (1)", Duration::from_secs(5));
        for _ in 0..3 {
            session.send("j");
        }
        session.expect_screen_for("device: pixel_avd", Duration::from_secs(5));
        session.send("\x10");
        session.send("Start device");
        session.expect_screen_for("Actions (1/56)", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("device-start pixel_avd exited 0", Duration::from_secs(15));
        let calls = fs::read_to_string(&log).unwrap_or_default();
        assert!(calls.contains("emulator -avd Pixel_8_API_35"), "{calls}");
        session.send("q");
        assert_eq!(session.wait_exit(Duration::from_secs(10)).code(), Some(0));
        let _ = fs::remove_dir_all(&ws);

        // Erase device: stopped -> -wipe-data boot -> emu kill.
        let ws = temp_ws("device-erase");
        let log = ws.join("calls.log");
        let (adb, emulator, avdmanager) = lifecycle_scripts(&ws, &log);
        let bin = write_device_workspace(&ws, &adb, &emulator);
        write_executable(&bin.join("avdmanager"), &avdmanager);
        write_device_ui_config(&ws, Some("pixel_avd"), "");
        let path_env = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path_env.as_str())]);
        session.expect_screen_for("Devices (1)", Duration::from_secs(5));
        for _ in 0..3 {
            session.send("j");
        }
        session.expect_screen_for("device: pixel_avd", Duration::from_secs(5));
        session.send("\x10");
        session.send("Erase device");
        session.expect_screen_for("Actions (1/56)", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("Confirm device erase", Duration::from_secs(5));
        session.send("y");
        session.expect_screen_for("device-erase pixel_avd exited 0", Duration::from_secs(15));
        let calls = fs::read_to_string(&log).unwrap_or_default();
        assert!(calls.contains("-wipe-data -no-window"), "{calls}");
        assert!(calls.contains("emu kill"), "{calls}");
        session.send("q");
        assert_eq!(session.wait_exit(Duration::from_secs(10)).code(), Some(0));
        let _ = fs::remove_dir_all(&ws);

        // Delete device: stopped -> avdmanager delete after confirm.
        let ws = temp_ws("device-delete");
        let log = ws.join("calls.log");
        let (adb, emulator, avdmanager) = lifecycle_scripts(&ws, &log);
        let bin = write_device_workspace(&ws, &adb, &emulator);
        write_executable(&bin.join("avdmanager"), &avdmanager);
        write_device_ui_config(&ws, Some("pixel_avd"), "");
        let path_env = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path_env.as_str())]);
        session.expect_screen_for("Devices (1)", Duration::from_secs(5));
        for _ in 0..3 {
            session.send("j");
        }
        session.expect_screen_for("device: pixel_avd", Duration::from_secs(5));
        session.send("\x10");
        session.send("Delete device");
        session.expect_screen_for("Actions (1/56)", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("Confirm device delete", Duration::from_secs(5));
        session.send("y");
        session.expect_screen_for("device-delete pixel_avd exited 0", Duration::from_secs(15));
        let calls = fs::read_to_string(&log).unwrap_or_default();
        assert!(
            calls.contains("avdmanager delete avd -n Pixel_8_API_35"),
            "{calls}"
        );
        session.send("q");
        assert_eq!(session.wait_exit(Duration::from_secs(10)).code(), Some(0));
        let _ = fs::remove_dir_all(&ws);

        // Uninstall app: target action requires confirm then adb uninstall.
        let ws = temp_ws("device-uninstall");
        let log = ws.join("calls.log");
        let (adb, emulator) = android_scripts(&log);
        let bin = write_device_workspace(&ws, &adb, &emulator);
        write_device_ui_config(&ws, Some("pixel_avd"), "");
        let path_env = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut session = spawn_tui(&ws, &["tui"], &[("PATH", path_env.as_str())]);
        session.expect_screen_for("Devices (1)", Duration::from_secs(5));
        session.send("\x10");
        session.send("Uninstall app from device");
        session.expect_screen_for("Actions (1/56)", Duration::from_secs(5));
        session.send("\r");
        session.expect_screen_for("Confirm device uninstall", Duration::from_secs(5));
        let before = fs::read_to_string(&log).unwrap_or_default();
        assert!(!before.contains("uninstall com.example.app"), "{before}");
        session.send("y");
        session.expect_screen_for(
            "device-uninstall target:app exited 0",
            Duration::from_secs(15),
        );
        let calls = fs::read_to_string(&log).unwrap_or_default();
        assert!(calls.contains("uninstall com.example.app"), "{calls}");
        session.send("q");
        assert_eq!(session.wait_exit(Duration::from_secs(10)).code(), Some(0));
        let _ = fs::remove_dir_all(&ws);
    }
}
