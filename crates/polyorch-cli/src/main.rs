#![allow(unreachable_code)]
#![allow(clippy::result_large_err)]
//! PolyOrch CLI vertical slice (Phase 1a).

mod device;
mod env_select;
mod exporters;
mod ide;
mod lockfile;
mod mcp;
mod migrate;
mod parallel_policy;
mod run;
mod staging_cleanup;
mod tool;
mod tui;
mod tui_action;
mod tui_edit;
mod tui_exec;
mod tui_files;
mod tui_fullscreen;
mod tui_layout;
mod tui_terminal;
mod util;

use crate::tui_action::TargetCapability;
use crate::tui_fullscreen::{NodeKey, NodeKind};
use lockfile::{
    adapter_to_validation, build_plan_with_native_deps, core_platform_prerequisites, make_adapter,
    validate_platform,
};
use polyorch_adapters::Mode as AdapterMode;
use polyorch_config::{Config, ConfigError, DepBinding, ParallelSetting, SelectorKind};
use polyorch_core::diag::{Diagnostic, PolyError};
use polyorch_core::fs::{CopyOptions, FsRoot, LinkMode, LinkOptions};
use polyorch_core::graph;
use polyorch_core::scheduler::WorkspaceLock;
use polyorch_lock::Mode as LockMode;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::exit;
use util::now_rfc3339;

#[derive(Clone, Debug, Default)]
pub(crate) struct Flags {
    pub(crate) json: bool,
    pub(crate) locked: bool,
    pub(crate) frozen: bool,
    pub(crate) dry_run: bool,
    pub(crate) plain: bool,
    pub(crate) no_mouse: bool,
    pub(crate) no_color: bool,
    pub(crate) verbose: bool,
    pub(crate) platform: Option<String>,
    pub(crate) env: Option<String>,
    pub(crate) toolchain: Option<String>,
    pub(crate) manifest: Option<String>,
    pub(crate) source: Option<String>,
    pub(crate) jobs: Option<ParallelSetting>,
    pub(crate) workers: Option<ParallelSetting>,
    pub(crate) keep_going: bool,
    pub(crate) event_schema_version: Option<String>,
    pub(crate) diagnostics_format: Option<String>,
    pub(crate) test_report: Option<String>,
    pub(crate) no_subprocess_probes: bool,
    pub(crate) out_dir: Option<String>,
    pub(crate) prefix: Option<String>,
    pub(crate) destination: Option<String>,
    pub(crate) confirm: bool,
    pub(crate) replace: bool,
    pub(crate) clear_stale_dist: bool,
    pub(crate) run_args: Vec<String>,
    pub(crate) args: Vec<String>,
    pub(crate) device: Option<String>,
    pub(crate) device_lock_timeout: Option<u64>,
    pub(crate) pair_code_stdin: bool,
    pub(crate) follow: bool,
    pub(crate) lines: Option<u32>,
    pub(crate) local_port: Option<u16>,
    pub(crate) remote_port: Option<u16>,
    pub(crate) devices: bool,
}

fn usage() -> &'static str {
    "usage: polyorch <command> [args] [--json --locked --frozen --platform <id> --env <binding-id> --toolchain <binding-id> --manifest <path> --dry-run --plain --no-mouse --no-color --verbose --source <path>] [--jobs <auto|1..=256>] [--workers <auto|1..=jobs>] [--out-dir <path>] [--prefix <path>] [--destination <target>] [--confirm] [--replace] [--clear-stale-dist] [-- <run-args...>]"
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
            "--plain" => f.plain = true,
            "--no-mouse" => f.no_mouse = true,
            "--no-color" => f.no_color = true,
            "--verbose" => f.verbose = true,
            "--keep-going" => f.keep_going = true,
            "--confirm" => f.confirm = true,
            "--clear-stale-dist" => f.clear_stale_dist = true,
            "--pair-code-stdin" => f.pair_code_stdin = true,
            "--follow" => f.follow = true,
            "--devices" => f.devices = true,
            "--" => {
                f.run_args = argv[i + 1..].to_vec();
                break;
            }
            "--platform"
            | "--env"
            | "--toolchain"
            | "--manifest"
            | "--source"
            | "--jobs"
            | "--workers"
            | "--event-schema-version"
            | "--diagnostics-format"
            | "--test-report"
            | "--out-dir"
            | "--prefix"
            | "--destination"
            | "--from"
            | "--to"
            | "--mode"
            | "--exclude"
            | "--device"
            | "--device-lock-timeout"
            | "--lines"
            | "--local"
            | "--remote" => {
                i += 1;
                let v = argv
                    .get(i)
                    .ok_or_else(|| usage_err(format!("{a} requires a value")))?;
                match a.as_str() {
                    "--platform" => f.platform = Some(v.clone()),
                    "--env" => f.env = Some(v.clone()),
                    "--toolchain" => f.toolchain = Some(v.clone()),
                    "--manifest" => f.manifest = Some(v.clone()),
                    "--source" => f.source = Some(v.clone()),
                    "--out-dir" => f.out_dir = Some(v.clone()),
                    "--prefix" => f.prefix = Some(v.clone()),
                    "--destination" => f.destination = Some(v.clone()),
                    "--device" => f.device = Some(v.clone()),
                    "--device-lock-timeout" => {
                        let n: u64 = v.parse().map_err(|_| {
                            usage_err("--device-lock-timeout must be an integer 0..=3600")
                        })?;
                        if n > 3600 {
                            return Err(usage_err(
                                "--device-lock-timeout must be an integer 0..=3600",
                            ));
                        }
                        f.device_lock_timeout = Some(n);
                    }
                    "--lines" => {
                        let n: u32 = v
                            .parse()
                            .map_err(|_| usage_err("--lines must be 1..=10000"))?;
                        if !(1..=10000).contains(&n) {
                            return Err(usage_err("--lines must be 1..=10000"));
                        }
                        f.lines = Some(n);
                    }
                    "--local" => {
                        let n: u16 = v
                            .parse()
                            .map_err(|_| usage_err("--local must be 1..=65535"))?;
                        if n == 0 {
                            return Err(usage_err("--local must be 1..=65535"));
                        }
                        f.local_port = Some(n);
                    }
                    "--remote" => {
                        let n: u16 = v
                            .parse()
                            .map_err(|_| usage_err("--remote must be 1..=65535"))?;
                        if n == 0 {
                            return Err(usage_err("--remote must be 1..=65535"));
                        }
                        f.remote_port = Some(n);
                    }
                    "--jobs" => f.jobs = Some(parallel_policy::parse_cli_setting("--jobs", v)?),
                    "--workers" => {
                        f.workers = Some(parallel_policy::parse_cli_setting("--workers", v)?)
                    }
                    "--event-schema-version" => f.event_schema_version = Some(v.clone()),
                    "--diagnostics-format" => {
                        if v != "sarif" {
                            return Err(usage_err(format!(
                                "--diagnostics-format supports only `sarif`, got `{v}`"
                            )));
                        }
                        f.diagnostics_format = Some(v.clone());
                    }
                    "--test-report" => {
                        if v != "junit" {
                            return Err(usage_err(format!(
                                "--test-report supports only `junit`, got `{v}`"
                            )));
                        }
                        f.test_report = Some(v.clone());
                    }
                    _ => {
                        f.args.push(a.clone());
                        f.args.push(v.clone());
                    }
                }
            }
            "--replace" => {
                f.replace = true;
                if f.args.first().map(String::as_str) == Some("fs") {
                    f.args.push(a.clone());
                }
            }
            _ if a.starts_with("--") => return Err(usage_err(format!("unknown flag {a}"))),
            _ => f.args.push(a.clone()),
        }
        i += 1;
    }
    if f.locked && f.frozen {
        return Err(usage_err("--locked and --frozen are mutually exclusive"));
    }
    if (f.locked || f.frozen) && f.source.is_some() {
        return Err(PolyError::validation(Diagnostic::error(
            "POLYORCH_FROZEN_DEV_OVERRIDE_REJECTED",
            "--source is not allowed under --locked/--frozen",
        )));
    }
    if f.event_schema_version.is_some() {
        return Err(usage_err("--event-schema-version is a Phase 2 flag"));
    }
    Ok(f)
}

pub(crate) fn usage_err(msg: impl Into<String>) -> PolyError {
    PolyError::validation(Diagnostic::error("POLYORCH_USAGE_INVALID_ARGUMENT", msg))
}

pub(crate) fn config_err(e: ConfigError) -> PolyError {
    PolyError::validation(Diagnostic::error(e.code, e.message))
}

pub(crate) fn diagnostic_json(d: &Diagnostic) -> Value {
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

pub(crate) fn find_manifest(flag: Option<&str>) -> Result<PathBuf, PolyError> {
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

pub(crate) fn workspace_root(flags: &Flags) -> Result<PathBuf, PolyError> {
    let manifest = find_manifest(flags.manifest.as_deref())?;
    let manifest = fs::canonicalize(&manifest).unwrap_or(manifest);
    Ok(manifest.parent().unwrap_or(Path::new(".")).to_path_buf())
}

const STANDARD_ACTION_VERBS: [&str; 8] = polyorch_config::action_meta::STANDARD_VERBS;

fn preview_path_size(path: &Path) -> Option<u64> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() {
        return None;
    }
    if meta.is_file() {
        return Some(meta.len());
    }
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    let mut budget = 10_000usize;
    while let Some(current) = stack.pop() {
        if budget == 0 {
            break;
        }
        budget -= 1;
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(entry.path());
            } else if ft.is_file() {
                if let Ok(meta) = entry.metadata() {
                    total = total.saturating_add(meta.len());
                }
            }
        }
    }
    Some(total)
}

fn target_verb_names(
    root: &Path,
    cfg: &Config,
    target_id: &str,
    adapter: &str,
    manifest: &str,
) -> Option<Vec<&'static str>> {
    fn verb_name(verb: polyorch_adapters::Verb) -> &'static str {
        verb.as_str()
    }
    if adapter == "process" {
        let manifest = polyorch_adapters::ProcessManifest::load(&root.join(manifest)).ok()?;
        return Some(manifest.verbs().into_iter().map(verb_name).collect());
    }
    let adapter = make_adapter(root, target_id, cfg).ok()?;
    Some(
        adapter
            .capability()
            .verbs
            .into_iter()
            .map(verb_name)
            .collect(),
    )
}

#[cfg(test)]
thread_local! {
    static LOAD_CONFIG_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_load_config_count() {
    LOAD_CONFIG_COUNT.with(|count| count.set(0));
}

#[cfg(test)]
pub(crate) fn load_config_count() -> usize {
    LOAD_CONFIG_COUNT.with(|count| count.get())
}

pub(crate) fn build_target_capabilities_from_config(
    root: &Path,
    cfg: &Config,
    prefix_override: Option<&str>,
) -> std::collections::HashMap<NodeKey, TargetCapability> {
    let mut map = std::collections::HashMap::new();
    for (id, target) in &cfg.targets {
        let mut verbs = target_verb_names(root, cfg, id, &target.adapter, &target.manifest)
            .map(|verbs| verbs.into_iter().map(str::to_string).collect::<Vec<_>>());
        if let Some(list) = &mut verbs {
            for (key, binding) in &target.actions {
                if (binding.action.is_some() || cfg.actions.contains_key(key))
                    && !list.contains(key)
                {
                    list.push(key.clone());
                }
            }
        }
        let capability = match verbs {
            Some(mut list) => {
                let mut disabled = std::collections::BTreeMap::new();
                if list.iter().any(|verb| verb == "install")
                    && prefix_override.is_none()
                    && target
                        .actions
                        .get("install")
                        .and_then(|binding| binding.prefix.as_ref())
                        .is_none()
                {
                    list.retain(|verb| verb != "install");
                    disabled.insert(
                        "install".to_string(),
                        tui_action::INSTALL_PREFIX_REQUIRED_REASON.to_string(),
                    );
                }
                TargetCapability::Known {
                    verbs: list,
                    disabled,
                }
            }
            None => TargetCapability::Unknown,
        };
        map.insert(NodeKey::new(NodeKind::Target, id.clone()), capability);
    }
    map
}

#[allow(dead_code)]
pub(crate) fn target_capabilities(
    flags: &Flags,
) -> Result<std::collections::HashMap<NodeKey, TargetCapability>, String> {
    let (root, _manifest, cfg) =
        load_config(flags).map_err(|error| crate::tui::render_error("config", &error))?;
    Ok(build_target_capabilities_from_config(
        &root,
        &cfg,
        flags.prefix.as_deref(),
    ))
}

pub(crate) fn load_config(flags: &Flags) -> Result<(PathBuf, PathBuf, Config), PolyError> {
    #[cfg(test)]
    LOAD_CONFIG_COUNT.with(|count| count.set(count.get() + 1));
    let manifest = find_manifest(flags.manifest.as_deref())?;
    let manifest = fs::canonicalize(&manifest).unwrap_or(manifest);
    let root = manifest.parent().unwrap_or(Path::new(".")).to_path_buf();
    let config = Config::load(&manifest).map_err(config_err)?;
    config.validate_semantics().map_err(config_err)?;
    env_select::validate_env_override(&config, flags.env.as_deref())?;
    env_select::validate_toolchain_override(&config, flags.toolchain.as_deref())?;
    let cli_version = env!("CARGO_PKG_VERSION");
    if !polyorch_config::version_satisfies(cli_version, &config.workspace.polyorch) {
        return Err(PolyError::validation(Diagnostic::error(
            "POLYORCH_CONFIG_POLYORCH_VERSION_UNSATISFIED",
            format!(
                "CLI version {cli_version} does not satisfy workspace polyorch requirement `{}`",
                config.workspace.polyorch
            ),
        )));
    }
    Ok((root, manifest, config))
}

pub(crate) fn lock_mode(flags: &Flags) -> LockMode {
    if flags.frozen {
        LockMode::Frozen
    } else if flags.locked {
        LockMode::Locked
    } else {
        LockMode::Default
    }
}

pub(crate) fn adapter_mode(m: LockMode) -> AdapterMode {
    match m {
        LockMode::Default => AdapterMode::Default,
        LockMode::Locked => AdapterMode::Locked,
        LockMode::Frozen => AdapterMode::Frozen,
    }
}

pub(crate) fn parse_duration_ms(s: &str, default_ms: u64) -> u64 {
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

pub(crate) fn parse_size(s: &str, default: usize) -> usize {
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

fn emit_query_error(json_mode: bool, command: &str, err: &PolyError) -> ! {
    if json_mode {
        print_query(
            command,
            Value::Null,
            std::slice::from_ref(&err.diagnostic),
            true,
        );
    } else if command.is_empty() {
        eprintln!("polyorch: {}: {}", err.code(), err.diagnostic.message);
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

fn query_command_intent(argv: &[String]) -> Option<String> {
    let mut positional = Vec::new();
    let mut i = 0;
    while i < argv.len() {
        let a = &argv[i];
        match a.as_str() {
            "--platform"
            | "--env"
            | "--toolchain"
            | "--manifest"
            | "--source"
            | "--jobs"
            | "--workers"
            | "--event-schema-version"
            | "--diagnostics-format"
            | "--test-report"
            | "--from"
            | "--to"
            | "--mode"
            | "--exclude"
            | "--device"
            | "--device-lock-timeout"
            | "--lines"
            | "--local"
            | "--remote" => {
                i += 1;
            }
            _ if a.starts_with("--") => {}
            _ => positional.push(a.clone()),
        }
        i += 1;
    }
    let cmd = positional.first()?.as_str();
    let sub = positional.get(1).map(String::as_str);
    let is_query = matches!(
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
            | "migrate"
            | "tool"
    ) && !(cmd == "env" && sub == Some("install"));
    if !is_query {
        return None;
    }
    Some(query_kebab(cmd, sub))
}

fn emit_terminal_error(json_mode: bool, command: &str, err: &PolyError) -> ! {
    if json_mode {
        let status = if err.exit_code == 2 {
            "validation_failed"
        } else {
            "failed"
        };
        let ev = json!({
            "schemaVersion": 1, "seq": 1,
            "type": "runFinished", "timestamp": now_rfc3339(),
            "status": status, "exitCode": err.exit_code,
            "counts": {
                "tasks": 0, "succeeded": 0,
                "failed": if err.exit_code == 1 { 1 } else { 0 },
                "skipped": 0, "cancelled": 0, "timedOut": 0
            },
            "diagnostics": [diagnostic_json(&err.diagnostic)],
        });
        println!("{}", serde_json::to_string(&ev).unwrap());
    } else if command.is_empty() {
        eprintln!("polyorch: {}: {}", err.code(), err.diagnostic.message);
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

pub(crate) fn pre_run_error(flags: &Flags, command: &str, err: &PolyError) -> ! {
    emit_terminal_error(flags.json, command, err)
}

fn tui_flags(flags: &Flags) -> Result<Flags, PolyError> {
    let positional: Vec<&String> = flags.args.iter().skip(1).collect();
    if positional.len() > 1 {
        return Err(usage_err("tui accepts at most one manifest path"));
    }
    let Some(path) = positional.first() else {
        return Ok(flags.clone());
    };
    if flags.manifest.is_some() {
        return Err(usage_err(
            "tui accepts either --manifest or a positional manifest path, not both",
        ));
    }
    if path.starts_with('-') {
        return Err(usage_err(format!("unknown flag {path}")));
    }
    let p = Path::new(path.as_str());
    let manifest = if p.is_dir() {
        p.join("polyorch.toml")
    } else {
        p.to_path_buf()
    };
    let mut out = flags.clone();
    out.manifest = Some(manifest.to_string_lossy().into_owned());
    out.args = vec!["tui".into()];
    Ok(out)
}

pub(crate) fn describe_platform_fields(
    cfg: &Config,
    inline: &[String],
    explicit_set: Option<&str>,
) -> (Vec<String>, Option<String>, Vec<&'static str>) {
    if !inline.is_empty() {
        return (inline.to_vec(), None, Vec::new());
    }
    let (set, from_default) = match explicit_set {
        Some(set) => (Some(set.to_string()), false),
        None => (
            cfg.defaults.platform_set.clone(),
            cfg.defaults.platform_set.is_some(),
        ),
    };
    let platforms = set
        .as_deref()
        .and_then(|id| cfg.platform_sets.get(id))
        .map(|platform_set| platform_set.platforms.clone())
        .unwrap_or_default();
    let mut defaulted = Vec::new();
    if from_default && set.is_some() {
        defaulted.push("platforms");
        defaulted.push("platformSet");
    }
    (platforms, set, defaulted)
}

fn query_data(cmd: &str, arg: Option<&str>, flags: &Flags) -> Result<Value, PolyError> {
    match cmd {
        "schema" => Ok(json!({
            "versionTable": {"configSchema": 1, "lockSchema": 1, "machineSchema": 1, "provenanceSchema": 1, "externalProtocol": "1.0", "cli": env!("CARGO_PKG_VERSION"), "quickjs": polyorch_lock::QUICKJS_VERSION, "migrations": migrate::migration_table()},
            "schemas": {
                "polyorch": "schemas/polyorch.schema.json", "polyorch-lock": "schemas/polyorch-lock.schema.json",
                "query": "schemas/query.schema.json", "events": "schemas/events.schema.json",
                "diagnostics": "schemas/diagnostics.schema.json", "provenance": "schemas/provenance.schema.json"
            },
            "registryPath": "schemas/diagnostics.json"
        })),
        "list" => {
            let (_root, _m, cfg) = load_config(flags)?;
            Ok(json!({
                "targets": cfg.targets.keys().cloned().collect::<Vec<_>>(),
                "tasks": cfg.tasks.keys().cloned().collect::<Vec<_>>(),
                "envs": cfg.env.keys().cloned().collect::<Vec<_>>(),
                "deps": cfg.deps.keys().cloned().collect::<Vec<_>>(),
                "exec": cfg.exec.keys().cloned().collect::<Vec<_>>()
            }))
        }
        "graph" => {
            let (_root, _m, cfg) = load_config(flags)?;
            let mut nodes = Vec::new();
            let mut edges = Vec::new();
            for (id, t) in &cfg.targets {
                nodes.push(json!({"id": id, "kind": "target", "needs": t.needs}));
                for n in &t.needs {
                    edges.push(json!({
                        "from": format!("target:{id}"), "to": n,
                        "kind": if n.starts_with("task:") {"task"} else if n.starts_with("artifact:") {"artifact"} else {"target"}
                    }));
                }
            }
            for (id, t) in &cfg.tasks {
                nodes.push(json!({"id": id, "kind": "task", "needs": t.needs}));
                for n in &t.needs {
                    edges.push(json!({
                        "from": format!("task:{id}"), "to": n,
                        "kind": if n.starts_with("task:") {"task"} else if n.starts_with("artifact:") {"artifact"} else {"target"}
                    }));
                }
            }
            Ok(json!({"nodes": nodes, "edges": edges}))
        }
        "list-targets" => Ok(Value::Null),
        "describe" => {
            let (root, _m, cfg) = load_config(flags)?;
            let selector = arg.unwrap();
            let sel = cfg.resolve_selector(selector).map_err(config_err)?;
            match sel.kind {
                SelectorKind::Target => {
                    let t = cfg.targets.get(&sel.id).unwrap();
                    let (_env, exec_id, deps_id) =
                        cfg.resolve_target_bindings(t).map_err(config_err)?;
                    let env_id = env_select::resolve_target_env(&cfg, t, flags.env.as_deref())?;
                    let mut obj = Map::new();
                    obj.insert("selector".into(), json!(selector));
                    obj.insert("kind".into(), json!("target"));
                    obj.insert("id".into(), json!(sel.id));
                    obj.insert("adapter".into(), json!(t.adapter));
                    if let Some(verbs) =
                        target_verb_names(&root, &cfg, &sel.id, &t.adapter, &t.manifest)
                    {
                        let mut supported: std::collections::BTreeSet<String> =
                            verbs.iter().map(|v| (*v).to_string()).collect();
                        for (key, binding) in &t.actions {
                            if binding.action.is_some() || cfg.actions.contains_key(key) {
                                supported.insert(key.clone());
                            }
                        }
                        let mut actions = Vec::new();
                        for verb in STANDARD_ACTION_VERBS {
                            let mut enabled = supported.contains(verb);
                            let mut reason = if enabled {
                                None
                            } else {
                                Some(tui_action::target_unsupported_verb_reason(verb).to_string())
                            };
                            if verb == "install"
                                && enabled
                                && flags.prefix.is_none()
                                && t.actions
                                    .get("install")
                                    .and_then(|binding| binding.prefix.as_ref())
                                    .is_none()
                            {
                                enabled = false;
                                reason =
                                    Some(tui_action::INSTALL_PREFIX_REQUIRED_REASON.to_string());
                            }
                            let mut row = Map::new();
                            row.insert("id".into(), json!(verb));
                            row.insert("actionId".into(), json!(format!("target.{verb}")));
                            row.insert("enabled".into(), json!(enabled));
                            row.insert("reason".into(), json!(reason));
                            row.insert(
                                "prerequisites".into(),
                                json!(lockfile::target_action_dependencies(
                                    &root, &cfg, &sel.id, verb
                                )),
                            );
                            if verb == "install" {
                                let binding = t.actions.get("install");
                                let custom_action =
                                    binding.and_then(|b| b.action.as_ref()).is_some();
                                let mode = if custom_action {
                                    "custom"
                                } else if t.adapter == "cmake" {
                                    "managed"
                                } else {
                                    "custom"
                                };
                                if let Some(prefix) = binding
                                    .and_then(|b| b.prefix.clone())
                                    .or_else(|| flags.prefix.clone())
                                {
                                    row.insert("prefix".into(), json!(prefix));
                                }
                                row.insert("installMode".into(), json!(mode));
                                row.insert("destructiveReset".into(), json!(mode == "custom"));
                            }
                            actions.push(Value::Object(row));
                        }
                        for key in t.actions.keys() {
                            if !STANDARD_ACTION_VERBS.contains(&key.as_str()) {
                                actions.push(json!({
                                    "id": key,
                                    "actionId": format!("target.{key}"),
                                    "enabled": true,
                                    "reason": Value::Null,
                                    "custom": true,
                                    "action": t.actions[key].action,
                                    "prerequisites": lockfile::target_action_dependencies(&root, &cfg, &sel.id, key),
                                }));
                            }
                        }
                        obj.insert("verbs".into(), json!(verbs));
                        obj.insert("actions".into(), json!(actions));
                    }
                    obj.insert("needs".into(), json!(t.needs));
                    obj.insert("env".into(), json!(env_id));
                    obj.insert("exec".into(), json!(exec_id));
                    if let Some(deps_id) = &deps_id {
                        obj.insert("deps".into(), json!(deps_id));
                    }
                    let (platforms, platform_set, mut defaulted) =
                        describe_platform_fields(&cfg, &t.platforms, t.platform_set.as_deref());
                    if t.env.is_none() && flags.env.is_none() && cfg.defaults.env.is_some() {
                        defaulted.push("env");
                    }
                    if t.exec.is_none() && cfg.defaults.exec.is_some() {
                        defaulted.push("exec");
                    }
                    if t.deps.is_none() && deps_id.is_some() {
                        defaulted.push("deps");
                    }
                    if !platforms.is_empty() {
                        obj.insert("platforms".into(), json!(platforms));
                    }
                    if let Some(set) = platform_set {
                        obj.insert("platformSet".into(), json!(set));
                    }
                    if !defaulted.is_empty() {
                        obj.insert("defaulted".into(), json!(defaulted));
                    }
                    Ok(Value::Object(obj))
                }
                SelectorKind::Task => {
                    let t = cfg.tasks.get(&sel.id).unwrap();
                    let (_env, exec_id, deps_id) =
                        cfg.resolve_task_bindings(t).map_err(config_err)?;
                    let env_id = env_select::resolve_task_env(&cfg, t, flags.env.as_deref())?;
                    let mut obj = Map::new();
                    obj.insert("selector".into(), json!(selector));
                    obj.insert("kind".into(), json!("task"));
                    obj.insert("id".into(), json!(sel.id));
                    obj.insert("needs".into(), json!(t.needs));
                    obj.insert("env".into(), json!(env_id));
                    obj.insert("exec".into(), json!(exec_id));
                    if let Some(deps_id) = &deps_id {
                        obj.insert("deps".into(), json!(deps_id));
                    }
                    let (platforms, platform_set, mut defaulted) =
                        describe_platform_fields(&cfg, &t.platforms, t.platform_set.as_deref());
                    if t.env_binding.is_none() && flags.env.is_none() && cfg.defaults.env.is_some()
                    {
                        defaulted.push("env");
                    }
                    if t.exec_binding.is_none() && cfg.defaults.exec.is_some() {
                        defaulted.push("exec");
                    }
                    if t.deps_binding.is_none() && deps_id.is_some() {
                        defaulted.push("deps");
                    }
                    if !platforms.is_empty() {
                        obj.insert("platforms".into(), json!(platforms));
                    }
                    if let Some(set) = platform_set {
                        obj.insert("platformSet".into(), json!(set));
                    }
                    if !defaulted.is_empty() {
                        obj.insert("defaulted".into(), json!(defaulted));
                    }
                    Ok(Value::Object(obj))
                }
                SelectorKind::Artifact => {
                    let mut obj = Map::new();
                    obj.insert("selector".into(), json!(selector));
                    obj.insert("kind".into(), json!("artifact"));
                    obj.insert("id".into(), json!(sel.id));
                    Ok(Value::Object(obj))
                }
                SelectorKind::Bundle => {
                    let bundle = cfg.bundles.get(&sel.id).unwrap();
                    let members: Vec<Value> = bundle
                        .members
                        .iter()
                        .map(|member| {
                            let target = cfg.targets.get(&member.target).unwrap();
                            let env_id =
                                env_select::resolve_target_env(&cfg, target, flags.env.as_deref())?;
                            Ok(json!({
                                "target": member.target,
                                "slot": member.slot,
                                "dest": member.dest,
                                "env": env_id,
                                "adapter": target.adapter,
                            }))
                        })
                        .collect::<Result<_, PolyError>>()?;
                    Ok(json!({
                        "selector": selector,
                        "kind": "bundle",
                        "id": sel.id,
                        "layout": bundle.layout,
                        "outDir": bundle.out_dir,
                        "actions": ["pack", "install", "deploy"],
                        "members": members,
                    }))
                }
            }
        }
        "plan" => {
            let (root, _m, cfg) = load_config(flags)?;
            let platform = flags
                .platform
                .clone()
                .unwrap_or_else(|| polyorch_core::platform::host_platform_id().to_string());
            validate_platform(&platform)?;
            let selector_arg = arg.unwrap();
            let requested_parallel =
                crate::parallel_policy::resolve_requested(&cfg, flags.jobs, flags.workers)?;
            let parallel_policy = crate::parallel_policy::policy_json(&requested_parallel);
            let plan = build_plan_with_native_deps(&root, &cfg, &platform, selector_arg)?;
            run::validate_deploy_plan(
                &cfg,
                &plan,
                selector_arg,
                flags.confirm,
                flags.frozen,
                false,
            )?;
            run::validate_clean_plan(&plan)?;
            // Read-only adapter probes only; never configure or execute project code.
            let mut target_ids = std::collections::BTreeSet::new();
            for node in &plan.nodes {
                if let Some(target) = &node.target {
                    target_ids.insert(target.clone());
                }
            }
            let ctx = lockfile::host_adapter_context(&root, &platform, lock_mode(flags));
            for target_id in &target_ids {
                let adapter = make_adapter(&root, target_id, &cfg)?;
                let report = adapter
                    .probe_readonly(&ctx)
                    .map_err(adapter_to_validation)?;
                if report.requires_configure {
                    return Err(PolyError::validation(Diagnostic::error(
                        "POLYORCH_ADAPTER_PROBE_NEEDS_CONFIGURE",
                        format!(
                            "read-only probe for target {target_id} requires an explicit configure step"
                        ),
                    )));
                }
            }
            let mut action_details = Vec::new();
            for node in &plan.nodes {
                let (Some(target_id), Some(verb_text)) = (&node.target, &node.verb) else {
                    continue;
                };
                let Some(target) = cfg.targets.get(target_id) else {
                    continue;
                };
                let custom_decl = target
                    .actions
                    .get(verb_text)
                    .and_then(|b| b.action.as_deref())
                    .or_else(|| {
                        if polyorch_adapters::Verb::parse(verb_text).is_none() {
                            Some(verb_text.as_str())
                        } else {
                            None
                        }
                    })
                    .and_then(|id| cfg.actions.get(id));
                if let Some(decl) = custom_decl {
                    let outputs = decl.outputs.clone();
                    action_details.push(json!({
                        "id": node.id,
                        "verb": verb_text,
                        "runtime": "js",
                        "script": decl.script,
                        "permissions": decl.permissions,
                        "outputs": outputs,
                        "notes": ["JavaScript action executes only on explicit run (never during plan/dry-run)"],
                    }));
                    continue;
                }
                let Some(verb) = polyorch_adapters::Verb::parse(verb_text) else {
                    continue;
                };
                let adapter = make_adapter(&root, target_id, &cfg)?;
                let mut action_ctx = ctx.clone();
                if let Some(binding) = target.actions.get(verb_text) {
                    if action_ctx.action_out_dir.is_none() {
                        action_ctx.action_out_dir = binding.out_dir.clone();
                    }
                    if action_ctx.install_prefix.is_none() {
                        action_ctx.install_prefix = binding.prefix.clone();
                    }
                    if action_ctx.deploy_destination.is_none() {
                        action_ctx.deploy_destination = binding.destination.clone();
                    }
                }
                if let Some(value) = flags.out_dir.as_deref() {
                    action_ctx.action_out_dir =
                        Some(run::validate_action_path_flag("--out-dir", value)?);
                }
                if let Some(value) = flags.prefix.as_deref() {
                    action_ctx.install_prefix =
                        Some(run::validate_action_path_flag("--prefix", value)?);
                }
                if let Some(value) = flags.destination.as_deref() {
                    action_ctx.deploy_destination = Some(value.to_string());
                }
                if verb_text == "install" {
                    let pack_output = action_ctx.action_out_dir.clone().or_else(|| {
                        target
                            .actions
                            .get("pack")
                            .and_then(|binding| binding.out_dir.clone())
                    });
                    if let Some(output) = pack_output {
                        action_ctx.pack_output = Some(output);
                    }
                }
                let action_plan = adapter
                    .plan(&action_ctx, verb)
                    .map_err(adapter_to_validation)?;
                let mut sizes = Map::new();
                for output in &action_plan.outputs {
                    if let Some(size) = preview_path_size(&root.join(output)) {
                        sizes.insert(output.clone(), json!(size));
                    }
                }
                action_details.push(json!({
                    "id": node.id,
                    "verb": verb_text,
                    "target": target_id,
                    "adapter": target.adapter,
                    "commands": action_plan.commands,
                    "outputs": action_plan.outputs,
                    "notes": action_plan.notes,
                    "outputSizes": sizes,
                    "prerequisites": lockfile::target_action_dependencies(&root, &cfg, target_id, verb_text),
                }));
            }
            let tasks: Vec<Value> = plan
                .nodes
                .iter()
                .map(|n| json!({"id": n.id, "kind": n.kind, "needs": n.needs}))
                .collect();
            let steps: Vec<String> = plan.nodes.iter().map(|n| n.id.clone()).collect();
            // Plugins are a code-execution boundary; plan/--dry-run never launches them.
            let plugins: Vec<Value> = cfg
                .plugins
                .iter()
                .map(|(id, plugin)| {
                    json!({
                        "id": id,
                        "kind": plugin.kind,
                        "command": plugin.command,
                        "trust": "code-execution",
                        "executionBoundary": "external-plugin",
                        "executed": false
                    })
                })
                .collect();
            Ok(json!({
                "selector": arg,
                "platform": platform,
                "tasks": tasks,
                "steps": steps,
                "actions": action_details,
                "plugins": plugins,
                "parallel": parallel_policy
            }))
        }
        "doctor" => {
            let (root, _m, cfg) = load_config(flags)?;
            let (referenced_envs, referenced_deps, referenced_execs) = referenced_bindings(&cfg);
            let mut active_envs: BTreeSet<String> = match flags.env.as_deref() {
                Some(override_id) => BTreeSet::from([override_id.to_string()]),
                None => referenced_envs,
            };
            if let Some(id) = &flags.toolchain {
                active_envs.insert(id.clone());
            }
            for dep_id in cfg.deps.keys() {
                if let Ok(Some(id)) = cfg.resolve_dep_toolchain(dep_id, flags.toolchain.as_deref())
                {
                    active_envs.insert(id);
                }
            }
            let mut checks = Vec::new();
            checks.push(json!({"name": "config", "status": "ok"}));
            checks.push(json!({
                "name": "polyorch-version",
                "status": "ok",
                "detail": format!("CLI {} satisfies `{}`", env!("CARGO_PKG_VERSION"), cfg.workspace.polyorch)
            }));
            if root.join("polyorch.lock").is_file() {
                checks.push(json!({"name": "lock", "status": "ok"}));
            } else {
                checks.push(json!({
                    "name": "lock",
                    "status": "warn",
                    "hint": "run a default build to generate polyorch.lock (for example: polyorch build target:<id>)"
                }));
            }
            let host_platform = polyorch_core::platform::host_platform_id().to_string();
            let mut platform_check = json!({
                "name": "platform",
                "status": "ok",
                "detail": host_platform
            });
            if let Some(set_id) = &cfg.defaults.platform_set {
                if let Some(ps) = cfg.platform_sets.get(set_id) {
                    if !ps.platforms.iter().any(|p| p == &host_platform) {
                        platform_check["status"] = json!("warn");
                        platform_check["hint"] = json!(format!(
                            "host platform `{host_platform}` is not in platform_set `{set_id}`; add it or pass --platform"
                        ));
                    }
                }
            }
            checks.push(platform_check);
            let host_profile = polyorch_core::platform::HostPlatform::probe_host();
            checks.push(json!({
                "name": "platform-prerequisites",
                "status": "ok",
                "detail": format!(
                    "libc={} glibc={} GLIBCXX={} CXXABI={} kernel={} distro={}",
                    host_profile
                        .libc
                        .map(|libc| libc.to_string())
                        .unwrap_or_else(|| "unknown".into()),
                    host_profile.glibc.as_deref().unwrap_or("unknown"),
                    host_profile.glibcxx.as_deref().unwrap_or("unknown"),
                    host_profile.cxxabi.as_deref().unwrap_or("unknown"),
                    host_profile.kernel.as_deref().unwrap_or("unknown"),
                    host_profile
                        .distro
                        .as_ref()
                        .map(|(id, version)| format!("{id}-{version}"))
                        .unwrap_or_else(|| "unknown".into()),
                )
            }));
            let pixi_check = if sibling_bundled_pixi().is_some() {
                json!({
                    "name": "pixi",
                    "status": "ok",
                    "detail": format!("bundled {}", bundled_pixi_version())
                })
            } else if let Some(host_pixi) = find_on_path("pixi") {
                json!({
                    "name": "pixi",
                    "status": "warn",
                    "detail": format!("host {}", host_pixi.display()),
                    "hint": "host pixi found on PATH; release archives bundle pixi beside polyorch"
                })
            } else {
                json!({
                    "name": "pixi",
                    "status": "error",
                    "hint": "pixi is not bundled beside polyorch and was not found on PATH; install pixi or use a release archive"
                })
            };
            checks.push(pixi_check);
            for (id, target) in &cfg.targets {
                if let Some(required_host) = &target.requires_host {
                    if required_host != &host_platform {
                        checks.push(json!({
                            "name": format!("target:{id}:requires_host"),
                            "status": "warn",
                            "hint": format!(
                                "target `{id}` requires host `{required_host}`, host is `{host_platform}`"
                            )
                        }));
                    }
                }
                if let Some(prerequisites) = &target.prerequisites {
                    let result = core_platform_prerequisites(prerequisites)
                        .and_then(|parsed| parsed.check_against(&host_profile));
                    if let Err(error) = result {
                        checks.push(json!({
                            "name": format!("target:{id}:prerequisites"),
                            "status": "fail",
                            "hint": error.diagnostic.message
                        }));
                    }
                }
            }
            for (id, e) in &cfg.env {
                let mut hints: Vec<String> = Vec::new();
                let mut detail: Option<String> = None;
                let mut missing_manifest = false;
                let bundled_pixi = sibling_bundled_pixi();
                let status = match e.provider.as_str() {
                    "system" => "ok",
                    "conda" => {
                        let manifest = e
                            .manifest
                            .clone()
                            .unwrap_or_else(|| "environment.yml".into());
                        if !root.join(&manifest).is_file() {
                            missing_manifest = true;
                            hints.push(format!(
                                "create missing Conda manifest `{manifest}` or update env.{id}.manifest"
                            ));
                        }
                        if let Some(lockfile) = &e.lockfile {
                            if !root.join(lockfile).is_file() {
                                hints.push(format!(
                                    "generate missing Conda lockfile `{lockfile}` or remove env.{id}.lockfile"
                                ));
                            }
                        }
                        if find_on_path("conda").is_none() {
                            hints.push(
                                "install conda/mamba/miniforge and ensure `conda` is on PATH"
                                    .into(),
                            );
                        } else if let Some(v) = (!flags.no_subprocess_probes)
                            .then(|| tool_version("conda"))
                            .flatten()
                        {
                            detail = Some(v);
                        }
                        if missing_manifest {
                            "error"
                        } else if hints.is_empty() {
                            "ok"
                        } else {
                            "warn"
                        }
                    }
                    "pixi" => {
                        if let Some(manifest) = &e.manifest {
                            if !root.join(manifest).is_file() {
                                missing_manifest = true;
                                hints.push(format!("create missing pixi manifest `{manifest}` or update env.{id}.manifest"));
                            }
                        }
                        if let Some(lockfile) = &e.lockfile {
                            if !root.join(lockfile).is_file() {
                                missing_manifest = true;
                                hints.push(format!(
                                    "generate missing pixi lockfile `{lockfile}` with `pixi lock`"
                                ));
                            }
                        }
                        if bundled_pixi.is_none() && find_on_path("pixi").is_none() {
                            hints.push(
                                "install pixi from https://pixi.sh and ensure an executable `pixi` is on PATH"
                                    .into(),
                            );
                        } else if bundled_pixi.is_some() {
                            detail = Some(format!("bundled {}", bundled_pixi_version()));
                        } else if let Some(v) = (!flags.no_subprocess_probes)
                            .then(|| tool_version("pixi"))
                            .flatten()
                        {
                            detail = Some(v);
                        }
                        if missing_manifest {
                            "error"
                        } else if hints.is_empty() {
                            "ok"
                        } else {
                            "warn"
                        }
                    }
                    other => {
                        hints.push(format!(
                            "verify env provider `{other}` is supported; built-ins are system/pixi/conda"
                        ));
                        "warn"
                    }
                };
                let mut item = json!({"name": format!("env:{id}"), "status": status});
                item["provider"] = json!(e.provider);
                if let Some(manifest) = &e.manifest {
                    item["manifest"] = json!(manifest);
                }
                if let Some(lockfile) = &e.lockfile {
                    item["lockfile"] = json!(lockfile);
                }
                if let Some(environment) = &e.environment {
                    item["environment"] = json!(environment);
                }
                if e.provider == "pixi" || e.provider == "conda" {
                    let env_name = e
                        .environment
                        .clone()
                        .unwrap_or_else(|| "default".to_string());
                    let prefix = if e.provider == "pixi" {
                        format!(".pixi/envs/{env_name}")
                    } else {
                        format!(".polyorch/envs/conda/{env_name}")
                    };
                    item["prefix"] = json!(prefix);
                }
                item["active"] = json!(active_envs.contains(id));
                let used_by_deps: Vec<String> = cfg
                    .deps
                    .keys()
                    .filter(|dep_id| {
                        cfg.resolve_dep_toolchain(dep_id, flags.toolchain.as_deref())
                            .ok()
                            .flatten()
                            .as_deref()
                            == Some(id.as_str())
                    })
                    .cloned()
                    .collect();
                if !used_by_deps.is_empty() {
                    item["usedByDeps"] = json!(used_by_deps);
                }
                if let Some(d) = detail {
                    item["detail"] = json!(d);
                }
                if let Some(hint) = hints.first() {
                    item["hint"] = json!(hint);
                }
                checks.push(item);
            }
            for (id, d) in &cfg.deps {
                let mut hints: Vec<String> = Vec::new();
                let mut detail: Option<String> = None;
                let toolchain_id = match cfg.resolve_dep_toolchain(id, flags.toolchain.as_deref()) {
                    Ok(value) => value,
                    Err(error) => {
                        return Err(config_err(error));
                    }
                };
                let tool_source = cfg
                    .resolve_dep_tool_source(id, flags.toolchain.as_deref())
                    .map_err(config_err)?;
                let base_toolchain = cfg.resolve_dep_toolchain(id, None).ok().flatten();
                let toolchain_override = matches!(
                    (&flags.toolchain, &base_toolchain),
                    (Some(flag), base) if base.as_deref() != Some(flag.as_str())
                );
                let toolchain_provider = toolchain_id
                    .as_ref()
                    .and_then(|tc| cfg.env.get(tc))
                    .map(|env| env.provider.clone())
                    .unwrap_or_else(|| "host".to_string());
                let status = match d.provider.as_str() {
                    "vcpkg" | "conan" => {
                        let manifest = match d.provider.as_str() {
                            "vcpkg" => d.manifest.clone().unwrap_or_else(|| "vcpkg.json".into()),
                            _ => d.manifest.clone().unwrap_or_else(|| "conanfile.py".into()),
                        };
                        if !root.join(&manifest).is_file() {
                            hints.push(format!(
                                "create missing {} manifest `{manifest}` or update deps.{id}.manifest",
                                d.provider
                            ));
                        }
                        if d.provider == "conan" {
                            let lockfile = d.lockfile.clone().unwrap_or_else(|| {
                                manifest
                                    .rsplit_once('/')
                                    .map(|(dir, _)| format!("{dir}/conan.lock"))
                                    .unwrap_or_else(|| "conan.lock".into())
                            });
                            if !root.join(&lockfile).is_file() {
                                hints.push(format!(
                                    "generate missing Conan lockfile `{lockfile}` with `conan lock`"
                                ));
                            }
                        }
                        if let Some(profile) = &d.profile {
                            if !root.join(profile).is_file() {
                                hints.push(format!("create missing Conan profile `{profile}`"));
                            }
                        }
                        let probe = deps_doctor_probe(
                            &root,
                            &cfg,
                            flags,
                            id,
                            d,
                            toolchain_id.as_deref(),
                            tool_source,
                            &mut hints,
                        );
                        detail = probe.detail.clone();
                        let mut item_extra = Some(probe);
                        hints.extend(deps_toolchain_mismatch_hints(
                            &cfg,
                            id,
                            toolchain_id.as_deref(),
                        ));
                        let status = if hints.iter().any(|h| {
                            h.starts_with("create missing") || h.starts_with("generate missing")
                        }) {
                            "error"
                        } else if hints.is_empty() {
                            "ok"
                        } else {
                            "warn"
                        };
                        let mut item = json!({"name": format!("deps:{id}"), "status": status});
                        item["provider"] = json!(d.provider);
                        if let Some(manifest) = &d.manifest {
                            item["manifest"] = json!(manifest);
                        }
                        if let Some(lockfile) = &d.lockfile {
                            item["lockfile"] = json!(lockfile);
                        }
                        if let Some(profile) = &d.profile {
                            item["profile"] = json!(profile);
                        }
                        if let Some(triplet) = &d.triplet {
                            item["triplet"] = json!(triplet);
                        }
                        item["active"] = json!(referenced_deps.contains(id));
                        item["toolchain"] =
                            json!(toolchain_id.clone().unwrap_or_else(|| "-".into()));
                        item["toolchainProvider"] = json!(toolchain_provider);
                        item["toolSource"] = json!(tool_source);
                        item["toolchainOverride"] = json!(toolchain_override);
                        if let Some(probe) = item_extra.take() {
                            item["tool"] = json!(probe.tool);
                            item["toolVersion"] = json!(probe.tool_version);
                            if let Some(path) = &probe.tool_path {
                                item["toolPath"] = json!(path.to_string_lossy());
                            }
                            if d.provider == "vcpkg" {
                                item["vcpkgRoot"] = json!(probe
                                    .vcpkg_root
                                    .as_ref()
                                    .map(|p| p.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| "-".into()));
                            }
                            if d.provider == "conan" {
                                item["conanHome"] = json!(probe
                                    .conan_home
                                    .as_ref()
                                    .map(|p| p.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| "-".into()));
                            }
                        }
                        if let Some(detail_value) = detail {
                            item["detail"] = json!(detail_value);
                        }
                        if !hints.is_empty() {
                            item["hint"] = json!(hints.join("; "));
                        }
                        checks.push(item);
                        continue;
                    }
                    _ => {
                        hints.push(format!(
                            "verify deps provider `{}` is supported; built-ins are vcpkg/conan",
                            d.provider
                        ));
                        "warn"
                    }
                };
                let mut item = json!({"name": format!("deps:{id}"), "status": status});
                item["provider"] = json!(d.provider);
                if let Some(manifest) = &d.manifest {
                    item["manifest"] = json!(manifest);
                }
                if let Some(lockfile) = &d.lockfile {
                    item["lockfile"] = json!(lockfile);
                }
                if let Some(profile) = &d.profile {
                    item["profile"] = json!(profile);
                }
                if let Some(triplet) = &d.triplet {
                    item["triplet"] = json!(triplet);
                }
                item["active"] = json!(referenced_deps.contains(id));
                item["toolchain"] = json!(toolchain_id.clone().unwrap_or_else(|| "-".into()));
                item["toolchainProvider"] = json!(toolchain_provider);
                item["toolSource"] = json!(tool_source);
                item["toolchainOverride"] = json!(toolchain_override);
                if let Some(detail_value) = detail {
                    item["detail"] = json!(detail_value);
                }
                if !hints.is_empty() {
                    item["hint"] = json!(hints.join("; "));
                }
                checks.push(item);
            }
            for (id, e) in &cfg.exec {
                let mut hints: Vec<String> = Vec::new();
                let status = match e.provider.as_str() {
                    "host" => "ok",
                    "docker" | "podman" => {
                        let tool = e.provider.as_str();
                        if e.image.is_none()
                            || e.digest.is_none()
                            || e.uid.is_none()
                            || e.gid.is_none()
                        {
                            hints.push(format!(
                                "set exec.{id}.image, digest, uid, and gid for container execution"
                            ));
                        }
                        if find_on_path(tool).is_none() {
                            hints.push(format!(
                                "install `{tool}` on PATH (needed by exec provider `{tool}` for `{id}`)"
                            ));
                        }
                        if hints.is_empty() {
                            "ok"
                        } else {
                            "warn"
                        }
                    }
                    other => {
                        hints.push(format!(
                            "unsupported exec provider `{other}`; built-ins are host/docker/podman"
                        ));
                        "warn"
                    }
                };
                let mut item = json!({"name": format!("exec:{id}"), "status": status});
                item["provider"] = json!(e.provider);
                item["active"] = json!(referenced_execs.contains(id));
                if let Some(hint) = hints.first() {
                    item["hint"] = json!(hint);
                }
                checks.push(item);
            }
            for (id, t) in &cfg.targets {
                if !root.join(&t.manifest).is_file() {
                    checks.push(json!({
                        "name": format!("target:{id}"),
                        "status": "error",
                        "hint": format!("create missing manifest `{}` or update targets.{id}.manifest", t.manifest)
                    }));
                    continue;
                }
                let tool = match t.adapter.as_str() {
                    "cmake" => Some("cmake"),
                    "cargo" => Some("cargo"),
                    "python" => Some("uv"),
                    "node" => Some(t.package_manager.as_deref().unwrap_or("pnpm")),
                    "dotnet" => Some("dotnet"),
                    "gradle" => Some("gradle"),
                    "flutter" => Some("flutter"),
                    "swiftpm" => Some("swift"),
                    "colcon" => Some("colcon"),
                    _ => None,
                };
                let mut item = json!({"name": format!("target:{id}"), "status": "ok"});
                if let Some(tool) = tool {
                    item["tool"] = json!(tool);
                }
                let env_id = match env_select::resolve_target_env(&cfg, t, flags.env.as_deref()) {
                    Ok(env_id) => env_id,
                    Err(error) => {
                        item["status"] = json!("error");
                        item["hint"] = json!(error.diagnostic.message);
                        checks.push(item);
                        continue;
                    }
                };
                let Some(search) = env_tool_search(&root, &cfg, &env_id) else {
                    item["status"] = json!("warn");
                    item["hint"] = json!(format!(
                        "env `{env_id}` provider cannot be searched for target `{id}` tools"
                    ));
                    checks.push(item);
                    continue;
                };
                if let Some(hint) = &search.prefix_missing {
                    item["status"] = json!("warn");
                    item["hint"] = json!(hint);
                    checks.push(item);
                    continue;
                }
                let mut found_tool: Option<PathBuf> = None;
                if let Some(tool) = tool {
                    match find_tool_in_dirs(tool, &search.dirs) {
                        Some(path) => found_tool = Some(path),
                        None => {
                            item["status"] = json!("warn");
                            item["hint"] = json!(format!(
                                "missing `{tool}` in env `{env_id}` (add it to the environment manifest and materialize the env)"
                            ));
                        }
                    }
                }
                if t.adapter == "cmake" && item["status"] == "ok" {
                    if find_compiler_in_dirs(false, &search.dirs).is_none() {
                        item["status"] = json!("warn");
                        item["hint"] = json!(format!(
                            "missing C compiler in env `{env_id}` (need cc, gcc, clang, or *-cc|*-gcc|*-clang)"
                        ));
                    } else if find_compiler_in_dirs(true, &search.dirs).is_none() {
                        item["status"] = json!("warn");
                        item["hint"] = json!(format!(
                            "missing C++ compiler in env `{env_id}` (need c++, g++, clang++, or *-c++|*-g++|*-clang++)"
                        ));
                    }
                }
                if item["status"] == "ok" && !flags.no_subprocess_probes {
                    if let (Some(tool), Some(path)) = (tool, found_tool.as_deref()) {
                        let _ = tool;
                        if let Some(detail) = version_probe_in_env(path, &search.path_value) {
                            item["detail"] = json!(detail);
                        }
                    }
                }
                checks.push(item);
            }
            for (id, plugin) in &cfg.plugins {
                let program = &plugin.command[0];
                let explicit_path = program.contains('/');
                let resolved = if Path::new(program).is_absolute() {
                    PathBuf::from(program)
                } else {
                    root.join(program)
                };
                if !explicit_path || !is_executable_file(&resolved) {
                    checks.push(json!({
                        "name": format!("plugin:{id}"),
                        "status": "error",
                        "hint": if explicit_path {
                            format!("plugin `{id}` executable is missing or not executable: {program}")
                        } else {
                            format!("plugin `{id}` command must be an explicit path (no implicit PATH lookup): {program}")
                        }
                    }));
                    continue;
                }
                let mut missing: Vec<String> = Vec::new();
                for name in plugin.pass_env.iter().chain(plugin.secrets.iter()) {
                    if env::var_os(name).is_none() {
                        missing.push(name.clone());
                    }
                }
                if missing.is_empty() {
                    checks.push(json!({"name": format!("plugin:{id}"), "status": "ok"}));
                } else {
                    checks.push(json!({
                        "name": format!("plugin:{id}"),
                        "status": "warn",
                        "hint": format!("export required plugin environment variable(s): {}", missing.join(", "))
                    }));
                }
            }
            for (name, path, label) in [
                ("state-dir", root.join(".polyorch"), ".polyorch"),
                ("runs-dir", root.join(".polyorch/runs"), ".polyorch/runs"),
            ] {
                if !path.exists() {
                    checks.push(json!({
                        "name": name,
                        "status": "ok",
                        "detail": format!("{label} not created yet (created on first run)")
                    }));
                } else if !dir_private(&path) {
                    checks.push(json!({
                        "name": name,
                        "status": "error",
                        "hint": format!("directory `{label}` must be private 0700: run `chmod 700 {label}`")
                    }));
                } else {
                    checks.push(json!({"name": name, "status": "ok"}));
                }
            }
            checks.extend(doctor_state_checks(&root));
            Ok(json!({"checks": checks}))
        }
        "env" => {
            if arg == Some("show") {
                let (_root, _m, cfg) = load_config(flags)?;
                let target_id = flags.args.get(2).cloned().unwrap_or_default();
                let id = if cfg.env.contains_key(&target_id) {
                    if let Some(override_id) = flags.env.as_deref() {
                        if override_id != target_id {
                            return Err(usage_err(format!(
                                "--env `{override_id}` conflicts with env show `{target_id}`"
                            )));
                        }
                    }
                    target_id
                } else {
                    let target = cfg
                        .targets
                        .get(&target_id)
                        .ok_or_else(|| usage_err("env show requires env id or target"))?;
                    env_select::resolve_target_env(&cfg, target, flags.env.as_deref())?
                };
                let e = cfg
                    .env
                    .get(&id)
                    .ok_or_else(|| usage_err(format!("unknown env {id}")))?;
                let mut obj = Map::new();
                obj.insert("id".into(), json!(id));
                obj.insert("provider".into(), json!(e.provider));
                if let Some(manifest) = &e.manifest {
                    obj.insert("manifest".into(), json!(manifest));
                }
                if let Some(lockfile) = &e.lockfile {
                    obj.insert("lockfile".into(), json!(lockfile));
                }
                if let Some(environment) = &e.environment {
                    obj.insert("environment".into(), json!(environment));
                }
                obj.insert("resolved".into(), json!({}));
                Ok(Value::Object(obj))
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
            let artifacts: Vec<Value> = refs
                .into_iter()
                .map(|r| {
                    json!({
                        "id": format!("artifact:{r}"),
                        "kind": "artifact",
                        "classification": "plugin-reported"
                    })
                })
                .collect();
            Ok(json!({"artifacts": artifacts}))
        }
        "explain" => {
            let (_root, _m, cfg) = load_config(flags)?;
            let platform = flags
                .platform
                .clone()
                .unwrap_or_else(|| polyorch_core::platform::host_platform_id().to_string());
            let ex = graph::explain(&cfg, &platform, arg.unwrap())?;
            Ok(json!({
                "selector": arg,
                "kind": "target",
                "dependencies": ex.dependencies,
                "blockers": [],
                "plan": {"nodes": ex.nodes.len()}
            }))
        }
        "dependents" => {
            let (_root, _m, cfg) = load_config(flags)?;
            let deps = graph::dependents(&cfg, arg.unwrap())?;
            Ok(json!({"selector": arg, "dependents": deps}))
        }
        "fs" => {
            let sub = arg.unwrap_or("");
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
                    let mut exclude = Vec::new();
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
                            "--exclude" => {
                                i += 1;
                                exclude.push(
                                    flags
                                        .args
                                        .get(i)
                                        .cloned()
                                        .ok_or_else(|| usage_err("--exclude requires value"))?,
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
                    let opts = CopyOptions::new(from.clone(), to.clone())
                        .replace(replace)
                        .exclude(exclude);
                    fsroot.copy(&opts)?;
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
    }
}

fn referenced_bindings(cfg: &Config) -> (BTreeSet<String>, BTreeSet<String>, BTreeSet<String>) {
    let mut envs = BTreeSet::new();
    let mut deps = BTreeSet::new();
    let mut execs = BTreeSet::new();
    for target in cfg.targets.values() {
        if let Ok((env, exec, deps_id)) = cfg.resolve_target_bindings(target) {
            envs.insert(env);
            execs.insert(exec);
            if let Some(id) = deps_id {
                deps.insert(id);
            }
        }
    }
    for task in cfg.tasks.values() {
        if let Ok((env, exec, deps_id)) = cfg.resolve_task_bindings(task) {
            envs.insert(env);
            execs.insert(exec);
            if let Some(id) = deps_id {
                deps.insert(id);
            }
        }
    }
    if let Some(id) = &cfg.defaults.env {
        envs.insert(id.clone());
    }
    if let Some(id) = &cfg.defaults.deps {
        deps.insert(id.clone());
    }
    if let Some(id) = &cfg.defaults.exec {
        execs.insert(id.clone());
    }
    (envs, deps, execs)
}

struct EnvToolSearch {
    dirs: Vec<PathBuf>,
    path_value: String,
    prefix_missing: Option<String>,
}

fn env_tool_search(root: &Path, cfg: &Config, env_id: &str) -> Option<EnvToolSearch> {
    let binding = cfg.env.get(env_id)?;
    match binding.provider.as_str() {
        "system" => {
            let path_value = env::var("PATH").unwrap_or_default();
            let dirs = path_value
                .split(':')
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from)
                .collect();
            Some(EnvToolSearch {
                dirs,
                path_value,
                prefix_missing: None,
            })
        }
        "pixi" => {
            let env_name = binding
                .environment
                .clone()
                .unwrap_or_else(|| "default".to_string());
            let manifest = binding
                .manifest
                .clone()
                .unwrap_or_else(|| "pixi.toml".to_string());
            let lockfile =
                binding
                    .lockfile
                    .clone()
                    .unwrap_or_else(|| match manifest.rsplit_once('/') {
                        Some((dir, _)) if !dir.is_empty() => format!("{dir}/pixi.lock"),
                        _ => "pixi.lock".to_string(),
                    });
            bound_env_tool_search(
                root,
                env_id,
                "pixi",
                &format!(".pixi/envs/{env_name}"),
                &manifest,
                Some(&lockfile),
                &env_name,
            )
        }
        "conda" => {
            let env_name = binding
                .environment
                .clone()
                .unwrap_or_else(|| "default".to_string());
            let manifest = binding
                .manifest
                .clone()
                .unwrap_or_else(|| "environment.yml".to_string());
            bound_env_tool_search(
                root,
                env_id,
                "conda",
                &format!(".polyorch/envs/conda/{env_name}"),
                &manifest,
                binding.lockfile.as_deref(),
                &env_name,
            )
        }
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn bound_env_tool_search(
    root: &Path,
    env_id: &str,
    provider: &str,
    prefix_rel: &str,
    manifest: &str,
    lockfile: Option<&str>,
    environment: &str,
) -> Option<EnvToolSearch> {
    let prefix_dir = root.join(prefix_rel);
    let prefix_missing = if prefix_dir.is_dir() {
        None
    } else {
        Some(format!(
            "materialize env `{env_id}`: prefix `{prefix_rel}` is missing (run `polyorch env install --env {env_id}`)"
        ))
    };
    let bin = prefix_dir.join("bin");
    let mut dirs = vec![bin.clone()];
    let mut path_parts = vec![bin.to_string_lossy().into_owned()];
    for extra in
        polyorch_providers::activation_path_dirs(root, provider, manifest, lockfile, environment)
    {
        let candidate = PathBuf::from(&extra);
        if !dirs.contains(&candidate) {
            path_parts.push(extra);
            dirs.push(candidate);
        }
    }
    Some(EnvToolSearch {
        dirs,
        path_value: path_parts.join(":"),
        prefix_missing,
    })
}

struct DepsDoctorProbe {
    tool_path: Option<PathBuf>,
    tool: String,
    tool_version: String,
    detail: Option<String>,
    vcpkg_root: Option<PathBuf>,
    conan_home: Option<PathBuf>,
}

fn deps_toolchain_mismatch_hints(
    cfg: &Config,
    dep_id: &str,
    toolchain_id: Option<&str>,
) -> Vec<String> {
    let Some(tc) = toolchain_id else {
        return Vec::new();
    };
    let mut hints = Vec::new();
    for (target_id, target) in &cfg.targets {
        if let Ok((env_id, _, deps)) = cfg.resolve_target_bindings(target) {
            if deps.as_deref() == Some(dep_id) && env_id != tc {
                hints.push(format!(
                    "toolchain differs from target env: target:{target_id} uses `{env_id}`, deps.{dep_id} uses `{tc}`"
                ));
            }
        }
    }
    for (task_id, task) in &cfg.tasks {
        if let Ok((env_id, _, deps)) = cfg.resolve_task_bindings(task) {
            if deps.as_deref() == Some(dep_id) && env_id != tc {
                hints.push(format!(
                    "toolchain differs from target env: task:{task_id} uses `{env_id}`, deps.{dep_id} uses `{tc}`"
                ));
            }
        }
    }
    hints
}

#[allow(clippy::too_many_arguments)]
fn deps_doctor_probe(
    root: &Path,
    cfg: &Config,
    flags: &Flags,
    dep_id: &str,
    binding: &DepBinding,
    toolchain_id: Option<&str>,
    tool_source: &str,
    hints: &mut Vec<String>,
) -> DepsDoctorProbe {
    let tool_name = match binding.provider.as_str() {
        "vcpkg" => "vcpkg",
        "conan" => "conan",
        _ => "",
    };
    let toolchain_provider = toolchain_id
        .and_then(|id| cfg.env.get(id))
        .map(|binding| binding.provider.as_str());
    let effective_toolchain = toolchain_id.unwrap_or("system");
    let mut ctx = polyorch_providers::RunContext::new(
        root,
        polyorch_core::platform::host_platform_id(),
        polyorch_providers::Mode::Default,
    )
    .with_toolchain_id(effective_toolchain);
    if let Some(tc) = toolchain_id {
        if let Some(search) = env_tool_search(root, cfg, tc) {
            ctx = ctx.with_env("PATH", search.path_value);
        }
    } else if tool_source == "system" {
        if let Ok(path) = env::var("PATH") {
            ctx = ctx.with_env("PATH", path);
        }
    }
    if tool_source == "system"
        || (tool_source == "toolchain" && toolchain_provider == Some("system"))
    {
        for key in [
            "VCPKG_ROOT",
            "VCPKG_DOWNLOADS",
            "VCPKG_DEFAULT_BINARY_CACHE",
        ] {
            if let Ok(value) = env::var(key) {
                ctx = ctx.with_env(key, value);
            }
        }
    }
    let mut tool_path: Option<PathBuf> = None;
    let mut probed_version: Option<String> = None;
    match tool_source {
        "managed" => {
            let version = binding.tool_version.as_deref().unwrap_or("-");
            match crate::tool::cache_root() {
                Ok(cache) => {
                    let catalog = crate::tool::builtin_catalog();
                    match crate::tool::inspect_managed_tool(
                        &cache,
                        &catalog,
                        &binding.provider,
                        version,
                    ) {
                        Ok(Some((path, verified))) => {
                            tool_path = Some(path);
                            probed_version = verified
                                .get("toolVersion")
                                .and_then(Value::as_str)
                                .map(str::to_string)
                                .or_else(|| Some(version.to_string()));
                        }
                        Ok(None) => hints.push(format!(
                            "run `polyorch tool install {}@{version}` in default mode",
                            binding.provider
                        )),
                        Err(error) => {
                            if error.code() == "POLYORCH_TOOL_VERSION_MISMATCH" {
                                hints.push(format!(
                                    "deps.{dep_id}.tool_version `{version}` is not in the pinned catalog; use a pinned version"
                                ));
                            } else {
                                hints.push(format!(
                                    "managed tool verification failed: {}",
                                    error.diagnostic.message
                                ));
                            }
                        }
                    }
                }
                Err(error) => hints.push(error.diagnostic.message),
            }
        }
        "toolchain" => {
            if let Some(tc) = toolchain_id {
                if let Some(search) = env_tool_search(root, cfg, tc) {
                    tool_path = find_tool_in_dirs(tool_name, &search.dirs);
                    if tool_path.is_none() {
                        hints.push(format!(
                            "add `{tool_name}` to toolchain env binding `{tc}` or install it in that env"
                        ));
                    }
                } else {
                    hints.push(format!(
                        "toolchain env binding `{tc}` cannot provide tools for deps.{dep_id}"
                    ));
                }
            } else {
                hints.push(format!(
                    "deps.{dep_id}.tool = toolchain requires a toolchain env binding"
                ));
            }
        }
        "system" => {
            tool_path = find_on_path(tool_name);
            if tool_path.is_none() {
                hints.push(format!(
                    "install `{tool_name}` on PATH (needed by deps provider `{}` for `{dep_id}`)",
                    binding.provider
                ));
            }
        }
        _ => {}
    }
    if tool_source != "managed" {
        if let Some(path) = &tool_path {
            if !flags.no_subprocess_probes {
                probed_version = tool_version_at(path);
            }
        }
    }
    let tool_version = binding
        .tool_version
        .clone()
        .or_else(|| probed_version.clone())
        .unwrap_or_else(|| "-".to_string());
    let tool = if tool_path.is_some() {
        if tool_source == "managed" {
            format!("{tool_name} {tool_version}")
        } else {
            probed_version
                .clone()
                .unwrap_or_else(|| tool_name.to_string())
        }
    } else {
        "-".to_string()
    };
    let vcpkg_root = if binding.provider == "vcpkg" {
        match &tool_path {
            Some(path) => match polyorch_providers::vcpkg::resolve_vcpkg_root(&ctx, path) {
                Ok(root_dir) => Some(root_dir),
                Err(_) => {
                    hints.push(format!(
                        "set VCPKG_ROOT for deps.{dep_id} to a vcpkg root containing `.vcpkg-root`, or use the managed bundle"
                    ));
                    None
                }
            },
            None => None,
        }
    } else {
        None
    };
    let conan_home = if binding.provider == "conan" {
        let home = if let Some(rel) = &binding.conan_home {
            root.join(rel).join(effective_toolchain)
        } else {
            root.join(".polyorch/conan-home")
                .join(dep_id)
                .join(effective_toolchain)
        };
        if let Ok(meta) = fs::symlink_metadata(&home) {
            if meta.file_type().is_symlink() {
                hints.push(format!(
                    "deps.{dep_id} Conan home must not be a symlink: {}",
                    home.display()
                ));
                None
            } else {
                Some(home)
            }
        } else {
            Some(home)
        }
    } else {
        None
    };
    DepsDoctorProbe {
        tool_path,
        tool,
        tool_version,
        detail: probed_version,
        vcpkg_root,
        conan_home,
    }
}

fn tool_version_at(path: &Path) -> Option<String> {
    let output = std::process::Command::new(path)
        .arg("--version")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = if !output.stdout.is_empty() {
        String::from_utf8_lossy(&output.stdout)
    } else {
        String::from_utf8_lossy(&output.stderr)
    };
    let line = text.lines().find(|line| !line.trim().is_empty())?.trim();
    Some(line.chars().take(160).collect())
}

fn find_tool_in_dirs(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    for dir in dirs {
        let candidate = dir.join(name);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn find_compiler_in_dirs(cxx: bool, dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut matches: Vec<(u8, PathBuf)> = Vec::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !is_executable_file(&path) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let score = if cxx {
                if matches!(name.as_str(), "c++" | "g++" | "clang++") {
                    Some(0)
                } else if name.ends_with("-c++")
                    || name.ends_with("-g++")
                    || name.ends_with("-clang++")
                {
                    Some(1)
                } else {
                    None
                }
            } else if matches!(name.as_str(), "cc" | "gcc" | "clang") {
                Some(0)
            } else if name.ends_with("-cc") || name.ends_with("-gcc") || name.ends_with("-clang") {
                Some(1)
            } else {
                None
            };
            if let Some(score) = score {
                matches.push((score, path));
            }
        }
    }
    matches.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
    matches.into_iter().next().map(|(_, path)| path)
}

fn version_probe_in_env(program: &Path, path_value: &str) -> Option<String> {
    let mut command = std::process::Command::new(program);
    command.arg("--version").env_clear().env("PATH", path_value);
    for key in ["HOME", "TMPDIR"] {
        if let Ok(value) = env::var(key) {
            command.env(key, value);
        }
    }
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = if !output.stdout.is_empty() {
        String::from_utf8_lossy(&output.stdout)
    } else {
        String::from_utf8_lossy(&output.stderr)
    };
    let line = text.lines().find(|line| !line.trim().is_empty())?.trim();
    Some(line.chars().take(160).collect())
}

fn sibling_bundled_pixi() -> Option<PathBuf> {
    polyorch_providers::pixi::bundled_pixi_sibling()
}

fn bundled_pixi_version() -> String {
    tool::builtin_catalog()
        .into_iter()
        .find(|entry| entry.name == "pixi")
        .map(|entry| entry.version)
        .unwrap_or_else(|| "unknown".to_string())
}

fn cmd_query(flags: &Flags) -> i32 {
    if flags.args.is_empty() {
        emit_query_error(flags.json, "", &usage_err("missing command"));
    }
    let cmd = flags.args[0].as_str();
    let arg = flags.args.get(1).cloned();
    let kebab = query_kebab(cmd, arg.as_deref());
    if matches!(cmd, "describe" | "plan" | "explain" | "dependents" | "env") && arg.is_none() {
        emit_query_error(flags.json, &kebab, &usage_err("missing selector/argument"));
    }
    let result = query_data(cmd, arg.as_deref(), flags);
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

fn is_executable_file(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(meta) => {
            meta.is_file() && {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    meta.permissions().mode() & 0o111 != 0
                }
                #[cfg(not(unix))]
                {
                    true
                }
            }
        }
        Err(_) => false,
    }
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    env::var_os("PATH").and_then(|paths| {
        env::split_paths(&paths).find_map(|dir| {
            let candidate = dir.join(name);
            if is_executable_file(&candidate) {
                Some(candidate)
            } else {
                None
            }
        })
    })
}

fn tool_version(name: &str) -> Option<String> {
    let output = std::process::Command::new(name)
        .arg("--version")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = if !output.stdout.is_empty() {
        String::from_utf8_lossy(&output.stdout)
    } else {
        String::from_utf8_lossy(&output.stderr)
    };
    let line = text.lines().find(|line| !line.trim().is_empty())?.trim();
    Some(line.chars().take(160).collect())
}

fn dir_private(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(meta) if meta.is_dir() => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                meta.permissions().mode() & 0o077 == 0
            }
            #[cfg(not(unix))]
            {
                true
            }
        }
        _ => false,
    }
}

fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|meta| meta.is_dir() && !meta.file_type().is_symlink())
        .unwrap_or(false)
}

fn doctor_state_checks(root: &Path) -> Vec<Value> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let mut checks = Vec::new();
    let state = root.join(".polyorch");
    let mut symlink_issues: Vec<String> = Vec::new();
    let mut permission_issues: Vec<String> = Vec::new();
    let mut legacy_entries: Vec<Value> = Vec::new();
    match fs::symlink_metadata(&state) {
        Ok(meta) if meta.file_type().is_symlink() => {
            symlink_issues.push(".polyorch".to_string());
            checks.push(json!({
                "name": "state-usage",
                "status": "error",
                "hint": "`.polyorch` must be a real directory, not a symlink"
            }));
            checks.push(json!({
                "name": "state-legacy",
                "status": "error",
                "detail": {"entries": [], "count": 0},
                "hint": "cannot inspect state through a symlinked `.polyorch`"
            }));
            checks.push(json!({
                "name": "state-tmp-orphans",
                "status": "ok",
                "detail": {"count": 0, "entries": []}
            }));
            checks.push(json!({
                "name": "state-permissions",
                "status": "ok",
                "detail": {"issues": []}
            }));
            checks.push(json!({
                "name": "state-symlinks",
                "status": "error",
                "detail": {"issues": symlink_issues}
            }));
            checks.push(json!({
                "name": "state-activation",
                "status": "ok",
                "detail": {"count": 0, "issues": []}
            }));
            checks.push(json!({
                "name": "state-local",
                "status": "error",
                "hint": "`.polyorch/local-state.json` cannot be read through a symlinked state directory"
            }));
            checks.push(json!({
                "name": "runs-usage",
                "status": "ok",
                "detail": {"count": 0, "totalBytes": 0}
            }));
            return checks;
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            checks.push(json!({
                "name": "state-usage",
                "status": "ok",
                "detail": {"totalBytes": 0, "areas": {}}
            }));
            checks.push(json!({
                "name": "state-legacy",
                "status": "ok",
                "detail": {"entries": [], "count": 0}
            }));
            checks.push(json!({
                "name": "state-tmp-orphans",
                "status": "ok",
                "detail": {"count": 0, "entries": []}
            }));
            checks.push(json!({
                "name": "state-permissions",
                "status": "ok",
                "detail": {"issues": []}
            }));
            checks.push(json!({
                "name": "state-symlinks",
                "status": "ok",
                "detail": {"issues": []}
            }));
            checks.push(json!({
                "name": "state-activation",
                "status": "ok",
                "detail": {"count": 0, "issues": []}
            }));
            checks.push(json!({
                "name": "state-local",
                "status": "ok",
                "detail": {"present": false}
            }));
            checks.push(json!({
                "name": "runs-usage",
                "status": "ok",
                "detail": {"count": 0, "totalBytes": 0}
            }));
            return checks;
        }
        Err(error) => {
            checks.push(json!({
                "name": "state-usage",
                "status": "error",
                "hint": format!("cannot inspect `.polyorch`: {error}")
            }));
            return checks;
        }
    }
    let state_mode = fs::symlink_metadata(&state)
        .map(|m| m.permissions().mode() & 0o777)
        .unwrap_or(0);
    if state_mode != 0o700 {
        permission_issues.push(format!(".polyorch mode {state_mode:04o} (expected 0700)"));
    }
    let owned_dirs = [
        ".polyorch/runs",
        ".polyorch/env-activation",
        ".polyorch/state",
        ".polyorch/state/installs",
        ".polyorch/state/installs/journal",
        ".polyorch/.tmp",
    ];
    for rel in owned_dirs {
        if let Ok(meta) = fs::symlink_metadata(root.join(rel)) {
            if meta.file_type().is_symlink() {
                symlink_issues.push(rel.to_string());
            } else if meta.is_dir() && meta.permissions().mode() & 0o777 != 0o700 {
                permission_issues.push(format!(
                    "{rel} mode {:04o} (expected 0700)",
                    meta.permissions().mode() & 0o777
                ));
            }
        }
    }
    for rel in [".polyorch/local-state.json", ".polyorch/workspace.lock"] {
        if let Ok(meta) = fs::symlink_metadata(root.join(rel)) {
            if meta.file_type().is_symlink() {
                symlink_issues.push(rel.to_string());
            } else if meta.is_file() && meta.permissions().mode() & 0o777 != 0o600 {
                permission_issues.push(format!(
                    "{rel} mode {:04o} (expected 0600)",
                    meta.permissions().mode() & 0o777
                ));
            }
        }
    }
    // State marker and activation cache metadata checks (never follow symlinks).
    let mut activation_issues: Vec<String> = Vec::new();
    let mut activation_count = 0usize;
    let activation_dir = root.join(".polyorch/env-activation");
    if is_real_dir(&activation_dir) {
        if let Ok(entries) = fs::read_dir(&activation_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let rel = format!(
                    ".polyorch/env-activation/{}",
                    entry.file_name().to_string_lossy()
                );
                let file_name = entry.file_name().to_string_lossy().into_owned();
                if file_name.starts_with(".polyorch-write-exact-")
                    || (file_name.starts_with('.') && file_name.contains(".tmp."))
                {
                    continue;
                }
                match fs::symlink_metadata(&path) {
                    Ok(meta) if meta.file_type().is_symlink() => {
                        symlink_issues.push(rel.clone());
                        activation_issues.push(format!("{rel}: symlink"));
                    }
                    Ok(meta) if meta.is_file() => {
                        activation_count += 1;
                        if meta.permissions().mode() & 0o777 != 0o600 {
                            activation_issues.push(format!(
                                "{rel}: mode {:04o}",
                                meta.permissions().mode() & 0o777
                            ));
                        }
                        let euid = unsafe { libc::geteuid() };
                        if meta.uid() != euid {
                            activation_issues.push(format!("{rel}: owner mismatch"));
                        }
                        if meta.len() > 1024 * 1024 {
                            activation_issues.push(format!("{rel}: exceeds 1 MiB limit"));
                        } else if let Ok(bytes) = fs::read(&path) {
                            if serde_json::from_slice::<Value>(&bytes).is_err() {
                                activation_issues.push(format!("{rel}: invalid JSON"));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    // Collect marked root paths from state markers for legacy detection.
    let mut marked_roots: BTreeSet<String> = BTreeSet::new();
    let state_dir = root.join(".polyorch/state");
    fn walk_markers(
        dir: &Path,
        out: &mut BTreeSet<String>,
        symlink_issues: &mut Vec<String>,
        permission_issues: &mut Vec<String>,
    ) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let rel = path
                .strip_prefix(dir.parent().and_then(|p| p.parent()).unwrap_or(dir))
                .unwrap_or(&path);
            match fs::symlink_metadata(&path) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    symlink_issues.push(rel.display().to_string())
                }
                Ok(meta) if meta.is_dir() => {
                    walk_markers(&path, out, symlink_issues, permission_issues)
                }
                Ok(meta) if meta.is_file() => {
                    use std::os::unix::fs::PermissionsExt;
                    if meta.permissions().mode() & 0o777 != 0o600 {
                        permission_issues.push(format!(
                            "{} mode {:04o} (expected 0600)",
                            rel.display(),
                            meta.permissions().mode() & 0o777
                        ));
                    }
                    if let Ok(bytes) = fs::read(&path) {
                        if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
                            if let Some(roots) = value.get("roots").and_then(Value::as_array) {
                                for root_spec in roots {
                                    if let Some(p) = root_spec.get("path").and_then(Value::as_str) {
                                        out.insert(p.to_string());
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if is_real_dir(&state_dir) {
        walk_markers(
            &state_dir,
            &mut marked_roots,
            &mut symlink_issues,
            &mut permission_issues,
        );
    }
    // Legacy/unrecognized state paths: known layout leaves without matching marker roots.
    let mut push_legacy = |path: &Path, area: &str, root: &Path| {
        if fs::symlink_metadata(path)
            .map(|m| m.is_dir())
            .unwrap_or(false)
        {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(path)
                .display()
                .to_string();
            if !marked_roots.contains(&rel) {
                legacy_entries.push(json!({"path": rel, "area": area, "kind": "unrecognized"}));
            }
        }
    };
    for area in [
        ".polyorch/deps",
        ".polyorch/conan-home",
        ".polyorch/envs/conda",
        ".pixi/envs",
    ] {
        let base = root.join(area);
        if !is_real_dir(&base) {
            continue;
        }
        if area == ".polyorch/deps" {
            for provider in fs::read_dir(&base).into_iter().flatten().flatten() {
                for binding in fs::read_dir(provider.path())
                    .into_iter()
                    .flatten()
                    .flatten()
                {
                    for toolchain in fs::read_dir(binding.path()).into_iter().flatten().flatten() {
                        push_legacy(&toolchain.path(), area, root);
                    }
                }
            }
        } else if area == ".polyorch/conan-home" {
            for binding in fs::read_dir(&base).into_iter().flatten().flatten() {
                for toolchain in fs::read_dir(binding.path()).into_iter().flatten().flatten() {
                    push_legacy(&toolchain.path(), area, root);
                }
            }
        } else {
            for environment in fs::read_dir(&base).into_iter().flatten().flatten() {
                push_legacy(&environment.path(), area, root);
            }
        }
    }
    let known = [
        "local-state.json",
        "workspace.lock",
        "runs",
        "env-activation",
        "deps",
        "cache",
        "envs",
        "conan-home",
        "state",
        ".tmp",
        "build",
    ];
    if let Ok(entries) = fs::read_dir(&state) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !known.contains(&name.as_str()) {
                let rel = format!(".polyorch/{name}");
                legacy_entries.push(json!({"path": rel, "area": ".polyorch", "kind": "unknown"}));
            }
        }
    }
    // Usage / runs / tmp / local-state.
    fn dir_size(path: &Path, budget: &mut usize) -> u64 {
        if *budget == 0 {
            return 0;
        }
        *budget -= 1;
        let Ok(meta) = fs::symlink_metadata(path) else {
            return 0;
        };
        if meta.file_type().is_symlink() {
            return 0;
        }
        if meta.is_file() {
            return meta.len();
        }
        if !meta.is_dir() {
            return 0;
        }
        let mut total = 0u64;
        if let Ok(entries) = fs::read_dir(path) {
            for entry in entries.flatten() {
                total = total.saturating_add(dir_size(&entry.path(), budget));
            }
        }
        total
    }
    let mut areas = serde_json::Map::new();
    let mut total = 0u64;
    for area in [
        "deps",
        "cache",
        "envs",
        "conan-home",
        "env-activation",
        "state",
        "runs",
        ".tmp",
        "build",
    ] {
        let mut budget = 20_000usize;
        let size = dir_size(&state.join(area), &mut budget);
        total = total.saturating_add(size);
        areas.insert(area.to_string(), json!(size));
    }
    checks.push(json!({
        "name": "state-usage",
        "status": "ok",
        "detail": {"totalBytes": total, "areas": areas}
    }));
    checks.push(json!({
        "name": "state-legacy",
        "status": if legacy_entries.is_empty() { "ok" } else { "warn" },
        "detail": {"count": legacy_entries.len(), "entries": legacy_entries},
        "hint": if legacy_entries.is_empty() { None } else { Some("legacy/unrecognized paths are reported only; move or rename them manually after stopping active runs") }
    }));
    let mut tmp_entries = Vec::new();
    if let Ok(entries) = fs::read_dir(state.join(".tmp")) {
        for entry in entries.flatten() {
            tmp_entries.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    tmp_entries.sort();
    checks.push(json!({
        "name": "state-tmp-orphans",
        "status": if tmp_entries.is_empty() { "ok" } else { "warn" },
        "detail": {"count": tmp_entries.len(), "entries": tmp_entries}
    }));
    checks.push(json!({
        "name": "state-permissions",
        "status": if permission_issues.is_empty() { "ok" } else { "error" },
        "detail": {"issues": permission_issues}
    }));
    checks.push(json!({
        "name": "state-symlinks",
        "status": if symlink_issues.is_empty() { "ok" } else { "error" },
        "detail": {"issues": symlink_issues}
    }));
    checks.push(json!({
        "name": "state-activation",
        "status": if activation_issues.is_empty() { "ok" } else { "error" },
        "detail": {"count": activation_count, "issues": activation_issues}
    }));
    let local_state_check = if root.join(".polyorch/local-state.json").exists() {
        match polyorch_core::local_state::load(root, "POLYORCH_INTERNAL_IO_ERROR") {
            Ok(Some(map)) => json!({
                "name": "state-local",
                "status": "ok",
                "detail": {"present": true, "schemaVersion": map.get("schemaVersion")}
            }),
            Ok(None) => {
                json!({"name": "state-local", "status": "ok", "detail": {"present": false}})
            }
            Err(error) => json!({
                "name": "state-local",
                "status": "error",
                "detail": {"error": error.diagnostic.code, "message": error.diagnostic.message}
            }),
        }
    } else {
        json!({"name": "state-local", "status": "ok", "detail": {"present": false}})
    };
    checks.push(local_state_check);
    let runs_dir = state.join("runs");
    let mut run_count = 0usize;
    let mut oldest: Option<(String, std::time::SystemTime)> = None;
    let mut runs_size = 0u64;
    if is_real_dir(&runs_dir) {
        if let Ok(entries) = fs::read_dir(&runs_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(meta) = fs::symlink_metadata(&path) else {
                    continue;
                };
                if meta.is_dir() && !meta.file_type().is_symlink() {
                    run_count += 1;
                    let mut budget = 20_000usize;
                    runs_size = runs_size.saturating_add(dir_size(&path, &mut budget));
                    if let Ok(modified) = meta.modified() {
                        let name = entry.file_name().to_string_lossy().into_owned();
                        if oldest.as_ref().is_none_or(|(_, t)| modified < *t) {
                            oldest = Some((name, modified));
                        }
                    }
                }
            }
        }
    }
    let now = std::time::SystemTime::now();
    let oldest_age_seconds = oldest
        .as_ref()
        .and_then(|(_, t)| now.duration_since(*t).ok())
        .map(|d| d.as_secs());
    checks.push(json!({
        "name": "runs-usage",
        "status": "ok",
        "detail": {
            "count": run_count,
            "totalBytes": runs_size,
            "oldest": oldest.as_ref().map(|(name, _)| name.clone()),
            "oldestAgeSeconds": oldest_age_seconds
        }
    }));
    for check in &mut checks {
        if check.get("hint").is_some_and(Value::is_null) {
            if let Some(obj) = check.as_object_mut() {
                obj.remove("hint");
            }
        }
    }
    checks
}

fn cmd_init(flags: &Flags) -> i32 {
    let target = flags.args.get(1).cloned().unwrap_or_else(|| ".".into());
    let dir = PathBuf::from(target);
    if let Err(e) = fs::create_dir_all(&dir) {
        eprintln!("polyorch init: {e}");
        return 1;
    }
    let manifest = dir.join("polyorch.toml");
    let gitignore = dir.join(".gitignore");
    if !gitignore.exists() {
        if let Err(e) = fs::write(&gitignore, "/.polyorch/\n") {
            eprintln!("polyorch init: {e}");
            return 1;
        }
    }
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

fn cmd_clean_staging_root(flags: &Flags) -> i32 {
    let result = (|| -> Result<Value, PolyError> {
        let (root, _manifest, config) = load_config(flags)?;
        if flags.locked || flags.frozen {
            return Err(PolyError::validation(
                Diagnostic::error(
                    "POLYORCH_USAGE_STAGING_CLEAN_REFUSED",
                    "staging cleanup is refused under --locked/--frozen",
                )
                .with_help("Run cleanup without --locked/--frozen after reviewing `--dry-run`."),
            ));
        }
        let plan = staging_cleanup::plan(&root, &config)?;
        if plan.legacy.is_empty() {
            return Ok(json!({
                "dryRun": flags.dry_run,
                "deleted": [],
                "wouldDelete": [],
                "kept": plan.kept,
            }));
        }
        if flags.dry_run {
            return Ok(json!({
                "dryRun": true,
                "deleted": [],
                "wouldDelete": plan.legacy,
                "kept": plan.kept,
            }));
        }
        if !flags.clear_stale_dist {
            use std::io::IsTerminal;
            let ci = std::env::var("CI")
                .map(|value| !value.is_empty())
                .unwrap_or(false);
            let interactive = !flags.json
                && !ci
                && std::io::stdin().is_terminal()
                && std::io::stdout().is_terminal();
            if !interactive {
                return Err(PolyError::validation(
                    Diagnostic::error(
                        "POLYORCH_USAGE_STAGING_CLEAN_CONFIRMATION_REQUIRED",
                        format!(
                            "staging cleanup requires confirmation; legacy entries: {}",
                            plan.legacy.join(", ")
                        ),
                    )
                    .with_help(
                        "Re-run in an interactive terminal, or pass --clear-stale-dist for non-interactive cleanup, or --dry-run to preview.",
                    )
                    .with_detail(json!({"legacy": plan.legacy, "kept": plan.kept})),
                ));
            }
            let mut stderr = std::io::stderr();
            let _ = writeln!(
                stderr,
                "Legacy staging entries under dist/install/bindings: {}",
                plan.legacy.join(", ")
            );
            let _ = write!(stderr, "Remove these legacy entries? [y/N] ");
            let _ = stderr.flush();
            let mut line = String::new();
            let _ = std::io::stdin().read_line(&mut line);
            let answer = line.trim();
            if !(answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes")) {
                return Err(PolyError::runtime(
                    Diagnostic::error(
                        "POLYORCH_USAGE_STAGING_CLEAN_REFUSED",
                        "staging cleanup was not confirmed; nothing was deleted",
                    )
                    .with_help(
                        "Re-run and answer y/yes, pass --clear-stale-dist, or use --dry-run.",
                    ),
                ));
            }
        }
        let deleted = staging_cleanup::execute(&plan)?;
        Ok(json!({
            "dryRun": false,
            "deleted": deleted,
            "wouldDelete": [],
            "kept": plan.kept,
        }))
    })();
    match result {
        Ok(data) => {
            if flags.json {
                print_query("clean-staging-root", data, &[], true);
            } else {
                let deleted: Vec<String> = data["deleted"]
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                let would: Vec<String> = data["wouldDelete"]
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                if flags.dry_run {
                    println!("would delete legacy staging entries: {}", would.join(", "));
                } else if deleted.is_empty() {
                    println!("no legacy staging entries to clean");
                } else {
                    println!("deleted legacy staging entries: {}", deleted.join(", "));
                }
            }
            0
        }
        Err(error) => emit_query_error(flags.json, "clean-staging-root", &error),
    }
}

fn cmd_tool(flags: &Flags) -> i32 {
    let action = flags.args.get(1).map(String::as_str).unwrap_or("");
    let spec = flags.args.get(2).cloned();
    let mode = match (flags.locked, flags.frozen) {
        (_, true) => tool::ToolMode::Frozen,
        (true, false) => tool::ToolMode::Locked,
        _ => tool::ToolMode::Default,
    };
    let catalog = tool::builtin_catalog();
    let result: Result<Value, PolyError> = (|| {
        let cache = tool::cache_root()?;
        match action {
            "list" => {
                if spec.is_some() {
                    return Err(usage_err("tool list takes no operand"));
                }
                tool::list_tools(&cache, &catalog)
            }
            "install" => {
                let spec =
                    spec.ok_or_else(|| usage_err("tool install requires <name>@<version>"))?;
                if flags.args.len() > 3 {
                    return Err(usage_err("tool install takes exactly one <name>@<version>"));
                }
                let mirror = env::var(concat!("POLYORCH_", "TOOL_MIRROR")).ok();
                let options = tool::InstallOptions {
                    mode,
                    mirror: mirror.as_deref(),
                };
                tool::install_tool(&cache, &catalog, &spec, &options)
            }
            "verify" => {
                if flags.args.len() > 3 {
                    return Err(usage_err("tool verify takes at most one <name>@<version>"));
                }
                tool::verify_tools(&cache, &catalog, spec.as_deref())
            }
            "remove" => {
                let spec =
                    spec.ok_or_else(|| usage_err("tool remove requires <name>@<version>"))?;
                if flags.args.len() > 3 {
                    return Err(usage_err("tool remove takes exactly one <name>@<version>"));
                }
                tool::remove_tool(&cache, &catalog, &spec, mode)
            }
            other => Err(usage_err(format!("unknown tool subcommand `{other}`"))),
        }
    })();
    match result {
        Ok(data) => {
            print_query("tool", data, &[], flags.json);
            0
        }
        Err(e) => emit_query_error(flags.json, "tool", &e),
    }
}

fn cmd_migrate(flags: &Flags) -> i32 {
    let mut from: Option<u32> = None;
    let mut to: Option<u32> = None;
    let mut i = 1;
    while i < flags.args.len() {
        match flags.args[i].as_str() {
            "--from" => {
                let value = flags.args.get(i + 1).cloned().unwrap_or_default();
                match value.parse::<u32>() {
                    Ok(v) => from = Some(v),
                    Err(_) => emit_query_error(
                        flags.json,
                        "migrate",
                        &usage_err("--from requires a non-negative integer schema version"),
                    ),
                }
                i += 2;
            }
            "--to" => {
                let value = flags.args.get(i + 1).cloned().unwrap_or_default();
                match value.parse::<u32>() {
                    Ok(v) => to = Some(v),
                    Err(_) => emit_query_error(
                        flags.json,
                        "migrate",
                        &usage_err("--to requires a non-negative integer schema version"),
                    ),
                }
                i += 2;
            }
            other => emit_query_error(
                flags.json,
                "migrate",
                &usage_err(format!("unexpected migrate argument `{other}`")),
            ),
        }
    }
    let from = from.unwrap_or(migrate::CURRENT_CONFIG_SCHEMA);
    let to = to.unwrap_or(migrate::CURRENT_CONFIG_SCHEMA);
    match migrate::dispatch(from, to) {
        Ok(m) => {
            let data = json!({"migration": m.id, "from": m.from, "to": m.to});
            print_query("migrate", data, &[], flags.json);
            0
        }
        Err(e) => {
            if flags.json {
                emit_query_error(true, "migrate", &e);
            } else {
                eprintln!("polyorch: {}: {}", e.code(), e.diagnostic.message);
            }
            e.exit_code
        }
    }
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
        if argv.len() >= 2 && (argv[1] == "-h" || argv[1] == "--help") {
            let _ = writeln!(io::stderr(), "{}", usage());
            exit(0);
        }
        if argv.iter().any(|a| a == "--json") {
            let err = usage_err("missing command");
            emit_terminal_error(true, "", &err);
        }
        let _ = writeln!(io::stderr(), "{}", usage());
        exit(2);
    }
    if argv[1] == "--version" {
        println!("{}", env!("CARGO_PKG_VERSION"));
        exit(0);
    }
    let argv_tail = &argv[1..];
    let json_requested = argv_tail.iter().any(|a| a == "--json");
    let flags = match parse_flags(argv_tail) {
        Ok(f) => f,
        Err(e) => {
            if json_requested {
                if let Some(command) = query_command_intent(argv_tail) {
                    emit_query_error(true, &command, &e);
                }
            }
            emit_terminal_error(json_requested, "", &e)
        }
    };
    if flags.args.is_empty() {
        let err = usage_err("missing command");
        pre_run_error(&flags, "", &err);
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
    } else if cmd == "mcp" {
        if flags.env.is_some() || flags.toolchain.is_some() {
            if let Err(e) = load_config(&flags) {
                pre_run_error(&flags, "mcp", &e);
            }
        }
        mcp::serve(&flags)
    } else if cmd == "tui" {
        match tui_flags(&flags) {
            Ok(flags) => {
                if let Err(e) = load_config(&flags) {
                    pre_run_error(&flags, "tui", &e);
                }
                tui::serve(&flags)
            }
            Err(e) => pre_run_error(&flags, "tui", &e),
        }
    } else if cmd == "ide" {
        if flags.env.is_some() || flags.toolchain.is_some() {
            if let Err(e) = load_config(&flags) {
                pre_run_error(&flags, "ide", &e);
            }
        }
        ide::serve(&flags)
    } else if cmd == "device" {
        device::cmd_device(&flags)
    } else if cmd == "doctor" && flags.devices {
        device::cmd_doctor_devices(&flags)
    } else if cmd == "tool" {
        cmd_tool(&flags)
    } else if cmd == "migrate" {
        cmd_migrate(&flags)
    } else if cmd == "clean-staging-root" {
        cmd_clean_staging_root(&flags)
    } else if cmd == "env" && flags.args.get(1).map(String::as_str) == Some("install") {
        run::cmd_env_install(&flags)
    } else if cmd == "deps" {
        if flags.args.get(1).map(String::as_str) == Some("install") {
            run::cmd_deps_install(&flags)
        } else {
            let e = usage_err("unknown deps subcommand (expected `install`)");
            pre_run_error(&flags, "deps", &e)
        }
    } else if query_cmds {
        if cmd == "fs"
            && !matches!(flags.args.get(1).map(String::as_str), Some("copy" | "link"))
            && flags.args.get(1).map(String::as_str) != Some("show")
        {
            let _ = load_config(&flags).map(|_| ());
        }
        if flags.args.get(1).map(String::as_str) == Some("install") {
            run::cmd_env_install(&flags)
        } else {
            cmd_query(&flags)
        }
    } else {
        let exec_cmds = [
            "configure",
            "build",
            "test",
            "pack",
            "run",
            "clean",
            "install",
            "deploy",
        ];
        if !exec_cmds.contains(&cmd) {
            let e = usage_err(format!("unknown command {cmd}"));
            pre_run_error(&flags, cmd, &e);
        }
        if !flags.run_args.is_empty() && cmd != "run" {
            let e = usage_err("`--` arguments are only supported for `run`");
            pre_run_error(&flags, cmd, &e);
        }
        if cmd == "deploy" && !flags.dry_run && !flags.confirm {
            let e = usage_err("deploy requires explicit --confirm");
            pre_run_error(&flags, cmd, &e);
        }
        if let Some(raw) = flags.args.get(1) {
            let chosen = if raw.contains('#') {
                raw.clone()
            } else if raw.starts_with("bundle:") {
                format!("{raw}#{cmd}")
            } else {
                let id = raw.strip_prefix("target:").unwrap_or(raw);
                format!("target:{id}#{cmd}")
            };
            if let Err(e) = run::validate_clean_command_selector(cmd, raw, &chosen) {
                pre_run_error(&flags, cmd, &e);
            }
        }
        if flags.dry_run {
            let mut f2 = flags.clone();
            let raw = flags.args.get(1).cloned().unwrap_or_default();
            let selector =
                if raw.contains('#') || raw.starts_with("task:") || raw.starts_with("artifact:") {
                    raw
                } else if raw.starts_with("bundle:") {
                    format!("{raw}#{cmd}")
                } else {
                    let id = raw.strip_prefix("target:").unwrap_or(&raw);
                    format!("target:{id}#{cmd}")
                };
            f2.args = vec!["plan".into(), selector];
            cmd_query(&f2)
        } else {
            let sel = flags.args.get(1).cloned();
            if sel.is_none() {
                let e = if matches!(cmd, "pack" | "run" | "install" | "deploy") {
                    usage_err(format!("{cmd} requires a selector"))
                } else {
                    usage_err(format!("{cmd} requires a target selector"))
                };
                pre_run_error(&flags, cmd, &e)
            } else {
                run::execute(&flags, cmd, sel.as_deref(), None)
            }
        }
    };
    exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui_action::TargetCapability;
    use crate::tui_fullscreen::{NodeKey, NodeKind};

    fn temp_workspace(tag: &str) -> (PathBuf, Flags) {
        use std::time::{SystemTime, UNIX_EPOCH};
        let dir = std::env::temp_dir().join(format!(
            "polyorch-cli-main-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("build_only.toml"),
            "[build]\ncommand = [\"/bin/true\"]\n",
        )
        .unwrap();
        fs::write(
            dir.join("all_verbs.toml"),
            "[build]\ncommand = [\"/bin/true\"]\n[test]\ncommand = [\"/bin/true\"]\n[pack]\ncommand = [\"/bin/true\"]\n[run]\ncommand = [\"/bin/true\"]\n[clean]\ncommand = [\"/bin/true\"]\n",
        )
        .unwrap();
        fs::write(dir.join("not_toml.toml"), "not valid = [[\n").unwrap();
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"sample\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        fs::write(
            dir.join("polyorch.toml"),
            r#"[workspace]
name = "unit"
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
manifest = "build_only.toml"

[targets.beta]
adapter = "process"
manifest = "all_verbs.toml"

[targets.broken]
adapter = "process"
manifest = "not_toml.toml"

[targets.rs]
adapter = "cargo"
manifest = "Cargo.toml"
"#,
        )
        .unwrap();
        let manifest = dir.join("polyorch.toml");
        (
            dir,
            Flags {
                manifest: Some(manifest.to_string_lossy().into_owned()),
                ..Flags::default()
            },
        )
    }

    #[test]
    fn target_capabilities_batch_maps_mixed_targets_and_reads_config_once() {
        let (dir, flags) = temp_workspace("batch");
        reset_load_config_count();
        let caps = target_capabilities(&flags).expect("capability map");
        assert_eq!(load_config_count(), 1);
        let alpha = NodeKey::new(NodeKind::Target, "alpha");
        let beta = NodeKey::new(NodeKind::Target, "beta");
        let broken = NodeKey::new(NodeKind::Target, "broken");
        let rs = NodeKey::new(NodeKind::Target, "rs");
        assert_eq!(
            caps.get(&alpha),
            Some(&TargetCapability::known(vec!["build".to_string()]))
        );
        assert_eq!(
            caps.get(&beta),
            Some(&TargetCapability::known(vec![
                "build".to_string(),
                "test".to_string(),
                "pack".to_string(),
                "clean".to_string(),
                "run".to_string()
            ]))
        );
        assert_eq!(caps.get(&broken), Some(&TargetCapability::Unknown));
        assert_eq!(
            caps.get(&rs),
            Some(&TargetCapability::known(vec![
                "build".to_string(),
                "test".to_string(),
                "pack".to_string(),
                "clean".to_string(),
                "run".to_string()
            ]))
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn target_capabilities_report_install_prefix_requirement() {
        let (dir, mut flags) = temp_workspace("install-prefix-cap");
        fs::write(
            dir.join("presets.json"),
            "{\"version\":3,\"configurePresets\":[{\"name\":\"release\",\"generator\":\"Ninja\",\"binaryDir\":\"build\"}]}",
        )
        .unwrap();
        let config = r#"[workspace]
name = "unit-prefix"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "system"

[exec.host]
provider = "host"

[targets.cpp]
adapter = "cmake"
manifest = "presets.json"
preset = "release"
"#;
        fs::write(dir.join("polyorch.toml"), config).unwrap();
        let alpha = NodeKey::new(NodeKind::Target, "cpp");
        let caps = target_capabilities(&flags).expect("capability map");
        match caps.get(&alpha) {
            Some(TargetCapability::Known { verbs, disabled }) => {
                assert!(!verbs.iter().any(|verb| verb == "install"), "{verbs:?}");
                assert_eq!(
                    disabled.get("install").map(String::as_str),
                    Some(crate::tui_action::INSTALL_PREFIX_REQUIRED_REASON)
                );
            }
            other => panic!("unexpected capability: {other:?}"),
        }
        flags.prefix = Some("dist/install".into());
        let caps = target_capabilities(&flags).expect("prefix capability map");
        match caps.get(&alpha) {
            Some(TargetCapability::Known { verbs, disabled }) => {
                assert!(verbs.iter().any(|verb| verb == "install"), "{verbs:?}");
                assert!(disabled.is_empty(), "{disabled:?}");
            }
            other => panic!("unexpected capability: {other:?}"),
        }
        flags.prefix = None;
        fs::write(
            dir.join("polyorch.toml"),
            format!("{config}\n[targets.cpp.actions.install]\nprefix = \"dist/config-install\"\n"),
        )
        .unwrap();
        let caps = target_capabilities(&flags).expect("binding capability map");
        match caps.get(&alpha) {
            Some(TargetCapability::Known { verbs, disabled }) => {
                assert!(verbs.iter().any(|verb| verb == "install"), "{verbs:?}");
                assert!(disabled.is_empty(), "{disabled:?}");
            }
            other => panic!("unexpected capability: {other:?}"),
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
