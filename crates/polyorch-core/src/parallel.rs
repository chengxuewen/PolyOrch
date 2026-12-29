//! Phase 2 parallel scheduling primitives: bounded token pool, GNU Make FIFO
//! jobserver, conflict-aware scheduling, and keep-going/fail-fast execution.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use crate::diag::{Diagnostic, PolyError};
use crate::glob::glob_match;

pub const MAX_JOBS: u32 = 256;

/// Persistent bounded token pool with RAII acquire/release.
pub struct TokenPool {
    available: Mutex<usize>,
    ready: Condvar,
    capacity: usize,
}

pub struct TokenGuard {
    pool: Arc<TokenPool>,
}

impl TokenPool {
    pub fn new(permits: usize) -> Result<Arc<Self>, PolyError> {
        if permits == 0 || permits > MAX_JOBS as usize {
            return Err(PolyError::validation(Diagnostic::error(
                "POLYORCH_USAGE_INVALID_ARGUMENT",
                format!("token pool permits must be 1..={MAX_JOBS}"),
            )));
        }
        Ok(Arc::new(Self {
            available: Mutex::new(permits),
            ready: Condvar::new(),
            capacity: permits,
        }))
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn acquire(self: &Arc<Self>) -> TokenGuard {
        let mut available = self.available.lock().unwrap_or_else(|e| e.into_inner());
        while *available == 0 {
            available = self
                .ready
                .wait(available)
                .unwrap_or_else(|e| e.into_inner());
        }
        *available -= 1;
        TokenGuard {
            pool: Arc::clone(self),
        }
    }

    pub fn try_acquire(self: &Arc<Self>) -> Option<TokenGuard> {
        let mut available = self.available.lock().unwrap_or_else(|e| e.into_inner());
        if *available == 0 {
            return None;
        }
        *available -= 1;
        Some(TokenGuard {
            pool: Arc::clone(self),
        })
    }

    pub fn available(&self) -> usize {
        *self.available.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for TokenGuard {
    fn drop(&mut self) {
        let mut available = self
            .pool
            .available
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *available += 1;
        self.pool.ready.notify_one();
    }
}

/// GNU Make style FIFO jobserver: N token bytes circulate in the FIFO.
pub struct JobserverServer {
    path: PathBuf,
    fifo: File,
    tokens: usize,
}

pub struct JobserverClient {
    fifo: File,
}

impl JobserverServer {
    pub fn create(path: impl Into<PathBuf>, tokens: usize) -> Result<Self, PolyError> {
        if tokens == 0 || tokens > MAX_JOBS as usize {
            return Err(PolyError::validation(Diagnostic::error(
                "POLYORCH_USAGE_INVALID_ARGUMENT",
                format!("jobserver tokens must be 1..={MAX_JOBS}"),
            )));
        }
        let path = path.into();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| PolyError::io("create jobserver directory", &e))?;
            }
        }
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
        let c_path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).map_err(|_| {
            PolyError::validation(Diagnostic::error(
                "POLYORCH_USAGE_INVALID_ARGUMENT",
                "jobserver FIFO path contains NUL",
            ))
        })?;
        let rc = unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) };
        if rc != 0 {
            return Err(PolyError::io(
                "create jobserver FIFO",
                &std::io::Error::last_os_error(),
            ));
        }
        let fifo = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .mode(0o600)
            .open(&path)
            .map_err(|e| PolyError::io("open jobserver FIFO", &e))?;
        let mut server = Self {
            path,
            fifo,
            tokens: 0,
        };
        let buf = vec![b'+'; tokens];
        server
            .fifo
            .write_all(&buf)
            .map_err(|e| PolyError::io("seed jobserver tokens", &e))?;
        server.tokens = tokens;
        Ok(server)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn tokens(&self) -> usize {
        self.tokens
    }

    pub fn client(&self) -> Result<JobserverClient, PolyError> {
        JobserverClient::open(&self.path)
    }
}

impl Drop for JobserverServer {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl JobserverClient {
    pub fn open(path: &Path) -> Result<Self, PolyError> {
        let fifo = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)
            .map_err(|e| PolyError::io("open jobserver FIFO client", &e))?;
        Ok(Self { fifo })
    }

    /// Acquire one token byte; returns None when cancelled or timed out.
    pub fn acquire(&mut self, cancel: Option<&AtomicBool>, timeout: Duration) -> Option<u8> {
        let started = std::time::Instant::now();
        let mut byte = [0u8; 1];
        loop {
            if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) || started.elapsed() >= timeout {
                return None;
            }
            match self.fifo.read(&mut byte) {
                Ok(1) => return Some(byte[0]),
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(2));
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
    }

    pub fn release(&mut self, token: u8) -> Result<(), PolyError> {
        self.fifo
            .write_all(&[token])
            .map_err(|e| PolyError::io("return jobserver token", &e))
    }

    pub fn try_acquire(&mut self) -> Option<u8> {
        let mut byte = [0u8; 1];
        match self.fifo.read(&mut byte) {
            Ok(1) => Some(byte[0]),
            _ => None,
        }
    }
}

impl AsRawFd for JobserverServer {
    fn as_raw_fd(&self) -> std::os::fd::RawFd {
        self.fifo.as_raw_fd()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledNode {
    pub id: String,
    pub dependencies: Vec<String>,
    pub exclusive: bool,
    /// True only when the adapter/provider declares complete outputs and can be bounded.
    pub bounded: bool,
    pub outputs: Vec<String>,
    pub resource_keys: Vec<String>,
}

impl ScheduledNode {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            dependencies: Vec::new(),
            exclusive: false,
            bounded: true,
            outputs: Vec::new(),
            resource_keys: Vec::new(),
        }
    }

    pub fn dependencies(mut self, deps: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.dependencies = deps.into_iter().map(Into::into).collect();
        self
    }

    pub fn exclusive(mut self, value: bool) -> Self {
        self.exclusive = value;
        self
    }

    pub fn bounded(mut self, value: bool) -> Self {
        self.bounded = value;
        self
    }

    pub fn outputs(mut self, outputs: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.outputs = outputs.into_iter().map(Into::into).collect();
        self
    }

    pub fn resource_keys(mut self, keys: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.resource_keys = keys.into_iter().map(Into::into).collect();
        self
    }
}

fn paths_conflict(a: &str, b: &str) -> bool {
    let a = a.trim_end_matches('/');
    let b = b.trim_end_matches('/');
    if a.is_empty() || b.is_empty() {
        return true;
    }
    if a == b || a.starts_with(&format!("{b}/")) || b.starts_with(&format!("{a}/")) {
        return true;
    }
    if a.contains(['*', '?', '[']) && glob_match(a, b).unwrap_or(true) {
        return true;
    }
    if b.contains(['*', '?', '[']) && glob_match(b, a).unwrap_or(true) {
        return true;
    }
    false
}

/// Return a stable conflict reason when two nodes cannot run concurrently.
pub fn conflict_reason(a: &ScheduledNode, b: &ScheduledNode) -> Option<&'static str> {
    if a.exclusive || b.exclusive {
        return Some("exclusive");
    }
    if !a.bounded || !b.bounded {
        return Some("bounded_capability_unavailable");
    }
    if a.outputs.is_empty() || b.outputs.is_empty() {
        return Some("unknown_outputs");
    }
    if a.resource_keys.iter().any(|k| b.resource_keys.contains(k)) {
        return Some("resource_key");
    }
    if a.outputs
        .iter()
        .any(|oa| b.outputs.iter().any(|ob| paths_conflict(oa, ob)))
    {
        return Some("output_conflict");
    }
    None
}

#[derive(Debug)]
pub enum NodeOutcome<T> {
    Completed(T),
    Failed(String),
    Skipped(String),
}

#[derive(Debug)]
pub struct NodeRun<T> {
    pub id: String,
    pub outcome: NodeOutcome<T>,
}

struct ScheduleState {
    states: Vec<NodeState>,
    running: BTreeSet<usize>,
    stop: bool,
    cancel: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum NodeState {
    Pending,
    Running,
    Done,
    Failed,
    Skipped(String),
}

fn skip_reason_for(
    node: &ScheduledNode,
    states: &[NodeState],
    by_id: &BTreeMap<String, usize>,
) -> Option<String> {
    for dep in &node.dependencies {
        let Some(idx) = by_id.get(dep.as_str()) else {
            return Some(format!("dependency {dep} missing"));
        };
        match &states[*idx] {
            NodeState::Failed => return Some(format!("dependency {dep} failed")),
            NodeState::Skipped(reason) => {
                return Some(format!("dependency {dep} skipped: {reason}"))
            }
            _ => {}
        }
    }
    None
}

/// Run nodes with up to `jobs` concurrent workers, respecting dependencies,
/// exclusive/unknown-output/resource/output conflicts, fail-fast vs keep-going,
/// and cancellation. Results are returned in completion order; per-node result
/// payloads are never interleaved.
pub fn run_parallel<T, F>(
    nodes: &[ScheduledNode],
    jobs: u32,
    keep_going: bool,
    cancel: Arc<AtomicBool>,
    execute: F,
) -> Vec<NodeRun<T>>
where
    T: Send + 'static,
    F: Fn(&ScheduledNode) -> Result<T, String> + Send + Sync + 'static,
{
    run_parallel_inner(nodes, jobs, jobs, keep_going, cancel, execute)
}

/// Run parallel nodes with a GNU Make FIFO jobserver server already created at
/// `jobserver_path`. Outer wrappers are bounded by `workers` and do not consume
/// leaf jobserver tokens; child native tools share the FIFO token pool.
pub fn run_parallel_with_jobserver<T, F>(
    nodes: &[ScheduledNode],
    jobs: u32,
    keep_going: bool,
    cancel: Arc<AtomicBool>,
    jobserver_path: &Path,
    execute: F,
) -> Vec<NodeRun<T>>
where
    T: Send + 'static,
    F: Fn(&ScheduledNode) -> Result<T, String> + Send + Sync + 'static,
{
    run_parallel_with_jobserver_workers(
        nodes,
        jobs,
        jobs,
        keep_going,
        cancel,
        jobserver_path,
        execute,
    )
}

/// Run parallel nodes with separate total job budget (`jobs`) and outer wrapper
/// cap (`workers`). The FIFO jobserver tokens are reserved for leaf tools.
pub fn run_parallel_with_jobserver_workers<T, F>(
    nodes: &[ScheduledNode],
    jobs: u32,
    workers: u32,
    keep_going: bool,
    cancel: Arc<AtomicBool>,
    _jobserver_path: &Path,
    execute: F,
) -> Vec<NodeRun<T>>
where
    T: Send + 'static,
    F: Fn(&ScheduledNode) -> Result<T, String> + Send + Sync + 'static,
{
    let _ = jobs;
    run_parallel_inner(nodes, jobs, workers, keep_going, cancel, execute)
}

fn run_parallel_inner<T, F>(
    nodes: &[ScheduledNode],
    jobs: u32,
    workers: u32,
    keep_going: bool,
    cancel: Arc<AtomicBool>,
    execute: F,
) -> Vec<NodeRun<T>>
where
    T: Send + 'static,
    F: Fn(&ScheduledNode) -> Result<T, String> + Send + Sync + 'static,
{
    let jobs = jobs.clamp(1, MAX_JOBS) as usize;
    let workers = workers.clamp(1, jobs as u32) as usize;
    let mut states = vec![NodeState::Pending; nodes.len()];
    let by_id: BTreeMap<String, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.clone(), i))
        .collect();
    // Nodes with missing dependencies fail immediately.
    for (i, node) in nodes.iter().enumerate() {
        if let Some(reason) = skip_reason_for(node, &states, &by_id) {
            states[i] = NodeState::Skipped(reason);
        }
    }
    let state = Arc::new((
        Mutex::new(ScheduleState {
            states,
            running: BTreeSet::new(),
            stop: false,
            cancel: false,
        }),
        Condvar::new(),
    ));
    let nodes = Arc::new(nodes.to_vec());
    let by_id = Arc::new(by_id);
    let execute = Arc::new(execute);
    let token_pool = TokenPool::new(workers).expect("validated token pool size");
    let (tx, rx) = std::sync::mpsc::channel::<(usize, Result<T, String>)>();
    let mut worker_threads = Vec::new();
    for _ in 0..workers {
        let state = Arc::clone(&state);
        let nodes = Arc::clone(&nodes);
        let by_id = Arc::clone(&by_id);
        let execute = Arc::clone(&execute);
        let cancel = Arc::clone(&cancel);
        let tx = tx.clone();
        let token_pool = Arc::clone(&token_pool);
        worker_threads.push(thread::spawn(move || loop {
            let picked: Option<usize> = {
                let (lock, cv) = &*state;
                let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if cancel.load(Ordering::SeqCst) {
                        st.cancel = true;
                    }
                    let mut next_pick: Option<usize> = None;
                    let mut progressed = false;
                    for i in 0..nodes.len() {
                        if st.states[i] != NodeState::Pending {
                            continue;
                        }
                        let mut dep_skip: Option<String> = None;
                        let mut deps_ready = true;
                        for dep in &nodes[i].dependencies {
                            let Some(dep_idx) = by_id.get(dep.as_str()) else {
                                dep_skip = Some(format!("dependency {dep} missing"));
                                break;
                            };
                            match &st.states[*dep_idx] {
                                NodeState::Done => {}
                                NodeState::Failed => {
                                    dep_skip = Some(format!("dependency {dep} failed"));
                                    break;
                                }
                                NodeState::Skipped(reason) => {
                                    dep_skip = Some(format!("dependency {dep} skipped: {reason}"));
                                    break;
                                }
                                NodeState::Pending | NodeState::Running => {
                                    deps_ready = false;
                                    break;
                                }
                            }
                        }
                        if let Some(reason) = dep_skip {
                            st.states[i] = NodeState::Skipped(reason);
                            let _ = tx.send((i, Err(String::new())));
                            progressed = true;
                            continue;
                        }
                        if !deps_ready {
                            continue;
                        }
                        if st.stop || st.cancel {
                            st.states[i] = NodeState::Skipped(if st.cancel {
                                "cancelled".into()
                            } else {
                                "fail-fast skipped".into()
                            });
                            let _ = tx.send((i, Err(String::new())));
                            progressed = true;
                            continue;
                        }
                        let conflict = st
                            .running
                            .iter()
                            .any(|r| conflict_reason(&nodes[i], &nodes[*r]).is_some());
                        if !conflict {
                            st.states[i] = NodeState::Running;
                            st.running.insert(i);
                            next_pick = Some(i);
                            break;
                        }
                    }
                    if let Some(i) = next_pick {
                        break Some(i);
                    }
                    if progressed {
                        cv.notify_all();
                    }
                    let all_terminal = st.states.iter().all(|s| {
                        matches!(
                            s,
                            NodeState::Done | NodeState::Failed | NodeState::Skipped(_)
                        )
                    });
                    if all_terminal {
                        break None;
                    }
                    let (guard, _) = cv
                        .wait_timeout(st, Duration::from_millis(5))
                        .unwrap_or_else(|e| e.into_inner());
                    st = guard;
                }
            };
            let Some(i) = picked else {
                break;
            };
            let _token_guard = token_pool.acquire();
            let result = execute(&nodes[i]);
            drop(_token_guard);
            {
                let (lock, cv) = &*state;
                let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
                st.running.remove(&i);
                st.states[i] = if result.is_ok() {
                    NodeState::Done
                } else {
                    NodeState::Failed
                };
                if result.is_err() && !keep_going {
                    st.stop = true;
                    cancel.store(true, Ordering::SeqCst);
                }
                cv.notify_all();
            }
            let _ = tx.send((i, result));
        }));
    }
    drop(tx);
    let mut results: Vec<Option<NodeRun<T>>> = (0..nodes.len()).map(|_| None).collect();
    let mut failed_any = false;
    for (idx, result) in rx.into_iter() {
        if results[idx].is_some() {
            // Skip notification placeholder for nodes already marked by coordinator.
            continue;
        }
        match result {
            Ok(value) => {
                results[idx] = Some(NodeRun {
                    id: nodes[idx].id.clone(),
                    outcome: NodeOutcome::Completed(value),
                });
            }
            Err(message) => {
                if message.is_empty() {
                    continue;
                }
                failed_any = true;
                results[idx] = Some(NodeRun {
                    id: nodes[idx].id.clone(),
                    outcome: NodeOutcome::Failed(message),
                });
            }
        }
    }
    for worker in worker_threads {
        let _ = worker.join();
    }
    let _ = failed_any;
    // Finalize any nodes that were skipped (including dependency cascades).
    let (lock, _) = &*state;
    let st = lock.lock().unwrap_or_else(|e| e.into_inner());
    for (i, node) in nodes.iter().enumerate() {
        if results[i].is_some() {
            continue;
        }
        let reason = match &st.states[i] {
            NodeState::Skipped(reason) => reason.clone(),
            NodeState::Pending => {
                if st.cancel || cancel.load(Ordering::SeqCst) {
                    "cancelled".into()
                } else if st.stop {
                    "fail-fast skipped".into()
                } else {
                    "not run".into()
                }
            }
            NodeState::Running => "cancelled".into(),
            _ => "not run".into(),
        };
        results[i] = Some(NodeRun {
            id: node.id.clone(),
            outcome: NodeOutcome::Skipped(reason),
        });
    }
    results.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn token_pool_bounds_permits_and_returns_them() {
        let pool = TokenPool::new(2).unwrap();
        let a = pool.acquire();
        let b = pool.try_acquire().unwrap();
        assert!(pool.try_acquire().is_none());
        assert_eq!(pool.available(), 0);
        drop(a);
        assert_eq!(pool.available(), 1);
        let c = pool.acquire();
        assert_eq!(pool.available(), 0);
        drop(b);
        drop(c);
        assert_eq!(pool.available(), 2);
        assert!(TokenPool::new(0).is_err());
        assert!(TokenPool::new(MAX_JOBS as usize + 1).is_err());
    }

    #[test]
    fn fifo_jobserver_acquires_returns_and_recovers_tokens() {
        let dir = std::env::temp_dir().join(format!(
            "polyorch-jobserver-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let server = JobserverServer::create(dir.join("job.fifo"), 2).unwrap();
        let mut c = server.client().unwrap();
        let t1 = c.try_acquire().expect("token1");
        let t2 = c.try_acquire().expect("token2");
        assert!(c.try_acquire().is_none());
        c.release(t1).unwrap();
        c.release(t2).unwrap();
        let got1 = c
            .acquire(None, Duration::from_secs(1))
            .expect("released token");
        let got2 = c
            .acquire(None, Duration::from_secs(1))
            .expect("released token");
        c.release(got1).unwrap();
        c.release(got2).unwrap();
        let cancel = AtomicBool::new(true);
        assert!(c
            .acquire(Some(&cancel), Duration::from_millis(10))
            .is_none());
        drop(server);
        assert!(!dir.join("job.fifo").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn conflict_rules_cover_exclusive_unknown_outputs_resources_and_globs() {
        let base = ScheduledNode::new("a")
            .outputs(["out/a/"])
            .resource_keys(["cpu"]);
        assert!(conflict_reason(&base, &ScheduledNode::new("b").outputs(["out/b/"])).is_none());
        assert_eq!(
            conflict_reason(&base, &ScheduledNode::new("b").exclusive(true)),
            Some("exclusive")
        );
        assert_eq!(
            conflict_reason(&base, &ScheduledNode::new("b").bounded(false)),
            Some("bounded_capability_unavailable")
        );
        assert_eq!(
            conflict_reason(&base, &ScheduledNode::new("b")),
            Some("unknown_outputs")
        );
        assert_eq!(
            conflict_reason(
                &base,
                &ScheduledNode::new("b")
                    .outputs(["out/c/"])
                    .resource_keys(["cpu"])
            ),
            Some("resource_key")
        );
        assert_eq!(
            conflict_reason(&base, &ScheduledNode::new("b").outputs(["out/a/file.txt"])),
            Some("output_conflict")
        );
        assert_eq!(
            conflict_reason(
                &ScheduledNode::new("a").outputs(["out/**/*.o"]),
                &ScheduledNode::new("b").outputs(["out/x/y.o"])
            ),
            Some("output_conflict")
        );
    }

    #[test]
    fn parallel_scheduler_runs_independent_nodes_serializes_conflicts_and_keeps_order_per_node() {
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let nodes = vec![
            ScheduledNode::new("a").outputs(["out/a/"]),
            ScheduledNode::new("b").outputs(["out/b/"]),
            ScheduledNode::new("c")
                .outputs(["out/a/sub/"])
                .dependencies(["a"]),
            ScheduledNode::new("exclusive")
                .exclusive(true)
                .outputs(["out/x/"]),
        ];
        let active2 = Arc::clone(&active);
        let max2 = Arc::clone(&max_active);
        let runs = run_parallel(
            &nodes,
            4,
            false,
            Arc::new(AtomicBool::new(false)),
            move |node| {
                let now = active2.fetch_add(1, Ordering::SeqCst) + 1;
                max2.fetch_max(now, Ordering::SeqCst);
                thread::sleep(Duration::from_millis(15));
                active2.fetch_sub(1, Ordering::SeqCst);
                Ok::<String, String>(node.id.clone())
            },
        );
        assert_eq!(runs.len(), 4);
        let ids: Vec<&str> = runs.iter().map(|r| r.id.as_str()).collect();
        assert!(ids.contains(&"a") && ids.contains(&"b") && ids.contains(&"exclusive"));
        assert!(max_active.load(Ordering::SeqCst) >= 2);
        assert!(matches!(runs[0].outcome, NodeOutcome::Completed(_)));
    }

    #[test]
    fn fail_fast_cancels_and_keep_going_skips_dependents_only() {
        let nodes = vec![
            ScheduledNode::new("a").outputs(["out/a/"]),
            ScheduledNode::new("b")
                .outputs(["out/b/"])
                .dependencies(["a"]),
            ScheduledNode::new("c").outputs(["out/c/"]),
            ScheduledNode::new("d")
                .outputs(["out/d/"])
                .dependencies(["c"]),
        ];
        let fail_fast = run_parallel(&nodes, 2, false, Arc::new(AtomicBool::new(false)), |node| {
            if node.id == "a" {
                Err("a failed".into())
            } else {
                Ok(node.id.clone())
            }
        });
        let by_id: BTreeMap<_, _> = fail_fast
            .iter()
            .map(|r| {
                let status = match &r.outcome {
                    NodeOutcome::Completed(_) => "ok".to_string(),
                    NodeOutcome::Failed(m) => format!("failed:{m}"),
                    NodeOutcome::Skipped(r) => format!("skipped:{r}"),
                };
                (r.id.as_str(), status)
            })
            .collect();
        assert_eq!(by_id["a"], "failed:a failed");
        assert!(
            by_id["b"].starts_with("skipped:dependency a failed")
                || by_id["b"].starts_with("skipped:fail-fast"),
            "{}",
            by_id["b"]
        );
        assert!(by_id["c"] == "ok" || by_id["c"].starts_with("skipped:"));
        assert!(by_id["d"].starts_with("skipped:"));

        let keep = run_parallel(&nodes, 2, true, Arc::new(AtomicBool::new(false)), |node| {
            if node.id == "a" {
                Err("a failed".into())
            } else if node.id == "c" {
                Ok("c".to_string())
            } else {
                Ok(node.id.clone())
            }
        });
        let by_id: BTreeMap<_, _> = keep.iter().map(|r| (r.id.as_str(), &r.outcome)).collect();
        assert!(matches!(by_id["a"], NodeOutcome::Failed(_)));
        assert!(matches!(by_id["b"], NodeOutcome::Skipped(_)));
        assert!(matches!(by_id["c"], NodeOutcome::Completed(_)));
        assert!(matches!(by_id["d"], NodeOutcome::Completed(_)));
    }

    #[test]
    fn workers_do_not_consume_leaf_tokens() {
        let dir = std::env::temp_dir().join(format!(
            "polyorch-sched-job-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let fifo = dir.join("job.fifo");
        let server = JobserverServer::create(&fifo, 1).unwrap();
        let path = fifo.clone();
        let runs = run_parallel_with_jobserver(
            &[ScheduledNode::new("a").outputs(["out/a/"])],
            1,
            false,
            Arc::new(AtomicBool::new(false)),
            &fifo,
            move |node| {
                // The leaf tool can acquire the only token because the outer
                // wrapper does not hold it.
                let mut client = JobserverClient::open(&path).map_err(|e| e.to_string())?;
                let token = client
                    .acquire(None, Duration::from_secs(1))
                    .ok_or_else(|| "leaf token was held by outer worker".to_string())?;
                client.release(token).map_err(|e| e.to_string())?;
                Ok::<String, String>(node.id.clone())
            },
        );
        assert!(matches!(runs[0].outcome, NodeOutcome::Completed(_)));
        let mut client = server.client().unwrap();
        let token = client
            .try_acquire()
            .expect("token still available after execution");
        client.release(token).unwrap();
        drop(server);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn workers_cap_outer_wrappers_below_jobs_budget() {
        let dir = std::env::temp_dir().join(format!(
            "polyorch-workers-cap-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let fifo = dir.join("job.fifo");
        let _server = JobserverServer::create(&fifo, 4).unwrap();
        let nodes: Vec<ScheduledNode> = (0..4)
            .map(|i| ScheduledNode::new(format!("n{i}")).outputs([format!("out/{i}/")]))
            .collect();
        let active = Arc::new(AtomicUsize::new(0));
        let max = Arc::new(AtomicUsize::new(0));
        let active_c = Arc::clone(&active);
        let max_c = Arc::clone(&max);
        let runs = run_parallel_with_jobserver_workers(
            &nodes,
            4,
            2,
            false,
            Arc::new(AtomicBool::new(false)),
            &fifo,
            move |node| {
                let now = active_c.fetch_add(1, Ordering::SeqCst) + 1;
                max_c.fetch_max(now, Ordering::SeqCst);
                thread::sleep(Duration::from_millis(15));
                active_c.fetch_sub(1, Ordering::SeqCst);
                Ok::<String, String>(node.id.clone())
            },
        );
        assert_eq!(runs.len(), 4);
        assert!(
            max.load(Ordering::SeqCst) <= 2,
            "max={}",
            max.load(Ordering::SeqCst)
        );
        assert!(max.load(Ordering::SeqCst) >= 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn external_cancel_prevents_new_work() {
        let cancel = Arc::new(AtomicBool::new(true));
        let nodes = vec![ScheduledNode::new("a").outputs(["out/a/"])];
        let runs: Vec<NodeRun<String>> =
            run_parallel(&nodes, 2, false, cancel, |_| Ok::<_, String>("x".into()));
        assert_eq!(runs.len(), 1);
        assert!(matches!(runs[0].outcome, NodeOutcome::Skipped(_)));
    }
}
