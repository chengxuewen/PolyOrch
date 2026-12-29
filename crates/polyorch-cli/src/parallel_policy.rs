//! Parallel build resource policy: config/env/CLI resolution and host observations.
//!
//! Resolution policy (D101): CLI > POLYORCH_JOBS/POLYORCH_WORKERS > [parallel]
//! over the auto default. Host observations (effective CPU count, available
//! memory) are kept out of lock and plan identity.

use polyorch_config::{Config, ParallelSetting};
use polyorch_core::diag::{Diagnostic, PolyError};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

pub(crate) const MAX_JOBS: u32 = 256;
pub(crate) const MIN_MEMORY_RESERVE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RequestedParallel {
    pub(crate) jobs: ParallelSetting,
    pub(crate) workers: ParallelSetting,
    pub(crate) jobs_source: &'static str,
    pub(crate) workers_source: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MemoryObservation {
    pub(crate) total_bytes: Option<u64>,
    pub(crate) available_bytes: Option<u64>,
    pub(crate) reserve_bytes: Option<u64>,
    pub(crate) guard_available: bool,
}

impl MemoryObservation {
    pub(crate) fn unavailable() -> Self {
        Self {
            total_bytes: None,
            available_bytes: None,
            reserve_bytes: None,
            guard_available: false,
        }
    }

    pub(crate) fn from_parts(total_bytes: u64, available_bytes: u64) -> Self {
        let reserve = std::cmp::max(MIN_MEMORY_RESERVE_BYTES, total_bytes / 3);
        Self {
            total_bytes: Some(total_bytes),
            available_bytes: Some(available_bytes),
            reserve_bytes: Some(reserve),
            guard_available: true,
        }
    }

    pub(crate) fn low(&self) -> bool {
        match (self.available_bytes, self.reserve_bytes) {
            (Some(available), Some(reserve)) => available < reserve,
            _ => false,
        }
    }

    pub(crate) fn status(&self) -> &'static str {
        if !self.guard_available {
            "unavailable"
        } else if self.low() {
            "low"
        } else {
            "ok"
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ResolvedParallel {
    pub(crate) jobs: u32,
    pub(crate) workers: u32,
    pub(crate) jobs_source: &'static str,
    pub(crate) workers_source: &'static str,
    pub(crate) effective_cpus: u32,
    pub(crate) memory: MemoryObservation,
}

impl ResolvedParallel {
    pub(crate) fn runtime_json(&self) -> Value {
        json!({
            "jobs": self.jobs,
            "workers": self.workers,
            "jobsSource": self.jobs_source,
            "workersSource": self.workers_source,
            "effectiveCpus": self.effective_cpus,
            "memoryGuard": {
                "status": self.memory.status(),
                "guardAvailable": self.memory.guard_available,
                "reserveBytes": self.memory.reserve_bytes,
                "totalBytes": self.memory.total_bytes,
                "availableBytes": self.memory.available_bytes,
            }
        })
    }
}

fn invalid_arg(message: impl Into<String>) -> PolyError {
    PolyError::validation(Diagnostic::error(
        "POLYORCH_USAGE_INVALID_ARGUMENT",
        message.into(),
    ))
}

pub(crate) fn parse_cli_setting(flag: &str, value: &str) -> Result<ParallelSetting, PolyError> {
    let trimmed = value.trim();
    if trimmed == "auto" {
        return Ok(ParallelSetting::Auto);
    }
    let count: u32 = trimmed.parse().map_err(|_| {
        invalid_arg(format!(
            "{flag} requires `auto` or an integer 1..={MAX_JOBS} (got `{value}`)"
        ))
    })?;
    if count == 0 || count > MAX_JOBS {
        return Err(invalid_arg(format!(
            "{flag} requires `auto` or an integer 1..={MAX_JOBS} (got `{value}`)"
        )));
    }
    Ok(ParallelSetting::Fixed(count))
}

fn parse_env_setting(name: &str, value: &str) -> Result<ParallelSetting, PolyError> {
    let trimmed = value.trim();
    if trimmed == "auto" {
        return Ok(ParallelSetting::Auto);
    }
    let count: u32 = trimmed.parse().map_err(|_| {
        invalid_arg(format!(
            "{name} requires `auto` or an integer 1..={MAX_JOBS} (got `{value}`)"
        ))
    })?;
    if count == 0 || count > MAX_JOBS {
        return Err(invalid_arg(format!(
            "{name} requires `auto` or an integer 1..={MAX_JOBS} (got `{value}`)"
        )));
    }
    Ok(ParallelSetting::Fixed(count))
}

fn choose_setting(
    cli: Option<ParallelSetting>,
    env_name: &str,
    env_value: Option<&str>,
    config_value: ParallelSetting,
) -> Result<(ParallelSetting, &'static str), PolyError> {
    if let Some(value) = cli {
        return Ok((value, "cli"));
    }
    if let Some(raw) = env_value {
        return Ok((parse_env_setting(env_name, raw)?, "env"));
    }
    let source = match config_value {
        ParallelSetting::Fixed(_) => "config",
        ParallelSetting::Auto => "auto",
    };
    Ok((config_value, source))
}

fn env_string(name: &str) -> Option<String> {
    match std::env::var(name) {
        Ok(value) => Some(value),
        Err(std::env::VarError::NotPresent) => None,
        Err(std::env::VarError::NotUnicode(_)) => Some(String::new()),
    }
}

/// Resolve requested settings without host observations (safe for deterministic plan output).
pub(crate) fn resolve_requested(
    config: &Config,
    cli_jobs: Option<ParallelSetting>,
    cli_workers: Option<ParallelSetting>,
) -> Result<RequestedParallel, PolyError> {
    let env_jobs = env_string("POLYORCH_JOBS");
    let env_workers = env_string("POLYORCH_WORKERS");
    let (jobs, jobs_source) = choose_setting(
        cli_jobs,
        "POLYORCH_JOBS",
        env_jobs.as_deref(),
        config.parallel.jobs,
    )?;
    let (workers, workers_source) = choose_setting(
        cli_workers,
        "POLYORCH_WORKERS",
        env_workers.as_deref(),
        config.parallel.workers,
    )?;
    if let (ParallelSetting::Fixed(jobs_count), ParallelSetting::Fixed(workers_count)) =
        (jobs, workers)
    {
        if workers_count > jobs_count {
            return Err(invalid_arg(format!(
                "workers ({workers_count}) must be <= jobs ({jobs_count})"
            )));
        }
    }
    Ok(RequestedParallel {
        jobs,
        workers,
        jobs_source,
        workers_source,
    })
}

/// Deterministic plan policy JSON: setting values + source, no host values.
pub(crate) fn policy_json(requested: &RequestedParallel) -> Value {
    json!({
        "jobs": setting_json(requested.jobs),
        "workers": setting_json(requested.workers),
        "jobsSource": requested.jobs_source,
        "workersSource": requested.workers_source,
    })
}

fn setting_json(setting: ParallelSetting) -> Value {
    match setting {
        ParallelSetting::Auto => json!("auto"),
        ParallelSetting::Fixed(n) => json!(n),
    }
}

pub(crate) fn auto_jobs(effective_cpus: u32) -> u32 {
    let cpus = effective_cpus.max(1);
    ((u64::from(cpus) * 2) / 3).max(1).min(u64::from(MAX_JOBS)) as u32
}

pub(crate) fn effective_cpu_count() -> u32 {
    let mut count = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(1);
    if let Some(quota) = cgroup_cpu_quota() {
        count = count.min(quota);
    }
    count.max(1)
}

fn cgroup_cpu_quota() -> Option<u32> {
    let text = std::fs::read_to_string("/sys/fs/cgroup/cpu.max").ok()?;
    let mut parts = text.split_whitespace();
    let quota = parts.next()?;
    let period = parts.next()?.parse::<u64>().ok()?;
    if quota == "max" || period == 0 {
        return None;
    }
    let quota = quota.parse::<u64>().ok()?;
    if quota == 0 {
        return None;
    }
    Some(((quota / period).max(1)) as u32)
}

pub(crate) fn observe_memory() -> MemoryObservation {
    if !cfg!(target_os = "linux") {
        return MemoryObservation::unavailable();
    }
    let Ok(text) = std::fs::read_to_string("/proc/meminfo") else {
        return MemoryObservation::unavailable();
    };
    parse_proc_meminfo(&text)
}

pub(crate) fn parse_proc_meminfo(text: &str) -> MemoryObservation {
    let mut total_kib: Option<u64> = None;
    let mut available_kib: Option<u64> = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kib = parse_kib(rest);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            available_kib = parse_kib(rest);
        }
    }
    match (total_kib, available_kib) {
        (Some(total), Some(available)) => MemoryObservation::from_parts(
            total.saturating_mul(1024),
            available.saturating_mul(1024),
        ),
        _ => MemoryObservation::unavailable(),
    }
}

fn parse_kib(rest: &str) -> Option<u64> {
    rest.split_whitespace().next()?.parse::<u64>().ok()
}

pub(crate) fn resolve_effective(
    requested: &RequestedParallel,
) -> Result<ResolvedParallel, PolyError> {
    resolve_with_observation(requested, effective_cpu_count(), observe_memory())
}

pub(crate) fn resolve_with_observation(
    requested: &RequestedParallel,
    effective_cpus: u32,
    memory: MemoryObservation,
) -> Result<ResolvedParallel, PolyError> {
    let effective_cpus = effective_cpus.max(1);
    let jobs = match requested.jobs {
        ParallelSetting::Auto => auto_jobs(effective_cpus),
        ParallelSetting::Fixed(n) => n,
    };
    let workers = match requested.workers {
        ParallelSetting::Auto => jobs,
        ParallelSetting::Fixed(n) => n,
    };
    if workers == 0 || jobs == 0 || workers > jobs || jobs > MAX_JOBS {
        return Err(invalid_arg(format!(
            "workers ({workers}) must be in 1..=jobs ({jobs}); jobs must be 1..={MAX_JOBS}"
        )));
    }
    Ok(ResolvedParallel {
        jobs,
        workers,
        jobs_source: requested.jobs_source,
        workers_source: requested.workers_source,
        effective_cpus,
        memory,
    })
}

pub(crate) fn resolve_for_config(
    config: &Config,
    cli_jobs: Option<ParallelSetting>,
    cli_workers: Option<ParallelSetting>,
) -> Result<ResolvedParallel, PolyError> {
    let requested = resolve_requested(config, cli_jobs, cli_workers)?;
    resolve_effective(&requested)
}

/// Human-readable pre-run summary including resolved host observations.
pub(crate) fn summary_line(resolved: &ResolvedParallel) -> String {
    let memory = match (
        resolved.memory.guard_available,
        resolved.memory.reserve_bytes,
        resolved.memory.total_bytes,
    ) {
        (true, Some(reserve), Some(total)) => format!(
            "memory guard ok (reserve {} of {}, status {})",
            format_bytes(reserve),
            format_bytes(total),
            resolved.memory.status()
        ),
        (true, Some(reserve), None) => {
            format!(
                "memory guard reserve {} (status {})",
                format_bytes(reserve),
                resolved.memory.status()
            )
        }
        _ => "memoryGuard=unavailable (CPU-only)".to_string(),
    };
    format!(
        "parallel: {} jobs / {} workers ({} jobs from {}, {} workers from {}, {} effective CPUs; {})",
        resolved.jobs,
        resolved.workers,
        resolved.jobs,
        resolved.jobs_source,
        resolved.workers,
        resolved.workers_source,
        resolved.effective_cpus,
        memory
    )
}

fn format_bytes(bytes: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    const GIB: u64 = 1024 * MIB;
    if bytes >= GIB {
        format!("{:.1}GiB", bytes as f64 / GIB as f64)
    } else {
        format!("{}MiB", bytes / MIB)
    }
}

pub(crate) fn create_jobserver(
    path: &Path,
    tokens: u32,
) -> Result<Option<polyorch_core::parallel::JobserverServer>, PolyError> {
    if tokens == 0 || tokens > MAX_JOBS {
        return Err(invalid_arg(format!(
            "jobserver tokens must be 1..={MAX_JOBS} (got {tokens})"
        )));
    }
    polyorch_core::parallel::JobserverServer::create(path, tokens as usize)
        .map(Some)
        .map_err(|error| {
            PolyError::validation(
                Diagnostic::error(
                    "POLYORCH_PLATFORM_JOBSERVER_UNAVAILABLE",
                    format!(
                        "cannot create shared parallel jobserver FIFO: {}",
                        error.diagnostic.message
                    ),
                )
                .with_help(
                    "Run with --jobs 1 for sequential execution, or fix the run directory/FIFO environment.",
                ),
            )
        })
}

/// Environment delta for native tools that cooperate with the shared FIFO jobserver.
/// Deliberately omits explicit per-tool parallel levels so tools join the shared pool.
pub(crate) fn jobserver_env(path: &Path) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    env.insert(
        "MAKEFLAGS".to_string(),
        format!("--jobserver-auth=fifo:{} -j", path.display()),
    );
    env
}

pub(crate) fn fixed_cmake_env(jobs: u32) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    env.insert("CMAKE_BUILD_PARALLEL_LEVEL".to_string(), jobs.to_string());
    env
}

pub(crate) fn fixed_cargo_env(jobs: u32) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    env.insert("CARGO_BUILD_JOBS".to_string(), jobs.to_string());
    env
}

pub(crate) fn memory_guard_wait<F, G>(mut observe: F, is_cancelled: G, poll: Duration) -> bool
where
    F: FnMut() -> MemoryObservation,
    G: Fn() -> bool,
{
    loop {
        if is_cancelled() {
            return false;
        }
        if !observe().low() {
            return true;
        }
        std::thread::sleep(poll);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use polyorch_config::Parallel;

    fn config_with(jobs: ParallelSetting, workers: ParallelSetting) -> Config {
        let mut config = Config::parse(
            r#"
[workspace]
name = "parallel-policy-test"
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
        config.parallel = Parallel { jobs, workers };
        config
    }

    fn requested(jobs: ParallelSetting, workers: ParallelSetting) -> RequestedParallel {
        RequestedParallel {
            jobs,
            workers,
            jobs_source: "test",
            workers_source: "test",
        }
    }

    #[test]
    fn auto_jobs_formula_and_bounds() {
        assert_eq!(auto_jobs(0), 1);
        assert_eq!(auto_jobs(1), 1);
        assert_eq!(auto_jobs(2), 1);
        assert_eq!(auto_jobs(3), 2);
        assert_eq!(auto_jobs(4), 2);
        assert_eq!(auto_jobs(8), 5);
        assert_eq!(auto_jobs(12), 8);
        assert_eq!(auto_jobs(16), 10);
        assert_eq!(auto_jobs(1000), 256);
    }

    #[test]
    fn override_precedence_is_cli_env_config_auto() {
        let config = config_with(ParallelSetting::Fixed(6), ParallelSetting::Fixed(3));
        let selected = choose_setting(
            Some(ParallelSetting::Fixed(2)),
            "POLYORCH_JOBS",
            Some("4"),
            config.parallel.jobs,
        )
        .unwrap();
        assert_eq!(selected, (ParallelSetting::Fixed(2), "cli"));
        let selected =
            choose_setting(None, "POLYORCH_JOBS", Some("4"), config.parallel.jobs).unwrap();
        assert_eq!(selected, (ParallelSetting::Fixed(4), "env"));
        let selected = choose_setting(None, "POLYORCH_JOBS", None, config.parallel.jobs).unwrap();
        assert_eq!(selected, (ParallelSetting::Fixed(6), "config"));
        let selected = choose_setting(None, "POLYORCH_JOBS", None, ParallelSetting::Auto).unwrap();
        assert_eq!(selected, (ParallelSetting::Auto, "auto"));
        let err = parse_env_setting("POLYORCH_JOBS", "many").unwrap_err();
        assert_eq!(err.code(), "POLYORCH_USAGE_INVALID_ARGUMENT");
        let err = parse_cli_setting("--jobs", "0").unwrap_err();
        assert_eq!(err.code(), "POLYORCH_USAGE_INVALID_ARGUMENT");
    }

    #[test]
    fn effective_resolution_enforces_workers_le_jobs() {
        let resolved = resolve_with_observation(
            &requested(ParallelSetting::Auto, ParallelSetting::Auto),
            12,
            MemoryObservation::from_parts(8 * 1024 * 1024 * 1024, 6 * 1024 * 1024 * 1024),
        )
        .unwrap();
        assert_eq!(resolved.jobs, 8);
        assert_eq!(resolved.workers, 8);
        assert_eq!(resolved.memory.status(), "ok");
        assert!(summary_line(&resolved).contains("8 jobs / 8 workers"));
        let err = resolve_with_observation(
            &requested(ParallelSetting::Fixed(4), ParallelSetting::Fixed(5)),
            8,
            MemoryObservation::unavailable(),
        )
        .unwrap_err();
        assert_eq!(err.code(), "POLYORCH_USAGE_INVALID_ARGUMENT");
    }

    #[test]
    fn jobserver_env_omits_explicit_parallel_levels_and_fixed_env_sets_them() {
        let env = jobserver_env(Path::new("/tmp/jobs.fifo"));
        assert!(env["MAKEFLAGS"].contains("--jobserver-auth=fifo:/tmp/jobs.fifo"));
        assert!(!env.contains_key("CMAKE_BUILD_PARALLEL_LEVEL"));
        assert!(!env.contains_key("CARGO_BUILD_JOBS"));
        assert_eq!(fixed_cmake_env(4)["CMAKE_BUILD_PARALLEL_LEVEL"], "4");
        assert_eq!(fixed_cargo_env(3)["CARGO_BUILD_JOBS"], "3");
    }

    #[test]
    fn jobserver_create_failure_fails_closed_for_jobs_gt_one() {
        let dir = std::env::temp_dir().join(format!(
            "polyorch-jobserver-fail-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let regular = dir.join("not-a-dir");
        std::fs::write(&regular, "x").unwrap();
        let fifo_under_file = regular.join("job.fifo");
        let err = match create_jobserver(&fifo_under_file, 2) {
            Ok(_) => panic!("expected fail-closed jobserver error"),
            Err(err) => err,
        };
        assert_eq!(err.code(), "POLYORCH_PLATFORM_JOBSERVER_UNAVAILABLE");
        assert!(create_jobserver(&fifo_under_file, 0).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn memory_guard_waits_until_probe_reports_headroom_and_honors_cancel() {
        let probes = std::rc::Rc::new(std::cell::RefCell::new(vec![
            MemoryObservation::from_parts(8 * 1024 * 1024 * 1024, 100),
            MemoryObservation::from_parts(8 * 1024 * 1024 * 1024, 100),
            MemoryObservation::from_parts(8 * 1024 * 1024 * 1024, 6 * 1024 * 1024 * 1024),
        ]));
        let p = std::rc::Rc::clone(&probes);
        let ok = memory_guard_wait(
            move || {
                let mut seq = p.borrow_mut();
                if seq.len() > 1 {
                    seq.remove(0)
                } else {
                    seq[0].clone()
                }
            },
            || false,
            Duration::from_millis(0),
        );
        assert!(ok);
        assert_eq!(probes.borrow().len(), 1);
        let low = MemoryObservation::from_parts(8 * 1024 * 1024 * 1024, 100);
        assert!(!memory_guard_wait(
            || low.clone(),
            || true,
            Duration::from_millis(0)
        ));
    }

    #[test]
    fn proc_meminfo_and_reserve_calculation() {
        let parsed = parse_proc_meminfo(
            "MemTotal:       16000000 kB\nMemFree:  1000 kB\nMemAvailable:    8000000 kB\n",
        );
        let total = 16_000_000u64 * 1024;
        let available = 8_000_000u64 * 1024;
        assert_eq!(parsed.total_bytes, Some(total));
        assert_eq!(parsed.available_bytes, Some(available));
        assert_eq!(
            parsed.reserve_bytes,
            Some(std::cmp::max(MIN_MEMORY_RESERVE_BYTES, total / 3))
        );
        assert_eq!(parsed.status(), "ok");
        assert!(!parsed.low());
        let low = MemoryObservation::from_parts(8 * 1024 * 1024 * 1024, 100 * 1024 * 1024);
        assert!(low.low());
        assert_eq!(low.status(), "low");
        let unavailable = parse_proc_meminfo("garbage\n");
        assert!(!unavailable.guard_available);
        assert_eq!(unavailable.status(), "unavailable");
    }
}
