//! Sequential command runner, workspace single-writer lock, and v1 `--jobs` guard.

use crate::diag::{Diagnostic, PolyError, Result, EXIT_VALIDATION};
use std::collections::{HashSet, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const DEFAULT_OUTPUT_LIMIT: usize = 16 * 1024 * 1024;
pub const DEFAULT_KILL_GRACE: Duration = Duration::from_millis(500);
const STREAM_QUEUE_CHUNKS: usize = 32;
const STREAM_DRAIN_BATCH: usize = 8;

#[derive(Clone, Debug)]
pub struct RunCommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    pub clear_env: bool,
    pub timeout: Option<Duration>,
    pub kill_grace: Duration,
    pub output_limit: usize,
}

impl RunCommandSpec {
    pub fn new(
        program: impl Into<String>,
        args: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            program: program.into(),
            args: args.into_iter().map(Into::into).collect(),
            cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            env: Vec::new(),
            clear_env: false,
            timeout: None,
            kill_grace: DEFAULT_KILL_GRACE,
            output_limit: DEFAULT_OUTPUT_LIMIT,
        }
    }

    pub fn cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd = cwd.into();
        self
    }

    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    pub fn env_clear(mut self, clear: bool) -> Self {
        self.clear_env = clear;
        self
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    pub fn kill_grace(mut self, grace: Duration) -> Self {
        self.kill_grace = grace;
        self
    }

    pub fn output_limit(mut self, limit: usize) -> Self {
        self.output_limit = limit;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Stdout,
    Stderr,
}

#[derive(Clone, Debug)]
pub struct RunCommandOutcome {
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
    pub timed_out: bool,
    pub cancelled: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    pub duration: Duration,
}

impl RunCommandOutcome {
    pub fn success(&self) -> bool {
        !self.timed_out && !self.cancelled && self.exit_code == Some(0)
    }
}

/// Validate `--jobs N`: positive bounded worker count (default 1).
pub fn validate_jobs(jobs: u32) -> Result<()> {
    match jobs {
        0 => Err(PolyError::validation(
            Diagnostic::error(
                "POLYORCH_USAGE_INVALID_ARGUMENT",
                "--jobs requires a positive integer",
            )
            .with_help("Pass --jobs N with 1 <= N <= 256 (default 1)."),
        )),
        1..=256 => Ok(()),
        _ => Err(PolyError::validation(
            Diagnostic::error(
                "POLYORCH_USAGE_INVALID_ARGUMENT",
                format!("--jobs {jobs} exceeds the maximum of 256"),
            )
            .with_help("Use a bounded worker count 1..=256."),
        )),
    }
}

/// Run one command with timeout/cancel handling, bounded capture, and process-tree cleanup.
pub fn run_command(
    spec: &RunCommandSpec,
    cancel: Option<&AtomicBool>,
) -> Result<RunCommandOutcome> {
    run_command_streaming(spec, cancel, |_, _| {})
}

/// Run one command while forwarding stdout/stderr chunks through a bounded queue.
pub fn run_command_streaming<F>(
    spec: &RunCommandSpec,
    cancel: Option<&AtomicBool>,
    mut on_chunk: F,
) -> Result<RunCommandOutcome>
where
    F: FnMut(Stream, &[u8]),
{
    let started = Instant::now();
    let baseline_children = direct_children(std::process::id() as libc::pid_t);
    enable_subreaper();

    let mut command = Command::new(&spec.program);
    command
        .args(&spec.args)
        .current_dir(&spec.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if spec.clear_env {
        command.env_clear();
    }
    command.envs(spec.env.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    unsafe {
        command.pre_exec(|| {
            if libc::setpgid(0, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            // Best-effort parent-death signal.
            let _ = libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        });
    }
    let mut child = command.spawn().map_err(|err| {
        PolyError::runtime(
            Diagnostic::error(
                "POLYORCH_TASK_FAILED",
                format!("failed to spawn {}: {err}", spec.program),
            )
            .with_detail(serde_json::json!({ "program": spec.program })),
        )
    })?;
    let pid = child.id() as libc::pid_t;
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let limit = spec.output_limit;
    let queue = Arc::new(StreamQueue::new());
    let active_readers = Arc::new(AtomicUsize::new(2));
    let stdout_handle = spawn_stream_capture(
        stdout,
        Stream::Stdout,
        limit,
        Arc::clone(&queue),
        Arc::clone(&active_readers),
    );
    let stderr_handle = spawn_stream_capture(
        stderr,
        Stream::Stderr,
        limit,
        Arc::clone(&queue),
        Arc::clone(&active_readers),
    );

    let mut timed_out = false;
    let mut cancelled = false;
    let mut status = None;
    loop {
        let mut drained = 0usize;
        while drained < STREAM_DRAIN_BATCH {
            match queue.try_pop() {
                Some(chunk) => {
                    on_chunk(chunk.stream, &chunk.data);
                    drained += 1;
                }
                None => break,
            }
        }
        if status.is_none() {
            match child.try_wait() {
                Ok(Some(exit)) => status = Some(exit),
                Ok(None) => {}
                Err(err) => return Err(PolyError::io("wait for child process", &err)),
            }
        }
        if status.is_none() {
            let did_cancel = cancel.is_some_and(|flag| flag.load(Ordering::SeqCst));
            let did_timeout = spec
                .timeout
                .is_some_and(|timeout| started.elapsed() >= timeout);
            if did_cancel || did_timeout {
                cancelled = did_cancel;
                timed_out = !did_cancel && did_timeout;
                terminate_tree(pid, &baseline_children, spec.kill_grace);
                // After SIGKILL the child must become waitable promptly.
                let final_status = loop {
                    match child.try_wait() {
                        Ok(Some(exit)) => break exit,
                        Ok(None) => thread::sleep(Duration::from_millis(5)),
                        Err(err) => return Err(PolyError::io("wait for child process", &err)),
                    }
                };
                status = Some(final_status);
            }
        }
        if status.is_some() && active_readers.load(Ordering::SeqCst) == 0 && queue.is_empty() {
            break;
        }
        if queue.is_empty() {
            queue.wait_for_chunk(Duration::from_millis(5));
        }
    }
    while let Some(chunk) = queue.try_pop() {
        on_chunk(chunk.stream, &chunk.data);
    }

    let (stdout_bytes, stdout_truncated) = join_capture(stdout_handle)?;
    let (stderr_bytes, stderr_truncated) = join_capture(stderr_handle)?;
    let status = status.expect("command status set before loop exit");
    use std::os::unix::process::ExitStatusExt;
    Ok(RunCommandOutcome {
        exit_code: status.code(),
        signal: status.signal(),
        timed_out,
        cancelled,
        stdout: stdout_bytes,
        stderr: stderr_bytes,
        stdout_truncated,
        stderr_truncated,
        duration: started.elapsed(),
    })
}

struct StreamChunk {
    stream: Stream,
    data: Vec<u8>,
}

struct StreamQueue {
    state: Mutex<VecDeque<StreamChunk>>,
    ready: Condvar,
    space: Condvar,
}

impl StreamQueue {
    fn new() -> Self {
        Self {
            state: Mutex::new(VecDeque::new()),
            ready: Condvar::new(),
            space: Condvar::new(),
        }
    }

    fn push(&self, chunk: StreamChunk) {
        let mut queue = self.state.lock().unwrap_or_else(|err| err.into_inner());
        while queue.len() >= STREAM_QUEUE_CHUNKS {
            queue = self
                .space
                .wait(queue)
                .unwrap_or_else(|err| err.into_inner());
        }
        queue.push_back(chunk);
        self.ready.notify_one();
    }

    fn try_pop(&self) -> Option<StreamChunk> {
        let mut queue = self.state.lock().unwrap_or_else(|err| err.into_inner());
        let chunk = queue.pop_front();
        if chunk.is_some() {
            self.space.notify_one();
        }
        chunk
    }

    fn is_empty(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .is_empty()
    }

    fn wait_for_chunk(&self, timeout: Duration) {
        let queue = self.state.lock().unwrap_or_else(|err| err.into_inner());
        if queue.is_empty() {
            let _ = self
                .ready
                .wait_timeout(queue, timeout)
                .unwrap_or_else(|err| err.into_inner());
        }
    }
}

fn spawn_stream_capture<R: Read + Send + 'static>(
    mut reader: R,
    stream: Stream,
    limit: usize,
    queue: Arc<StreamQueue>,
    active_readers: Arc<AtomicUsize>,
) -> thread::JoinHandle<Result<(Vec<u8>, bool)>> {
    thread::spawn(move || {
        struct ActiveGuard(Arc<AtomicUsize>);
        impl Drop for ActiveGuard {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        let _active = ActiveGuard(active_readers);
        let mut captured = Vec::new();
        let mut total: usize = 0;
        let mut buf = [0u8; 8192];
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|err| PolyError::io("read child output", &err))?;
            if n == 0 {
                break;
            }
            total = total.saturating_add(n);
            if captured.len() < limit {
                let take = (limit - captured.len()).min(n);
                captured.extend_from_slice(&buf[..take]);
            }
            queue.push(StreamChunk {
                stream,
                data: buf[..n].to_vec(),
            });
        }
        let truncated = total > captured.len();
        Ok((captured, truncated))
    })
}

fn join_capture(handle: thread::JoinHandle<Result<(Vec<u8>, bool)>>) -> Result<(Vec<u8>, bool)> {
    handle.join().map_err(|_| {
        PolyError::runtime(Diagnostic::error(
            "POLYORCH_INTERNAL_IO_ERROR",
            "child output capture thread panicked",
        ))
    })?
}

fn terminate_tree(pid: libc::pid_t, baseline: &HashSet<libc::pid_t>, grace: Duration) {
    let mut known = collect_descendants(pid);
    add_new_orphans(&mut known, baseline, pid);
    let pgrp = pid;
    let _ = kill_group(pgrp, libc::SIGTERM);
    for &target in &known {
        unsafe {
            libc::kill(target, libc::SIGTERM);
        }
    }
    let deadline = Instant::now() + grace;
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
        // Reap/detect any newly reparented orphan while waiting.
        let mut now = collect_descendants(pid);
        add_new_orphans(&mut now, baseline, pid);
        known.extend(now);
    }
    let _ = kill_group(pgrp, libc::SIGKILL);
    let mut now = collect_descendants(pid);
    add_new_orphans(&mut now, baseline, pid);
    known.extend(now);
    for &target in &known {
        unsafe {
            libc::kill(target, libc::SIGKILL);
        }
    }
    // Reap known orphans that were reparented to this process (subreaper).
    for &target in &known {
        if target == pid {
            continue;
        }
        let mut status = 0;
        unsafe {
            libc::waitpid(target, &mut status, libc::WNOHANG);
        }
    }
}

fn kill_group(pgid: libc::pid_t, signal: libc::c_int) -> std::io::Result<()> {
    let rc = unsafe { libc::kill(-pgid, signal) };
    if rc == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

fn enable_subreaper() {
    unsafe {
        let _ = libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1);
    }
}

fn direct_children(parent: libc::pid_t) -> HashSet<libc::pid_t> {
    proc_table()
        .into_iter()
        .filter(|(_, (ppid, _))| *ppid == parent)
        .map(|(pid, _)| pid)
        .collect()
}

fn collect_descendants(root: libc::pid_t) -> HashSet<libc::pid_t> {
    let table = proc_table();
    let mut set: HashSet<libc::pid_t> = HashSet::new();
    let mut frontier = vec![root];
    while let Some(parent) = frontier.pop() {
        for (pid, (ppid, _)) in &table {
            if *ppid == parent && set.insert(*pid) {
                frontier.push(*pid);
            }
        }
    }
    set
}

fn add_new_orphans(
    set: &mut HashSet<libc::pid_t>,
    baseline: &HashSet<libc::pid_t>,
    root: libc::pid_t,
) {
    let me = std::process::id() as libc::pid_t;
    for (pid, (ppid, _)) in proc_table() {
        if ppid == me && pid != root && !baseline.contains(&pid) {
            set.insert(pid);
        }
    }
}

fn proc_table() -> Vec<(libc::pid_t, (libc::pid_t, libc::pid_t))> {
    let mut table = Vec::new();
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return table;
    };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let Ok(pid) = name.parse::<libc::pid_t>() else {
            continue;
        };
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            continue;
        };
        let Some(close) = stat.rfind(')') else {
            continue;
        };
        let rest = &stat[close + 1..];
        let mut fields = rest.split_whitespace();
        let _state = fields.next();
        let ppid = fields.next().and_then(|v| v.parse::<libc::pid_t>().ok());
        let pgrp = fields.next().and_then(|v| v.parse::<libc::pid_t>().ok());
        if let (Some(ppid), Some(pgrp)) = (ppid, pgrp) {
            table.push((pid, (ppid, pgrp)));
        }
    }
    table
}

/// Workspace single-writer lock backed by `flock(2)` on `.polyorch/workspace.lock`.
#[derive(Debug)]
pub struct WorkspaceLock {
    file: File,
    path: PathBuf,
}

impl WorkspaceLock {
    pub fn acquire(workspace_root: &Path) -> Result<Self> {
        crate::state_fs::ensure_private_dir(workspace_root, ".polyorch")?;
        crate::state_fs::check_no_symlink(workspace_root, ".polyorch/workspace.lock")?;
        let path = workspace_root.join(".polyorch/workspace.lock");
        let mut opts = OpenOptions::new();
        opts.read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW);
        let mut file = opts.open(&path).map_err(|err| {
            if err.raw_os_error() == Some(libc::ELOOP) {
                PolyError::validation(Diagnostic::error(
                    crate::state_fs::UNSAFE_PATH_CODE,
                    "workspace lock must not be a symlink",
                ))
            } else {
                PolyError::io("open workspace lock", &err)
            }
        })?;
        let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EWOULDBLOCK)
                || err.raw_os_error() == Some(libc::EAGAIN)
            {
                let mut holder = String::new();
                let _ = file.seek(SeekFrom::Start(0));
                let _ = file.read_to_string(&mut holder);
                let holder = holder.trim().to_string();
                return Err(PolyError::new(
                    Diagnostic::error(
                        "POLYORCH_USAGE_INVALID_ARGUMENT",
                        format!(
                            "workspace is locked by another PolyOrch process ({})",
                            if holder.is_empty() {
                                "holder unknown"
                            } else {
                                holder.as_str()
                            }
                        ),
                    )
                    .with_help("Wait for the other mutating command to finish, then retry.")
                    .with_detail(serde_json::json!({ "holder": holder })),
                    EXIT_VALIDATION,
                ));
            }
            return Err(PolyError::io("acquire workspace lock", &err));
        }
        let _ = file.set_len(0);
        let _ = file.seek(SeekFrom::Start(0));
        let _ = writeln!(file, "pid={}", std::process::id());
        let _ = file.flush();
        Ok(Self { file, path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn file(&self) -> &File {
        &self.file
    }
}

impl Drop for WorkspaceLock {
    fn drop(&mut self) {
        unsafe {
            let _ = libc::flock(self.file.as_raw_fd(), libc::LOCK_UN);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    fn process_test_lock() -> std::sync::MutexGuard<'static, ()> {
        crate::PROCESS_TEST_LOCK
            .lock()
            .unwrap_or_else(|err| err.into_inner())
    }

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "polyorch-sched-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn jobs_helper_accepts_bounded_parallel_counts() {
        assert!(validate_jobs(1).is_ok());
        assert!(validate_jobs(2).is_ok());
        assert!(validate_jobs(256).is_ok());
        assert_eq!(
            validate_jobs(257).unwrap_err().code(),
            "POLYORCH_USAGE_INVALID_ARGUMENT"
        );
        assert_eq!(
            validate_jobs(0).unwrap_err().code(),
            "POLYORCH_USAGE_INVALID_ARGUMENT"
        );
    }

    #[test]
    fn runs_command_captures_and_bounds_output() {
        let _serial = process_test_lock();
        let dir = test_dir("capture");
        let spec = RunCommandSpec::new("/bin/sh", ["-c", "printf hello; printf err >&2; exit 3"])
            .cwd(&dir);
        let outcome = run_command(&spec, None).unwrap();
        assert_eq!(outcome.exit_code, Some(3));
        assert_eq!(outcome.stdout, b"hello");
        assert_eq!(outcome.stderr, b"err");
        assert!(!outcome.timed_out);
        assert!(!outcome.success());

        let spec = RunCommandSpec::new("/bin/sh", ["-c", "head -c 100000 /dev/zero"])
            .cwd(&dir)
            .output_limit(16);
        let outcome = run_command(&spec, None).unwrap();
        assert!(outcome.exit_code == Some(0));
        assert_eq!(outcome.stdout.len(), 16);
        assert!(outcome.stdout_truncated);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn streaming_forwards_both_streams_and_preserves_capture() {
        let _serial = process_test_lock();
        let dir = test_dir("stream");
        let spec = RunCommandSpec::new("/bin/sh", ["-c", "printf out; printf err >&2"]).cwd(&dir);
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let outcome = run_command_streaming(&spec, None, |stream, chunk| match stream {
            Stream::Stdout => stdout.extend_from_slice(chunk),
            Stream::Stderr => stderr.extend_from_slice(chunk),
        })
        .unwrap();
        assert_eq!(stdout, b"out");
        assert_eq!(stderr, b"err");
        assert_eq!(outcome.stdout, b"out");
        assert_eq!(outcome.stderr, b"err");
        assert!(outcome.success());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn streaming_backpressure_bounds_buffers_and_does_not_deadlock() {
        let _serial = process_test_lock();
        let dir = test_dir("backpressure");
        let marker = dir.join("stream-marker");
        let spec = RunCommandSpec::new(
            "/bin/sh",
            [
                "-c",
                "printf ready; while [ ! -f stream-marker ]; do sleep 0.01; done; head -c 524288 /dev/zero; head -c 524288 /dev/zero >&2",
            ],
        )
        .cwd(&dir)
        .timeout(Duration::from_secs(5))
        .output_limit(1024);
        let mut stdout_total = 0usize;
        let mut stderr_total = 0usize;
        let mut stalled = false;
        let started = Instant::now();
        let outcome = run_command_streaming(&spec, None, |stream, chunk| {
            if !stalled {
                stalled = true;
                std::fs::write(&marker, b"seen").unwrap();
                thread::sleep(Duration::from_millis(150));
            }
            match stream {
                Stream::Stdout => stdout_total += chunk.len(),
                Stream::Stderr => stderr_total += chunk.len(),
            }
        })
        .unwrap();
        assert_eq!(outcome.exit_code, Some(0), "{outcome:?}");
        assert!(!outcome.timed_out);
        assert_eq!(stdout_total, 524288 + b"ready".len());
        assert_eq!(stderr_total, 524288);
        assert_eq!(outcome.stdout.len(), 1024);
        assert!(outcome.stdout_truncated);
        assert_eq!(outcome.stderr.len(), 1024);
        assert!(outcome.stderr_truncated);
        assert!(started.elapsed() < Duration::from_secs(10));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn timeout_escalates_term_to_kill() {
        let _serial = process_test_lock();
        let dir = test_dir("timeout");
        let spec = RunCommandSpec::new("/bin/sh", ["-c", "trap '' TERM; sleep 30 & wait"])
            .cwd(&dir)
            .timeout(Duration::from_millis(150))
            .kill_grace(Duration::from_millis(100));
        let outcome = run_command(&spec, None).unwrap();
        assert!(outcome.timed_out);
        assert!(!outcome.cancelled);
        assert!(outcome.duration < Duration::from_secs(3));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn cancellation_flag_stops_process_tree() {
        let _serial = process_test_lock();
        let dir = test_dir("cancel");
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_clone = Arc::clone(&cancel);
        let handle = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            cancel_clone.store(true, Ordering::SeqCst);
        });
        let spec = RunCommandSpec::new("/bin/sh", ["-c", "sleep 30"])
            .cwd(&dir)
            .kill_grace(Duration::from_millis(100));
        let outcome = run_command(&spec, Some(&cancel)).unwrap();
        handle.join().unwrap();
        assert!(outcome.cancelled);
        assert!(!outcome.timed_out);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn workspace_lock_is_single_writer_and_recovers() {
        let dir = test_dir("lock");
        let lock = WorkspaceLock::acquire(&dir).unwrap();
        assert_eq!(lock.path(), dir.join(".polyorch/workspace.lock"));
        let err = WorkspaceLock::acquire(&dir).unwrap_err();
        assert_eq!(err.exit_code, 2);
        assert!(err.diagnostic.message.contains("pid="));
        drop(lock);
        let lock2 = WorkspaceLock::acquire(&dir).unwrap();
        drop(lock2);
        std::fs::remove_dir_all(&dir).ok();
    }
}
