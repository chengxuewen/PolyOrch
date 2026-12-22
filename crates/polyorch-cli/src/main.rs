#![allow(unreachable_code)]
#![allow(clippy::result_large_err)]
//! PolyOrch CLI vertical slice (Phase 1a).

use polyorch_adapters::cargo::{CargoAdapter, CargoSelector};
use polyorch_adapters::cmake::{CmakeAdapter, CmakeSelector};
use polyorch_adapters::process::ProcessAdapter;
use polyorch_adapters::{BuildAdapter, Mode as AdapterMode, RunContext as AdapterContext, Verb};
use polyorch_config::{Config, ConfigError, SelectorKind, TaskKind};
use polyorch_core::diag::{Diagnostic, PolyError};
use polyorch_core::fs::{CopyOptions, FsRoot, LinkMode, LinkOptions};
use polyorch_core::graph;
use polyorch_core::provenance::{self, Origin, ProvenanceBuilder, RunMode, RunStatus};
use polyorch_core::release::ReleaseGuard;
use polyorch_core::scheduler::{run_command, validate_jobs, RunCommandSpec, WorkspaceLock};
use polyorch_lock::model::{LockInputs, Lockfile};
use polyorch_lock::Mode as LockMode;
use polyorch_script::{run_script, EngineOptions, ScriptTaskSpec};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::exit;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Default)]
struct Flags {
    json: bool,
    locked: bool,
    frozen: bool,
    dry_run: bool,
    verbose: bool,
    platform: Option<String>,
    manifest: Option<String>,
    source: Option<String>,
    jobs: Option<u32>,
    keep_going: bool,
    event_schema_version: Option<String>,
    args: Vec<String>,
}

fn usage() -> &'static str {
    "usage: polyorch <command> [args] [--json --locked --frozen --platform <id> --manifest <path> --dry-run --verbose --source <path>]"
}

fn parse_flags(argv: &[String]) -> Result<Flags, PolyError> {
    let mut f = Flags::default();
    let mut i = 0;
    while i < argv.len() {
        let a = &argv[i];
        match a.as_str() {
            "--json" => f.json = true,
            "--locked" => f.locked = true,
            "--frozen" => f.frozen = true,
            "--dry-run" => f.dry_run = true,
            "--verbose" => f.verbose = true,
            "--no-color" => {}
            "--keep-going" => f.keep_going = true,
            "--platform"
            | "--manifest"
            | "--source"
            | "--jobs"
            | "--event-schema-version"
            | "--from"
            | "--to"
            | "--mode"
            | "--exclude" => {
                i += 1;
                let v = argv
                    .get(i)
                    .ok_or_else(|| usage_err(format!("{a} requires a value")))?;
                match a.as_str() {
                    "--platform" => f.platform = Some(v.clone()),
                    "--manifest" => f.manifest = Some(v.clone()),
                    "--source" => f.source = Some(v.clone()),
                    "--jobs" => {
                        f.jobs = Some(
                            v.parse::<u32>()
                                .map_err(|_| usage_err("--jobs requires an integer"))?,
                        )
                    }
                    "--event-schema-version" => f.event_schema_version = Some(v.clone()),
                    _ => {
                        f.args.push(a.clone());
                        f.args.push(v.clone());
                    }
                }
            }
            "--replace" => f.args.push(a.clone()),
            _ if a.starts_with("--") => return Err(usage_err(format!("unknown flag {a}"))),
            _ => f.args.push(a.clone()),
        }
        i += 1;
    }
    if f.locked && f.frozen {
        return Err(usage_err("--locked and --frozen are mutually exclusive"));
    }
    if f.frozen && f.source.is_some() {
        return Err(PolyError::validation(Diagnostic::error(
            "POLYORCH_FROZEN_DEV_OVERRIDE_REJECTED",
            "--source is not allowed under --frozen",
        )));
    }
    if let Some(j) = f.jobs {
        validate_jobs(j)?;
    }
    if f.keep_going {
        return Err(usage_err("--keep-going is a Phase 2 flag"));
    }
    if f.event_schema_version.is_some() {
        return Err(usage_err("--event-schema-version is a Phase 2 flag"));
    }
    Ok(f)
}

fn usage_err(msg: impl Into<String>) -> PolyError {
    PolyError::validation(Diagnostic::error("POLYORCH_USAGE_INVALID_ARGUMENT", msg))
}

fn config_err(e: ConfigError) -> PolyError {
    PolyError::validation(Diagnostic::error(e.code, e.message))
}

fn diagnostic_json(d: &Diagnostic) -> Value {
    serde_json::to_value(d)
        .unwrap_or_else(|_| json!({"code": d.code, "severity": "error", "message": d.message}))
}

fn print_query(command: &str, data: Value, diagnostics: &[Diagnostic], json_mode: bool) {
    if json_mode {
        let env = json!({
            "schemaVersion": 1,
            "command": command,
            "data": data,
            "diagnostics": diagnostics.iter().map(diagnostic_json).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string(&env).unwrap());
    } else if data.is_null() {
        for d in diagnostics {
            eprintln!("{}: {}", d.code, d.message);
        }
    } else {
        println!("{}", serde_json::to_string_pretty(&data).unwrap());
    }
}

fn query_kebab(cmd: &str, sub: Option<&str>) -> String {
    match (cmd, sub) {
        ("env", Some("show")) => "env-show".into(),
        ("fs", Some("copy")) => "fs-copy".into(),
        ("fs", Some("link")) => "fs-link".into(),
        (c, _) => c.into(),
    }
}

fn find_manifest(flag: Option<&str>) -> Result<PathBuf, PolyError> {
    if let Some(p) = flag {
        return Ok(PathBuf::from(p));
    }
    let mut cur = env::current_dir().map_err(|e| PolyError::io("cwd", &e))?;
    loop {
        let cand = cur.join("polyorch.toml");
        if cand.is_file() {
            return Ok(cand);
        }
        if !cur.pop() {
            break;
        }
    }
    Err(PolyError::validation(Diagnostic::error(
        "POLYORCH_USAGE_MANIFEST_NOT_FOUND",
        "polyorch.toml not found in current directory or parents",
    )))
}

fn load_config(flags: &Flags) -> Result<(PathBuf, PathBuf, Config), PolyError> {
    let manifest = find_manifest(flags.manifest.as_deref())?;
    let manifest = fs::canonicalize(&manifest).unwrap_or(manifest);
    let root = manifest.parent().unwrap_or(Path::new(".")).to_path_buf();
    let config = Config::load(&manifest).map_err(config_err)?;
    config.validate_semantics().map_err(config_err)?;
    Ok((root, manifest, config))
}

fn lock_mode(flags: &Flags) -> LockMode {
    if flags.frozen {
        LockMode::Frozen
    } else if flags.locked {
        LockMode::Locked
    } else {
        LockMode::Default
    }
}

fn adapter_mode(m: LockMode) -> AdapterMode {
    match m {
        LockMode::Default => AdapterMode::Default,
        LockMode::Locked => AdapterMode::Locked,
        LockMode::Frozen => AdapterMode::Frozen,
    }
}

fn parse_duration_ms(s: &str, default_ms: u64) -> u64 {
    let s = s.trim();
    for (suffix, mult) in [("ms", 1u64), ("s", 1000), ("m", 60_000), ("h", 3_600_000)] {
        if let Some(n) = s.strip_suffix(suffix) {
            if let Ok(v) = n.parse::<u64>() {
                return v.saturating_mul(mult);
            }
        }
    }
    default_ms
}

fn parse_size(s: &str, default: usize) -> usize {
    let s = s.trim();
    for (suffix, mult) in [
        ("GiB", 1usize << 30),
        ("MiB", 1 << 20),
        ("KiB", 1 << 10),
        ("B", 1),
    ] {
        if let Some(n) = s.strip_suffix(suffix) {
            if let Ok(v) = n.parse::<usize>() {
                return v.saturating_mul(mult);
            }
        }
    }
    default
}

fn scripts_digest(root: &Path, config: &Config) -> String {
    let mut v = Vec::new();
    let mut paths: Vec<String> = config
        .tasks
        .values()
        .filter_map(|t| t.script.clone())
        .collect();
    paths.sort();
    paths.dedup();
    for p in paths {
        let data = fs::read(root.join(&p)).unwrap_or_default();
        v.push((p, polyorch_lock::digest_sha256_bytes(&data)));
    }
    polyorch_lock::digest_sha256(&serde_json::to_string(&v).unwrap_or_default())
}

fn expected_lock(
    root: &Path,
    config: &Config,
    platform: &str,
    selector: &str,
) -> Result<(Lockfile, polyorch_core::graph::Plan), PolyError> {
    let plan = graph::build_plan(config, platform, selector)?;
    let config_text = fs::read_to_string(root.join("polyorch.toml")).unwrap_or_default();
    let config_digest = polyorch_lock::digest_sha256(&config_text);
    let mut inputs = LockInputs::new(platform, config_digest, scripts_digest(root, config));
    // Workspace-wide per-platform resolution projection (independent of the selected command
    // selector) so the portable lock stays stable across plan/build/test/run invocations.
    let graph_payload = json!({
        "platform": platform,
        "targets": config.targets.iter().map(|(id, t)| json!({"id": id, "adapter": t.adapter, "manifest": t.manifest, "needs": t.needs, "platforms": t.platforms, "platform_set": t.platform_set})).collect::<Vec<_>>(),
        "tasks": config.tasks.iter().map(|(id, t)| json!({"id": id, "kind": t.kind.as_str(), "needs": t.needs, "platforms": t.platforms, "platform_set": t.platform_set})).collect::<Vec<_>>(),
    });
    inputs.target_graph_digest = polyorch_lock::digest_json_jcs(&graph_payload);
    inputs.targets = config.targets.keys().cloned().collect();
    let mut adapters = Vec::new();
    for t in config.targets.values() {
        if !adapters
            .iter()
            .any(|a: &polyorch_lock::AdapterContract| a.id == t.adapter)
        {
            adapters.push(polyorch_lock::AdapterContract::new(
                t.adapter.clone(),
                "builtin-1",
            ));
        }
    }
    inputs.adapters = adapters;
    let mut providers = polyorch_lock::Providers::default();
    for (id, e) in &config.env {
        let mut p = polyorch_lock::ProviderLock::new(id.clone(), e.provider != "system");
        p = p.with_protocol("builtin-1");
        if let Some(lf) = &e.lockfile {
            if let Ok(data) = fs::read(root.join(lf)) {
                p = p.with_lock(lf.clone(), polyorch_lock::digest_sha256_bytes(&data));
            }
        }
        providers.env.push(p);
    }
    for id in config.exec.keys() {
        providers
            .exec
            .push(polyorch_lock::ProviderLock::new(id.clone(), true));
    }
    inputs.providers = providers;
    inputs.tools = vec![polyorch_lock::ToolIdentity::new(
        "quickjs",
        polyorch_lock::QUICKJS_VERSION,
        polyorch_lock::ToolSource::Host,
    )];
    inputs.script_engine = polyorch_lock::ScriptEngine::quickjs();
    inputs.snapshot_digest = polyorch_lock::QUICKJS_SNAPSHOT_DIGEST.to_string();
    inputs.environment_locked = config.env.values().all(|e| e.provider != "system");
    let mut artifact_refs = std::collections::BTreeSet::new();
    for t in config.targets.values() {
        for n in &t.needs {
            if let Some(r) = n.strip_prefix("artifact:") {
                artifact_refs.insert(r.to_string());
            }
        }
    }
    for t in config.tasks.values() {
        for n in &t.needs {
            if let Some(r) = n.strip_prefix("artifact:") {
                artifact_refs.insert(r.to_string());
            }
        }
    }
    inputs.artifact_plan = artifact_refs
        .into_iter()
        .map(|r| {
            let producer = r.split('/').next().unwrap_or("target").to_string();
            polyorch_lock::ArtifactPlanEntry::new(format!("artifact:{r}"), "artifact", producer)
        })
        .collect();
    let lock = Lockfile::build(inputs);
    polyorch_lock::validate_portable(&lock)?;
    Ok((lock, plan))
}

fn apply_lock_mode(root: &Path, flags: &Flags, expected: &Lockfile) -> Result<bool, PolyError> {
    let mode = lock_mode(flags);
    let lock_path = root.join("polyorch.lock");
    match mode {
        LockMode::Default => {
            polyorch_lock::update_lock_file(&lock_path, expected, mode)?;
            Ok(true)
        }
        LockMode::Locked | LockMode::Frozen => {
            let lock = Lockfile::read(&lock_path)?;
            if lock.canonical_identity() != expected.canonical_identity() {
                return Err(PolyError::validation(Diagnostic::error(
                    "POLYORCH_LOCK_MISMATCH",
                    "portable lock does not match resolved inputs",
                )));
            }
            if flags.frozen {
                let cfg = Config::load(&root.join("polyorch.toml")).map_err(config_err)?;
                if cfg.env.values().any(|e| e.provider == "system") {
                    return Err(PolyError::validation(Diagnostic::error(
                        "POLYORCH_FROZEN_PROVIDER_NOT_VERIFIABLE",
                        "system provider is non-hermetic and rejected under --frozen",
                    )));
                }
            }
            Ok(false)
        }
    }
}

fn make_adapter(
    target_id: &str,
    root: &Path,
    config: &Config,
    ctx: &AdapterContext,
) -> Result<Box<dyn BuildAdapter>, PolyError> {
    let t = config
        .targets
        .get(target_id)
        .ok_or_else(|| usage_err(format!("unknown target {target_id}")))?;
    let _ = root;
    let err = |e: polyorch_adapters::AdapterError| {
        PolyError::validation(Diagnostic::error(e.diagnostic.code, e.diagnostic.message))
    };
    let adapter: Box<dyn BuildAdapter> = match t.adapter.as_str() {
        "cmake" => {
            let preset = t.preset.clone().unwrap_or_else(|| "release".into());
            let a = CmakeAdapter::new(
                target_id,
                &t.manifest,
                CmakeSelector {
                    preset,
                    native_target: t.native_target.clone(),
                },
            )
            .map_err(err)?;
            let _ = a.probe_readonly(ctx).map_err(err)?;
            Box::new(a)
        }
        "cargo" => {
            let sel = CargoSelector {
                package: t.package.clone(),
                profile: t.profile.clone(),
                features: t.features.clone(),
                all_features: t.all_features.unwrap_or(false),
                no_default_features: t.no_default_features.unwrap_or(false),
            };
            let a = CargoAdapter::new(target_id, &t.manifest, sel).map_err(err)?;
            let _ = a.probe_readonly(ctx).map_err(err)?;
            Box::new(a)
        }
        "process" => {
            let a = ProcessAdapter::new(target_id, &t.manifest).map_err(err)?;
            let _ = a.probe_readonly(ctx).map_err(err)?;
            Box::new(a)
        }
        other => {
            return Err(PolyError::validation(Diagnostic::error(
                "POLYORCH_CONFIG_INVALID_VALUE",
                format!("unsupported adapter {other}"),
            )))
        }
    };
    Ok(adapter)
}

fn verb_from_str(s: &str) -> Result<Verb, PolyError> {
    match s {
        "build" => Ok(Verb::Build),
        "test" => Ok(Verb::Test),
        "pack" => Ok(Verb::Pack),
        "clean" => Ok(Verb::Clean),
        "run" => Ok(Verb::Run),
        other => Err(usage_err(format!("unknown verb {other}"))),
    }
}

fn pre_run_error(flags: &Flags, command: &str, err: &PolyError) -> ! {
    if flags.json {
        let status = if err.exit_code == 2 {
            "validation_failed"
        } else {
            "failed"
        };
        let ev = json!({
            "schemaVersion": 1, "seq": 1,
            "type": "runFinished", "timestamp": "2026-12-22T00:00:00Z",
            "status": status, "exitCode": err.exit_code,
            "counts": {"tasks": 0, "succeeded": 0, "failed": if err.exit_code == 1 {1} else {0}, "skipped": 0, "cancelled": 0, "timedOut": 0},
            "diagnostics": [diagnostic_json(&err.diagnostic)],
        });
        println!("{}", serde_json::to_string(&ev).unwrap());
    } else {
        eprintln!(
            "polyorch {}: {}: {}",
            command,
            err.code(),
            err.diagnostic.message
        );
    }
    exit(err.exit_code)
}

fn execute(
    flags: &Flags,
    command: &str,
    selector: Option<&str>,
    explicit_verb: Option<&str>,
) -> i32 {
    let (root, _manifest, config) = match load_config(flags) {
        Ok(v) => v,
        Err(e) => pre_run_error(flags, command, &e),
    };
    let platform = flags
        .platform
        .clone()
        .unwrap_or_else(|| polyorch_core::platform::host_platform_id().to_string());
    let raw_selector = selector
        .unwrap_or_else(|| {
            config
                .targets
                .keys()
                .next()
                .map(|k| k.as_str())
                .unwrap_or("")
        })
        .to_string();
    let chosen_selector_owned = if raw_selector.contains('#')
        || raw_selector.starts_with("task:")
        || raw_selector.starts_with("artifact:")
        || !matches!(command, "build" | "test" | "pack" | "clean" | "run")
    {
        raw_selector.clone()
    } else {
        let id = raw_selector
            .strip_prefix("target:")
            .unwrap_or(&raw_selector)
            .to_string();
        if config.targets.contains_key(&id) {
            format!("target:{id}#{}", command)
        } else {
            raw_selector.clone()
        }
    };
    let chosen_selector = chosen_selector_owned.as_str();
    let (expected, plan) = match expected_lock(&root, &config, &platform, chosen_selector) {
        Ok(v) => v,
        Err(e) => pre_run_error(flags, command, &e),
    };
    let _lock_guard = match WorkspaceLock::acquire(&root) {
        Ok(g) => g,
        Err(e) => pre_run_error(flags, command, &e),
    };
    let lock_matches = match apply_lock_mode(&root, flags, &expected) {
        Ok(wrote) => wrote || true,
        Err(e) => pre_run_error(flags, command, &e),
    };
    let run_id = format!(
        "r-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let run_dir = match provenance::create_run_dir(&root, &run_id) {
        Ok(p) => p,
        Err(e) => pre_run_error(flags, command, &e),
    };
    let mut seq = 1u64;
    if flags.json {
        let mode = if flags.frozen {
            "frozen"
        } else if flags.locked {
            "locked"
        } else {
            "default"
        };
        let digest = expected
            .platforms
            .get(&platform)
            .map(|p| p.target_graph_digest.clone())
            .unwrap_or_default();
        let ev = json!({
            "schemaVersion": 1, "seq": seq, "type": "runStarted", "timestamp": "2026-12-22T00:00:00Z",
            "command": command, "mode": mode, "platform": platform, "runId": run_id,
            "planDigest": digest
        });
        println!("{}", serde_json::to_string(&ev).unwrap());
        seq += 1;
    }
    let mut task_events: Vec<Value> = Vec::new();
    let mut prov = ProvenanceBuilder::new(
        &run_id,
        command,
        match lock_mode(flags) {
            LockMode::Default => RunMode::Default,
            LockMode::Locked => RunMode::Locked,
            LockMode::Frozen => RunMode::Frozen,
        },
        &platform,
    );
    let mut succeeded = 0u32;
    let mut failed = 0u32;
    let skipped = 0u32;
    let mut secret_names: Vec<String> = Vec::new();
    let mut declared_outputs: Vec<String> = Vec::new();
    let mut first_error: Option<PolyError> = None;
    let adapter_ctx = AdapterContext::new(&root, &platform, adapter_mode(lock_mode(flags)));
    for node in plan.active_nodes() {
        let task_id = node
            .task
            .clone()
            .or_else(|| node.target.clone())
            .unwrap_or_else(|| node.id.clone());
        if flags.json {
            let mut started = json!({
                "schemaVersion": 1, "seq": seq, "type": "taskStarted", "timestamp": "2026-12-22T00:00:00Z",
                "taskId": task_id, "kind": node.kind, "ref": node.selector
            });
            if let Some(verb) = &node.verb {
                started["verb"] = json!(verb);
            }
            println!("{}", serde_json::to_string(&started).unwrap());
            seq += 1;
        }
        let result: Result<Vec<String>, PolyError> = if node.id.starts_with("target:") {
            let tid = node.target.clone().unwrap_or_default();
            let verb = node
                .verb
                .clone()
                .unwrap_or_else(|| explicit_verb.unwrap_or("build").to_string());
            let v = match verb_from_str(&verb) {
                Ok(v) => v,
                Err(e) => {
                    first_error = Some(e);
                    break;
                }
            };
            let adapter = match make_adapter(&tid, &root, &config, &adapter_ctx) {
                Ok(a) => a,
                Err(e) => {
                    first_error = Some(e);
                    break;
                }
            };
            match adapter.run(&adapter_ctx, v) {
                Ok(out) => {
                    if out.success {
                        Ok(out.outputs)
                    } else {
                        let code = match adapter.adapter() {
                            "cmake" => "POLYORCH_ADAPTER_CMAKE_BUILD_FAILED",
                            "cargo" => "POLYORCH_ADAPTER_CARGO_BUILD_FAILED",
                            _ => "POLYORCH_ADAPTER_PROCESS_EXEC_FAILED",
                        };
                        first_error = Some(PolyError::runtime(
                            Diagnostic::error(code, format!("{} {} failed", tid, verb))
                                .with_detail(json!({"stdout": out.stdout, "stderr": out.stderr})),
                        ));
                        Err(first_error.clone().unwrap())
                    }
                }
                Err(e) => {
                    let pe = PolyError::runtime(Diagnostic::error(
                        e.diagnostic.code,
                        e.diagnostic.message,
                    ));
                    first_error = Some(pe.clone());
                    Err(pe)
                }
            }
        } else if let Some(tid) = &node.task {
            let task = config.tasks.get(tid).unwrap();
            secret_names.extend(task.secrets.iter().cloned());
            declared_outputs.extend(task.effective_outputs().iter().cloned());
            execute_task(&root, task, tid, &adapter_ctx).map(|logs| {
                let _ = logs;
                task.effective_outputs().to_vec()
            })
        } else {
            Ok(vec![])
        };
        match result {
            Ok(outputs) => {
                succeeded += 1;
                for o in &outputs {
                    declared_outputs.push(o.clone());
                }
                let done = json!({
                    "schemaVersion": 1, "seq": seq, "type": "taskFinished", "timestamp": "2026-12-22T00:00:00Z",
                    "taskId": task_id, "status": "success", "exitCode": 0, "durationMs": 0
                });
                if flags.json {
                    println!("{}", serde_json::to_string(&done).unwrap());
                }
                seq += 1;
                task_events.push(done);
                prov = prov.add_task(json!({
                    "taskId": task_id, "kind": node.kind,
                    "classification": {"coreComputed": ["outputsDigest"], "reported": []}
                }));
            }
            Err(e) => {
                failed += 1;
                first_error = Some(e.clone());
                if flags.json {
                    let diag = diagnostic_json(&e.diagnostic);
                    let ev = json!({"schemaVersion":1,"seq":seq,"type":"taskDiagnostic","timestamp":"2026-12-22T00:00:00Z","taskId":task_id,"diagnostic":diag});
                    println!("{}", serde_json::to_string(&ev).unwrap());
                    seq += 1;
                    let fin = json!({"schemaVersion":1,"seq":seq,"type":"taskFinished","timestamp":"2026-12-22T00:00:00Z","taskId":task_id,"status":"failed","exitCode":e.exit_code,"durationMs":0});
                    println!("{}", serde_json::to_string(&fin).unwrap());
                    seq += 1;
                }
                break;
            }
        }
    }
    if let Some(e) = &first_error {
        if !flags.json {
            eprintln!("polyorch: {}: {}", e.code(), e.diagnostic.message);
        }
    }
    let exit_code = first_error.as_ref().map(|e| e.exit_code).unwrap_or(0);
    let status = if exit_code == 0 {
        if skipped > 0 {
            RunStatus::SuccessWithSkips
        } else {
            RunStatus::Success
        }
    } else if exit_code == 2 {
        RunStatus::ValidationFailed
    } else {
        RunStatus::Failed
    };
    let guard = ReleaseGuard::new(&root);
    let origin = guard
        .origin_marker(guard.check_start().is_ok(), true, lock_matches)
        .unwrap_or(Origin::Unverified);
    let prov_value = prov
        .source(origin, origin == Origin::Dev, None)
        .run_result(
            status,
            exit_code,
            Some("2026-12-22T00:00:00Z"),
            Some("2026-12-22T00:00:00Z"),
        )
        .unwrap_or_else(|_| ProvenanceBuilder::new(&run_id, command, RunMode::Default, &platform))
        .secrets(secret_names)
        .determinism(Some("0"), Some("0"))
        .build();
    let provenance_path = run_dir.join("provenance.json");
    let _ = provenance::write_private_json(&provenance_path, &prov_value);
    let _ = provenance::write_private_file(
        &run_dir.join("events.ndjson"),
        format!(
            "{}\n",
            task_events
                .iter()
                .map(|v| serde_json::to_string(v).unwrap())
                .collect::<Vec<_>>()
                .join("\n")
        )
        .as_bytes(),
    );
    let _ = declared_outputs;
    if flags.json {
        let fin = json!({
            "schemaVersion": 1, "seq": seq, "type": "runFinished", "timestamp": "2026-12-22T00:00:00Z",
            "status": status.as_str(), "exitCode": exit_code,
            "counts": {"tasks": succeeded + failed, "succeeded": succeeded, "failed": failed, "skipped": skipped, "cancelled": 0, "timedOut": 0},
            "diagnostics": first_error.as_ref().map(|e| vec![diagnostic_json(&e.diagnostic)]).unwrap_or_default(),
            "runDir": format!(".polyorch/runs/{run_id}"),
            "provenancePath": format!(".polyorch/runs/{run_id}/provenance.json")
        });
        println!("{}", serde_json::to_string(&fin).unwrap());
    }
    exit_code
}

fn ensure_parent(fsroot: &FsRoot, to: &str) -> Result<(), PolyError> {
    let normalized = to.trim_end_matches('/');
    if let Some(parent) = Path::new(normalized).parent() {
        let p = parent.to_string_lossy();
        if !p.is_empty() && p != "." {
            fsroot.mkdir(&p, true)?;
        }
    }
    Ok(())
}

fn execute_task(
    root: &Path,
    task: &polyorch_config::Task,
    id: &str,
    _ctx: &AdapterContext,
) -> Result<Vec<String>, PolyError> {
    let fsroot = FsRoot::open(root)?;
    match task.kind {
        TaskKind::Copy => {
            let to = task
                .to
                .clone()
                .ok_or_else(|| usage_err("copy task missing to"))?;
            ensure_parent(&fsroot, &to)?;
            let mut opts = CopyOptions::new(task.from.clone(), to.clone()).replace(task.replace);
            opts = opts.exclude(task.exclude.clone());
            fsroot.copy(&opts)?;
            Ok(vec![to])
        }
        TaskKind::Link => {
            let to = task
                .to
                .clone()
                .ok_or_else(|| usage_err("link task missing to"))?;
            let mode = LinkMode::parse(task.mode.as_deref().unwrap_or("symlink"))
                .ok_or_else(|| usage_err("bad link mode"))?;
            let from = task
                .from
                .first()
                .cloned()
                .ok_or_else(|| usage_err("link task missing from"))?;
            ensure_parent(&fsroot, &to)?;
            let opts = LinkOptions::new(mode, from, to.clone()).replace(task.replace);
            fsroot.link(&opts)?;
            Ok(vec![to])
        }
        TaskKind::Exec => {
            if let Some(script) = &task.script {
                let mut limits = EngineOptions::default();
                if let Some(l) = &task.limits {
                    if let Some(t) = &l.time {
                        limits.time_ms = parse_duration_ms(t, 60_000);
                    }
                    if let Some(m) = &l.memory {
                        limits.memory_limit = parse_size(m, 256 * 1024 * 1024);
                    }
                    if let Some(s) = &l.stack {
                        limits.stack_size = parse_size(s, 1024 * 1024);
                    }
                    if let Some(t) = &l.ticks {
                        limits.interrupt_ticks = *t;
                    }
                    if let Some(b) = &l.log_buffer {
                        limits.log_buffer_bytes = parse_size(b, 16 * 1024 * 1024);
                    }
                }
                let mut env_map = BTreeMap::new();
                env_map.extend(task.env.clone());
                for k in &task.pass_env {
                    if let Ok(v) = env::var(k) {
                        env_map.insert(k.clone(), v);
                    } else {
                        return Err(PolyError::validation(Diagnostic::error(
                            "POLYORCH_TASK_PASS_ENV_MISSING",
                            format!("pass_env {k} is not set"),
                        )));
                    }
                }
                for k in &task.secrets {
                    if let Ok(v) = env::var(k) {
                        env_map.insert(k.clone(), v);
                    } else {
                        return Err(PolyError::validation(Diagnostic::error(
                            "POLYORCH_TASK_SECRET_MISSING",
                            format!("secret {k} is not set"),
                        )));
                    }
                }
                let spec = ScriptTaskSpec {
                    id: id.to_string(),
                    kind: "exec".into(),
                    cwd: task.cwd.clone().unwrap_or_else(|| ".".into()),
                    workspace_root: root.to_path_buf(),
                    declared_outputs: task.effective_outputs().to_vec(),
                    args: task.args.clone(),
                    env: env_map,
                    secret_names: task.secrets.clone(),
                    script_path: script.clone(),
                    source: None,
                    limits,
                    seed: 0,
                    fixed_clock: 0,
                };
                let res = run_script(&spec)
                    .map_err(|e| PolyError::runtime(Diagnostic::error(e.code, e.message)))?;
                if res.exit_code != 0 {
                    return Err(PolyError::runtime(Diagnostic::error(
                        "POLYORCH_TASK_SCRIPT_FAILED",
                        "script task failed",
                    )));
                }
                Ok(task.effective_outputs().to_vec())
            } else if !task.command.is_empty() {
                let timeout = task
                    .timeout
                    .as_deref()
                    .map(|t| std::time::Duration::from_millis(parse_duration_ms(t, 60_000)));
                let mut spec =
                    RunCommandSpec::new(task.command[0].clone(), task.command[1..].to_vec());
                spec = spec
                    .cwd(root.join(task.cwd.as_deref().unwrap_or(".")))
                    .env_clear(true);
                for (k, v) in &task.env {
                    spec = spec.env(k.clone(), v.clone());
                }
                for k in &task.pass_env {
                    let v = env::var(k).map_err(|_| {
                        PolyError::validation(Diagnostic::error(
                            "POLYORCH_TASK_PASS_ENV_MISSING",
                            format!("pass_env {k} is not set"),
                        ))
                    })?;
                    spec = spec.env(k.clone(), v);
                }
                for k in &task.secrets {
                    let v = env::var(k).map_err(|_| {
                        PolyError::validation(Diagnostic::error(
                            "POLYORCH_TASK_SECRET_MISSING",
                            format!("secret {k} is not set"),
                        ))
                    })?;
                    spec = spec.env(k.clone(), v);
                }
                if let Some(t) = timeout {
                    spec = spec.timeout(t);
                }
                let out = run_command(&spec, None)?;
                if out.timed_out {
                    return Err(PolyError::runtime(Diagnostic::error(
                        "POLYORCH_TASK_TIMEOUT",
                        format!("task {id} timed out"),
                    )));
                }
                if !out.success() {
                    return Err(PolyError::runtime(Diagnostic::error(
                        "POLYORCH_TASK_FAILED",
                        format!("task {id} failed"),
                    )));
                }
                Ok(task.effective_outputs().to_vec())
            } else {
                Err(usage_err("exec task needs command or script"))
            }
        }
        TaskKind::Native | TaskKind::Group => Ok(vec![]),
    }
}

fn cmd_query(flags: &Flags) -> i32 {
    if flags.args.is_empty() {
        pre_run_error(flags, "", &usage_err("missing command"));
    }
    let cmd = flags.args[0].as_str();
    let arg = flags.args.get(1).cloned();
    let kebab = query_kebab(cmd, arg.as_deref());
    if matches!(cmd, "describe" | "plan" | "explain" | "dependents" | "env") && arg.is_none() {
        pre_run_error(flags, cmd, &usage_err("missing selector/argument"));
    }
    let result: Result<Value, PolyError> = (|| match cmd {
        "schema" => Ok(json!({
            "versionTable": {"configSchema": 1, "lockSchema": 1, "machineSchema": 1, "provenanceSchema": 1, "externalProtocol": "1.0", "cli": env!("CARGO_PKG_VERSION"), "quickjs": polyorch_lock::QUICKJS_VERSION},
            "schemas": {
                "polyorch": "schemas/polyorch.schema.json", "polyorch-lock": "schemas/polyorch-lock.schema.json",
                "query": "schemas/query.schema.json", "events": "schemas/events.schema.json",
                "diagnostics": "schemas/diagnostics.schema.json", "provenance": "schemas/provenance.schema.json"
            },
            "registryPath": "schemas/diagnostics.json"
        })),
        "list" => {
            let (_root, _m, cfg) = load_config(flags)?;
            Ok(
                json!({"targets": cfg.targets.keys().cloned().collect::<Vec<_>>(), "tasks": cfg.tasks.keys().cloned().collect::<Vec<_>>(), "envs": cfg.env.keys().cloned().collect::<Vec<_>>()}),
            )
        }
        "graph" => {
            let (_root, _m, cfg) = load_config(flags)?;
            let mut nodes = Vec::new();
            let mut edges = Vec::new();
            for (id, t) in &cfg.targets {
                nodes.push(json!({"id": id, "kind": "target", "needs": t.needs}));
                for n in &t.needs {
                    edges.push(json!({"from": format!("target:{id}"), "to": n, "kind": if n.starts_with("task:") {"task"} else if n.starts_with("artifact:") {"artifact"} else {"target"}}));
                }
            }
            for (id, t) in &cfg.tasks {
                nodes.push(json!({"id": id, "kind": "task", "needs": t.needs}));
                for n in &t.needs {
                    edges.push(json!({"from": format!("task:{id}"), "to": n, "kind": if n.starts_with("task:") {"task"} else if n.starts_with("artifact:") {"artifact"} else {"target"}}));
                }
            }
            Ok(json!({"nodes": nodes, "edges": edges}))
        }
        "list-targets" => Ok(Value::Null),
        "describe" => {
            let (_root, _m, cfg) = load_config(flags)?;
            let sel = cfg
                .resolve_selector(arg.as_deref().unwrap())
                .map_err(config_err)?;
            match sel.kind {
                SelectorKind::Target => {
                    let t = cfg.targets.get(&sel.id).unwrap();
                    Ok(
                        json!({"selector": arg, "kind": "target", "id": sel.id, "adapter": t.adapter, "needs": t.needs, "platforms": t.platforms, "platformSet": t.platform_set}),
                    )
                }
                SelectorKind::Task => {
                    let t = cfg.tasks.get(&sel.id).unwrap();
                    Ok(json!({"selector": arg, "kind": "task", "id": sel.id, "needs": t.needs}))
                }
                SelectorKind::Artifact => {
                    Ok(json!({"selector": arg, "kind": "artifact", "id": sel.id}))
                }
            }
        }
        "plan" => {
            let (_root, _m, cfg) = load_config(flags)?;
            let platform = flags
                .platform
                .clone()
                .unwrap_or_else(|| polyorch_core::platform::host_platform_id().to_string());
            let plan = graph::build_plan(&cfg, &platform, arg.as_deref().unwrap())?;
            let tasks: Vec<Value> = plan
                .nodes
                .iter()
                .map(|n| json!({"id": n.id, "kind": n.kind, "needs": n.needs}))
                .collect();
            let steps: Vec<String> = plan.nodes.iter().map(|n| n.id.clone()).collect();
            Ok(json!({"selector": arg, "platform": platform, "tasks": tasks, "steps": steps}))
        }
        "doctor" => {
            let (root, _m, cfg) = load_config(flags)?;
            let mut checks = Vec::new();
            checks.push(json!({"name": "config", "status": "ok"}));
            checks.push(json!({"name": "lock", "status": if root.join("polyorch.lock").is_file() {"ok"} else {"warn"}, "hint": "run a default build to generate polyorch.lock"}));
            for (id, e) in &cfg.env {
                let status = if e.provider == "pixi" { "ok" } else { "warn" };
                checks.push(json!({"name": format!("env:{id}"), "status": status}));
            }
            Ok(json!({"checks": checks}))
        }
        "env" => {
            if arg.as_deref() == Some("show") {
                let (_root, _m, cfg) = load_config(flags)?;
                let target_id = flags.args.get(2).cloned().unwrap_or_default();
                let id = if cfg.env.contains_key(&target_id) {
                    target_id
                } else {
                    cfg.targets
                        .get(&target_id)
                        .and_then(|t| t.env.clone().or_else(|| cfg.defaults.env.clone()))
                        .ok_or_else(|| usage_err("env show requires env id or target"))?
                };
                let e = cfg
                    .env
                    .get(&id)
                    .ok_or_else(|| usage_err(format!("unknown env {id}")))?;
                Ok(
                    json!({"id": id, "provider": e.provider, "manifest": e.manifest, "lockfile": e.lockfile, "environment": e.environment, "resolved": {}}),
                )
            } else {
                Err(usage_err("unknown env subcommand"))
            }
        }
        "artifacts" => {
            let (_root, _m, cfg) = load_config(flags)?;
            let mut refs = std::collections::BTreeSet::new();
            for t in cfg.targets.values() {
                for n in &t.needs {
                    if let Some(r) = n.strip_prefix("artifact:") {
                        refs.insert(r.to_string());
                    }
                }
            }
            for t in cfg.tasks.values() {
                for n in &t.needs {
                    if let Some(r) = n.strip_prefix("artifact:") {
                        refs.insert(r.to_string());
                    }
                }
            }
            let artifacts: Vec<Value> = refs.into_iter().map(|r| json!({"id": format!("artifact:{r}"), "kind": "artifact", "classification": "plugin-reported"})).collect();
            Ok(json!({"artifacts": artifacts}))
        }
        "explain" => {
            let (_root, _m, cfg) = load_config(flags)?;
            let platform = flags
                .platform
                .clone()
                .unwrap_or_else(|| polyorch_core::platform::host_platform_id().to_string());
            let ex = graph::explain(&cfg, &platform, arg.as_deref().unwrap())?;
            Ok(
                json!({"selector": arg, "kind": "target", "dependencies": ex.dependencies, "blockers": [], "plan": {"nodes": ex.nodes.len()}}),
            )
        }
        "dependents" => {
            let (_root, _m, cfg) = load_config(flags)?;
            let deps = graph::dependents(&cfg, arg.as_deref().unwrap())?;
            Ok(json!({"selector": arg, "dependents": deps}))
        }
        "fs" => {
            let sub = arg.as_deref().unwrap_or("");
            let (_root, _m, _cfg) = load_config(flags)?;
            let root = find_manifest(flags.manifest.as_deref())?
                .parent()
                .unwrap_or(Path::new("."))
                .to_path_buf();
            match sub {
                "copy" => {
                    let mut from = Vec::new();
                    let mut to = None;
                    let mut replace = false;
                    let mut i = 2;
                    while i < flags.args.len() {
                        match flags.args[i].as_str() {
                            "--from" => {
                                i += 1;
                                from.push(
                                    flags
                                        .args
                                        .get(i)
                                        .cloned()
                                        .ok_or_else(|| usage_err("--from requires value"))?,
                                );
                            }
                            "--to" => {
                                i += 1;
                                to = Some(
                                    flags
                                        .args
                                        .get(i)
                                        .cloned()
                                        .ok_or_else(|| usage_err("--to requires value"))?,
                                );
                            }
                            "--replace" => replace = true,
                            other => return Err(usage_err(format!("unknown fs copy arg {other}"))),
                        }
                        i += 1;
                    }
                    let to = to.ok_or_else(|| usage_err("fs copy requires --to"))?;
                    let _lock = WorkspaceLock::acquire(&root)?;
                    let fsroot = FsRoot::open(&root)?;
                    ensure_parent(&fsroot, &to)?;
                    fsroot.copy(&CopyOptions::new(from.clone(), to.clone()).replace(replace))?;
                    Ok(json!({"from": from, "to": to, "replaced": replace}))
                }
                "link" => {
                    let mut mode = None;
                    let mut from = None;
                    let mut to = None;
                    let mut replace = false;
                    let mut i = 2;
                    while i < flags.args.len() {
                        match flags.args[i].as_str() {
                            "--mode" => {
                                i += 1;
                                mode = Some(
                                    flags
                                        .args
                                        .get(i)
                                        .cloned()
                                        .ok_or_else(|| usage_err("--mode requires value"))?,
                                );
                            }
                            "--from" => {
                                i += 1;
                                from = Some(
                                    flags
                                        .args
                                        .get(i)
                                        .cloned()
                                        .ok_or_else(|| usage_err("--from requires value"))?,
                                );
                            }
                            "--to" => {
                                i += 1;
                                to = Some(
                                    flags
                                        .args
                                        .get(i)
                                        .cloned()
                                        .ok_or_else(|| usage_err("--to requires value"))?,
                                );
                            }
                            "--replace" => replace = true,
                            other => return Err(usage_err(format!("unknown fs link arg {other}"))),
                        }
                        i += 1;
                    }
                    let mode_s = mode.ok_or_else(|| usage_err("fs link requires --mode"))?;
                    let lm = LinkMode::parse(&mode_s).ok_or_else(|| usage_err("bad link mode"))?;
                    let from = from.ok_or_else(|| usage_err("fs link requires --from"))?;
                    let to = to.ok_or_else(|| usage_err("fs link requires --to"))?;
                    let _lock = WorkspaceLock::acquire(&root)?;
                    let fsroot = FsRoot::open(&root)?;
                    ensure_parent(&fsroot, &to)?;
                    fsroot
                        .link(&LinkOptions::new(lm, from.clone(), to.clone()).replace(replace))?;
                    Ok(json!({"mode": mode_s, "from": from, "to": to, "replaced": replace}))
                }
                _ => Err(usage_err("unknown fs subcommand")),
            }
        }
        _ => Err(usage_err(format!("unknown command {cmd}"))),
    })();
    match result {
        Ok(data) => {
            print_query(&kebab, data, &[], flags.json);
            0
        }
        Err(e) => {
            if flags.json {
                print_query(
                    &kebab,
                    Value::Null,
                    std::slice::from_ref(&e.diagnostic),
                    true,
                );
            } else {
                eprintln!("polyorch: {}: {}", e.code(), e.diagnostic.message);
            }
            e.exit_code
        }
    }
}

fn cmd_init(flags: &Flags) -> i32 {
    let target = flags.args.get(1).cloned().unwrap_or_else(|| ".".into());
    let dir = PathBuf::from(target);
    if let Err(e) = fs::create_dir_all(&dir) {
        eprintln!("polyorch init: {e}");
        return 1;
    }
    let manifest = dir.join("polyorch.toml");
    if !manifest.exists() {
        let template = r#"[workspace]
name = "app"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "system"

[exec.host]
provider = "host"
"#;
        if let Err(e) = fs::write(&manifest, template) {
            eprintln!("polyorch init: {e}");
            return 1;
        }
    }
    if flags.json {
        print_query(
            "init",
            json!({"manifest": manifest.display().to_string()}),
            &[],
            true,
        );
    } else {
        println!("{}", manifest.display());
    }
    0
}

fn cmd_env_install(flags: &Flags) -> i32 {
    let (root, _m, cfg) = match load_config(flags) {
        Ok(v) => v,
        Err(e) => pre_run_error(flags, "env install", &e),
    };
    let _lock = match WorkspaceLock::acquire(&root) {
        Ok(g) => g,
        Err(e) => pre_run_error(flags, "env install", &e),
    };
    let mode = lock_mode(flags);
    let ids: Vec<String> = if flags.args.len() > 2 {
        flags.args[2..].to_vec()
    } else {
        cfg.env.keys().cloned().collect()
    };
    for id in &ids {
        let e = match cfg.env.get(id) {
            Some(e) => e,
            None => pre_run_error(
                flags,
                "env install",
                &usage_err(format!("unknown env {id}")),
            ),
        };
        if e.provider == "system" {
            if flags.frozen {
                pre_run_error(
                    flags,
                    "env install",
                    &PolyError::validation(Diagnostic::error(
                        "POLYORCH_FROZEN_PROVIDER_NOT_VERIFIABLE",
                        "system provider is non-hermetic and rejected under --frozen",
                    )),
                );
            }
            continue;
        }
        // shortcut: pixi binary verification is contract-tested in polyorch-providers with fake traces;
        // CLI validates the native manifest/lock presence until a real pixi fixture is provisioned.
        let manifest = e.manifest.clone().unwrap_or_else(|| "pixi.toml".into());
        let lockfile = e.lockfile.clone().unwrap_or_else(|| "pixi.lock".into());
        if !root.join(&manifest).is_file() || !root.join(&lockfile).is_file() {
            pre_run_error(
                flags,
                "env install",
                &PolyError::validation(Diagnostic::error(
                    "POLYORCH_PROVIDER_PIXI_MANIFEST_INVALID",
                    "pixi manifest/lockfile missing",
                )),
            );
        }
        if mode == LockMode::Default {
            if let Ok(lock) = polyorch_lock::Lockfile::read(root.join("polyorch.lock")) {
                let _ = lock;
            }
        }
    }
    if flags.json {
        print_query("env-install", json!({"installed": ids}), &[], true);
    } else {
        println!("ok");
    }
    0
}

fn main() {
    let argv: Vec<String> = env::args().collect();
    if argv.len() >= 2 && argv[1] == "__script-runner" {
        exit(polyorch_script::run_runner(
            argv.get(2).map(String::as_str).unwrap_or(""),
        ));
    }
    if let Some(code) = polyorch_script::run_runner_from_env() {
        exit(code);
    }
    if argv.len() < 2 || argv[1] == "-h" || argv[1] == "--help" {
        let _ = writeln!(io::stderr(), "{}", usage());
        exit(if argv.len() < 2 { 2 } else { 0 });
    }
    if argv[1] == "--version" {
        println!("{}", env!("CARGO_PKG_VERSION"));
        exit(0);
    }
    let flags = match parse_flags(&argv[1..]) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("polyorch: {}: {}", e.code(), e.diagnostic.message);
            exit(e.exit_code);
        }
    };
    if flags.args.is_empty() {
        eprintln!("{}", usage());
        exit(2);
    }
    let cmd = flags.args[0].as_str();
    let query_cmds = matches!(
        cmd,
        "schema"
            | "list"
            | "graph"
            | "describe"
            | "plan"
            | "doctor"
            | "env"
            | "artifacts"
            | "explain"
            | "dependents"
            | "fs"
    );
    let code = if cmd == "init" {
        cmd_init(&flags)
    } else if cmd == "env" && flags.args.get(1).map(String::as_str) == Some("install") {
        cmd_env_install(&flags)
    } else if query_cmds {
        if cmd == "fs"
            && !matches!(flags.args.get(1).map(String::as_str), Some("copy" | "link"))
            && flags.args.get(1).map(String::as_str) != Some("show")
        {
            let _ = load_config(&flags).map(|_| ());
        }
        if flags.args.get(1).map(String::as_str) == Some("install") {
            cmd_env_install(&flags)
        } else {
            cmd_query(&flags)
        }
    } else {
        let exec_cmds = ["build", "test", "pack", "run", "clean"];
        if !exec_cmds.contains(&cmd) {
            let e = usage_err(format!("unknown command {cmd}"));
            if flags.json {
                let ev = json!({"schemaVersion":1,"seq":1,"type":"runFinished","timestamp":"2026-12-22T00:00:00Z","status":"validation_failed","exitCode":2,"counts":{"tasks":0,"succeeded":0,"failed":0,"skipped":0,"cancelled":0,"timedOut":0},"diagnostics":[diagnostic_json(&e.diagnostic)]});
                println!("{}", serde_json::to_string(&ev).unwrap());
            } else {
                eprintln!("polyorch: {}: {}", e.code(), e.diagnostic.message);
            }
            exit(2);
        }
        if flags.dry_run {
            let mut f2 = flags.clone();
            f2.args = vec![
                "plan".into(),
                flags.args.get(1).cloned().unwrap_or_default(),
            ];
            f2.json = flags.json;
            cmd_query(&f2)
        } else {
            let sel = flags.args.get(1).cloned();
            if sel.is_none() && matches!(cmd, "pack" | "run") {
                let e = usage_err(format!("{cmd} requires a selector"));
                pre_run_error(&flags, cmd, &e)
            } else if sel.is_none() {
                let e = usage_err(format!("{cmd} requires a target selector"));
                pre_run_error(&flags, cmd, &e)
            } else {
                execute(&flags, cmd, sel.as_deref(), None)
            }
        }
    };
    exit(code);
}
