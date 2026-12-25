//! Execution, task execution, events, provenance, release guard, and env install.

use crate::exporters::{write_run_exports, TaskRecord};
use crate::lockfile::{
    apply_lock_identity, build_plan_with_native_deps, config_err, core_platform_prerequisites,
    expected_lock, make_adapter, make_container_runner, process_dependencies_selected,
    process_exec_providers, process_providers, provider_status, provider_to_poly,
    resolve_dev_override, validate_platform, DevOverrideInfo, ProviderRunResult,
};
use crate::util::{chunk_text, normalize_output_path, now_rfc3339, sanitize_id_path};
use crate::{diagnostic_json, lock_mode, pre_run_error, usage_err, Flags};
use polyorch_adapters::RunContext as AdapterContext;
use polyorch_config::{Config, ExecBinding, Task, TaskKind};
use polyorch_core::diag::{Diagnostic, PolyError, Severity};
use polyorch_core::digest::{
    canonical_tree_digest, digest_bytes, digest_file, digest_paths, input_digest,
};
use polyorch_core::fs::{CopyOptions, FsRoot, LinkMode, LinkOptions};
use polyorch_core::platform::{host_platform_id, HostPlatform, PlatformPrereqs};
use polyorch_core::provenance::{self, Origin, ProvenanceBuilder, RunMode, RunStatus};
use polyorch_core::redact::SecretRedactor;
use polyorch_core::release::{ReleaseGuard, StatusKind};
use polyorch_core::scheduler::{run_command, RunCommandSpec, WorkspaceLock};
use polyorch_lock::model::Lockfile;
use polyorch_lock::{check_mode, Mode as LockMode};
use polyorch_providers::ProviderLogSink;
use polyorch_script::{EngineOptions, ScriptTaskSpec};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

static CANCEL_REQUESTED: AtomicBool = AtomicBool::new(false);
static TASK_CANCEL: LazyLock<Arc<AtomicBool>> = LazyLock::new(|| Arc::new(AtomicBool::new(false)));
static SIGNAL_INSTALLED: AtomicBool = AtomicBool::new(false);

pub(crate) fn install_signal_handlers() {
    #[cfg(unix)]
    {
        if SIGNAL_INSTALLED.swap(true, Ordering::SeqCst) {
            return;
        }
        type Handler = extern "C" fn(i32);
        extern "C" {
            fn signal(sig: i32, handler: Handler) -> Handler;
        }
        extern "C" fn on_signal(_sig: i32) {
            CANCEL_REQUESTED.store(true, Ordering::SeqCst);
            TASK_CANCEL.store(true, Ordering::SeqCst);
        }
        unsafe {
            signal(2, on_signal);
            signal(15, on_signal);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TaskStatus {
    Success,
    Failed,
    Skipped,
    Cancelled,
    TimedOut,
}

impl TaskStatus {
    fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Success => "success",
            TaskStatus::Failed => "failed",
            TaskStatus::Skipped => "skipped",
            TaskStatus::Cancelled => "cancelled",
            TaskStatus::TimedOut => "timed_out",
        }
    }
}

#[derive(Clone)]
struct EventSink {
    inner: Arc<Mutex<EventSinkState>>,
}

struct EventSinkState {
    json: bool,
    seq: u64,
    events: Vec<Value>,
}

impl EventSink {
    fn new(json: bool) -> Self {
        Self {
            inner: Arc::new(Mutex::new(EventSinkState {
                json,
                seq: 1,
                events: Vec::new(),
            })),
        }
    }

    fn emit(&self, typ: &str, mut fields: Map<String, Value>) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut map = Map::new();
        map.insert("schemaVersion".into(), json!(1));
        map.insert("seq".into(), json!(inner.seq));
        map.insert("type".into(), json!(typ));
        map.insert("timestamp".into(), json!(now_rfc3339()));
        map.append(&mut fields);
        let value = Value::Object(map);
        if inner.json {
            println!("{}", serde_json::to_string(&value).unwrap());
        }
        inner.events.push(value);
        inner.seq += 1;
    }

    fn run_started(
        &self,
        command: &str,
        mode: LockMode,
        platform: &str,
        run_id: &str,
        digest: &str,
        env_bindings: &[String],
    ) {
        let mut fields = Map::new();
        fields.insert("command".into(), json!(command));
        fields.insert("mode".into(), json!(lock_mode_str(mode)));
        fields.insert("platform".into(), json!(platform));
        fields.insert("runId".into(), json!(run_id));
        fields.insert("planDigest".into(), json!(digest));
        fields.insert("envBindings".into(), json!(env_bindings));
        self.emit("runStarted", fields);
    }

    fn task_started(&self, task_id: &str, kind: &str, ref_: &str, verb: Option<&str>) {
        let mut fields = Map::new();
        fields.insert("taskId".into(), json!(task_id));
        fields.insert("kind".into(), json!(kind));
        fields.insert("ref".into(), json!(ref_));
        if let Some(verb) = verb {
            fields.insert("verb".into(), json!(verb));
        }
        self.emit("taskStarted", fields);
    }

    fn task_log(&self, task_id: &str, stream: &str, text: &str) {
        let mut fields = Map::new();
        fields.insert("taskId".into(), json!(task_id));
        fields.insert("stream".into(), json!(stream));
        fields.insert("text".into(), json!(text));
        self.emit("taskLog", fields);
    }

    fn task_diagnostic(&self, task_id: &str, diagnostic: &Diagnostic) {
        let mut fields = Map::new();
        fields.insert("taskId".into(), json!(task_id));
        fields.insert("diagnostic".into(), diagnostic_json(diagnostic));
        self.emit("taskDiagnostic", fields);
    }

    fn task_artifact(&self, task_id: &str, artifact: &Value) {
        let mut fields = Map::new();
        fields.insert("taskId".into(), json!(task_id));
        fields.insert("artifact".into(), artifact.clone());
        self.emit("taskArtifact", fields);
    }

    #[allow(clippy::too_many_arguments)]
    fn task_finished(
        &self,
        task_id: &str,
        status: TaskStatus,
        exit_code: i32,
        duration_ms: u64,
        log_paths: &[String],
        artifact_ids: &[String],
    ) {
        let mut fields = Map::new();
        fields.insert("taskId".into(), json!(task_id));
        fields.insert("status".into(), json!(status.as_str()));
        fields.insert("exitCode".into(), json!(exit_code));
        fields.insert("durationMs".into(), json!(duration_ms));
        if !log_paths.is_empty() {
            fields.insert("logPaths".into(), json!(log_paths));
        }
        if !artifact_ids.is_empty() {
            fields.insert("artifactIds".into(), json!(artifact_ids));
        }
        self.emit("taskFinished", fields);
    }

    #[allow(clippy::too_many_arguments)]
    fn run_finished(
        &self,
        status: RunStatus,
        exit_code: i32,
        counts: Value,
        diagnostics: &[Diagnostic],
        run_id: &str,
    ) {
        let mut fields = Map::new();
        fields.insert("status".into(), json!(status.as_str()));
        fields.insert("exitCode".into(), json!(exit_code));
        fields.insert("counts".into(), counts);
        fields.insert(
            "diagnostics".into(),
            json!(diagnostics.iter().map(diagnostic_json).collect::<Vec<_>>()),
        );
        fields.insert("runDir".into(), json!(format!(".polyorch/runs/{run_id}")));
        fields.insert(
            "provenancePath".into(),
            json!(format!(".polyorch/runs/{run_id}/provenance.json")),
        );
        self.emit("runFinished", fields);
    }

    fn write_events(&self, run_dir: &Path) {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let text = inner
            .events
            .iter()
            .map(|e| serde_json::to_string(e).unwrap_or_else(|_| "{}".into()))
            .collect::<Vec<_>>()
            .join("\n");
        let _ = provenance::write_private_file(
            &run_dir.join("events.ndjson"),
            format!("{text}\n").as_bytes(),
        );
    }
}

fn lock_mode_str(mode: LockMode) -> &'static str {
    match mode {
        LockMode::Default => "default",
        LockMode::Locked => "locked",
        LockMode::Frozen => "frozen",
    }
}

fn run_mode(mode: LockMode) -> RunMode {
    match mode {
        LockMode::Default => RunMode::Default,
        LockMode::Locked => RunMode::Locked,
        LockMode::Frozen => RunMode::Frozen,
    }
}

#[derive(Clone, Debug)]
struct ArtifactInfo {
    id: String,
    kind: String,
    locator: Option<String>,
    digest: Option<String>,
    prerequisites: Option<PlatformPrereqs>,
    classification: &'static str,
}

impl ArtifactInfo {
    fn to_json(&self) -> Value {
        let mut obj = Map::new();
        obj.insert("id".into(), json!(self.id));
        obj.insert("kind".into(), json!(self.kind));
        obj.insert("classification".into(), json!(self.classification));
        if let Some(locator) = &self.locator {
            obj.insert("locator".into(), json!(locator));
        }
        if let Some(digest) = &self.digest {
            obj.insert("digest".into(), json!(digest));
        }
        if let Some(prerequisites) = &self.prerequisites {
            if let Ok(value) = serde_json::to_value(prerequisites) {
                obj.insert("prerequisites".into(), value);
            }
        }
        Value::Object(obj)
    }
}

/// Derive ELF platform prerequisites for a produced artifact and validate they
/// are satisfied by the current host before recording/importing the artifact.
fn effective_artifact_host(
    root: &Path,
    config: &Config,
    env_id: Option<&str>,
    host: &HostPlatform,
) -> HostPlatform {
    let Some(env_id) = env_id else {
        return host.clone();
    };
    let Some(binding) = config.env.get(env_id) else {
        return host.clone();
    };
    let env_name = binding
        .environment
        .clone()
        .unwrap_or_else(|| "default".to_string());
    let lib_rel = match binding.provider.as_str() {
        "pixi" => format!(".pixi/envs/{env_name}/lib/libstdc++.so.6"),
        "conda" => format!(".polyorch/envs/conda/{env_name}/lib/libstdc++.so.6"),
        _ => return host.clone(),
    };
    let path = root.join(lib_rel);
    if !path.is_file() {
        return host.clone();
    }
    match polyorch_core::elf::host_libstdcxx_versions(&path) {
        Ok((glibcxx, cxxabi)) => {
            let mut effective = host.clone();
            if glibcxx.is_some() {
                effective.glibcxx = glibcxx;
            }
            if cxxabi.is_some() {
                effective.cxxabi = cxxabi;
            }
            effective
        }
        Err(_) => host.clone(),
    }
}

fn inspect_artifact_prerequisites(
    root: &Path,
    locator: &str,
    host: &HostPlatform,
) -> Result<Option<PlatformPrereqs>, PolyError> {
    let path = normalize_output_path(locator);
    if path.is_empty() || path.starts_with('/') || path.split('/').any(|p| p == "..") {
        return Ok(None);
    }
    let abs = root.join(&path);
    let meta = match fs::symlink_metadata(&abs) {
        Ok(meta) => meta,
        Err(_) => return Ok(None),
    };
    if !meta.file_type().is_file() || !polyorch_core::elf::is_elf_file(&abs)? {
        return Ok(None);
    }
    let Some(info) = polyorch_core::elf::inspect_binary(&abs, true)? else {
        return Ok(None);
    };
    let prerequisites = info.to_prereqs();
    prerequisites.inspect_binary(&abs, host, true)?;
    Ok(Some(prerequisites))
}

fn digest_locator(root: &Path, locator: &str) -> Option<String> {
    let path = normalize_output_path(locator);
    if path.is_empty() || path.starts_with('/') || path.split('/').any(|p| p == "..") {
        return None;
    }
    let abs = root.join(&path);
    let meta = fs::symlink_metadata(&abs).ok()?;
    if meta.is_dir() {
        canonical_tree_digest(&abs).ok()
    } else if meta.file_type().is_symlink() {
        digest_paths(root, std::slice::from_ref(&path)).ok()
    } else if meta.is_file() {
        digest_file(&abs).ok()
    } else {
        None
    }
}

fn output_artifacts(root: &Path, owner: &str, outputs: &[String]) -> Vec<ArtifactInfo> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for output in outputs {
        let normalized = normalize_output_path(output);
        if normalized.is_empty() {
            continue;
        }
        let id = format!(
            "artifact:{}/{}",
            sanitize_id_path(owner),
            sanitize_id_path(&normalized)
        );
        if !seen.insert(id.clone()) {
            continue;
        }
        let kind = fs::symlink_metadata(root.join(&normalized))
            .map(|m| if m.is_dir() { "directory" } else { "file" })
            .unwrap_or("file")
            .to_string();
        let digest = digest_locator(root, &normalized);
        out.push(ArtifactInfo {
            id,
            kind,
            locator: Some(normalized),
            digest,
            prerequisites: None,
            classification: "core-computed",
        });
    }
    out
}

fn adapter_artifacts(
    root: &Path,
    target_id: &str,
    artifacts: &[polyorch_adapters::AdapterArtifact],
) -> Vec<ArtifactInfo> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for artifact in artifacts {
        let id = if artifact.id.starts_with("artifact:") {
            artifact.id.clone()
        } else {
            format!(
                "artifact:{}/{}",
                sanitize_id_path(target_id),
                sanitize_id_path(&artifact.id)
            )
        };
        if !seen.insert(id.clone()) {
            continue;
        }
        let kind = sanitize_id_path(&artifact.kind).to_ascii_lowercase();
        let locator = artifact.locator.path.clone();
        let digest = digest_locator(root, &locator);
        out.push(ArtifactInfo {
            id,
            kind: if kind.is_empty() { "file".into() } else { kind },
            locator: Some(locator),
            digest,
            prerequisites: None,
            classification: "core-computed",
        });
    }
    out
}

struct NodeMeta {
    task_id: String,
    kind: String,
    adapter: Option<String>,
    command: Vec<String>,
    cwd: Option<String>,
    script: Option<(String, String)>,
    input_patterns: Vec<String>,
    outputs: Vec<String>,
    secret_names: Vec<String>,
    log_buffer: usize,
}

struct NodeExecResult {
    status: TaskStatus,
    exit_code: i32,
    error: Option<PolyError>,
    diagnostics: Vec<Diagnostic>,
    stdout: String,
    stderr: String,
    artifacts: Vec<ArtifactInfo>,
    meta: NodeMeta,
    redactor: SecretRedactor,
}

impl NodeExecResult {
    fn failed(mut self, status: TaskStatus, error: PolyError) -> Self {
        self.status = status;
        self.exit_code = error.exit_code;
        self.error = Some(error);
        self
    }
}

fn task_meta(root: &Path, node_task: &str, task: &Task) -> NodeMeta {
    let script = task.script.as_ref().and_then(|path| {
        digest_file(&root.join(path))
            .ok()
            .map(|digest| (path.clone(), digest))
    });
    let inputs = if !task.inputs.is_empty() {
        task.inputs.clone()
    } else if matches!(task.kind, TaskKind::Copy | TaskKind::Link) {
        task.from
            .iter()
            .map(|p| p.trim_end_matches('/').to_string())
            .collect()
    } else {
        Vec::new()
    };
    let log_buffer = task
        .limits
        .as_ref()
        .and_then(|l| l.log_buffer.as_deref())
        .map(|s| crate::parse_size(s, 16 * 1024 * 1024))
        .unwrap_or(16 * 1024 * 1024);
    NodeMeta {
        task_id: node_task.to_string(),
        kind: task.kind.as_str().to_string(),
        adapter: task.target.as_ref().and_then(|target| {
            // Resolved lazily by caller when needed; for native tasks this is filled below.
            let _ = target;
            None
        }),
        command: task.command.clone(),
        cwd: task.cwd.clone(),
        script,
        input_patterns: inputs,
        outputs: task.effective_outputs(),
        secret_names: task.secrets.clone(),
        log_buffer,
    }
}

fn adapter_diag_to_core(d: polyorch_adapters::Diagnostic) -> Diagnostic {
    let severity = match d.severity.as_str() {
        "warning" => Severity::Warning,
        "note" => Severity::Note,
        "help" => Severity::Help,
        _ => Severity::Error,
    };
    let mut diag = Diagnostic::new(d.code, severity, d.message);
    if let Some(help) = d.help {
        diag = diag.with_help(help);
    }
    if let Some(target) = d.target {
        diag = diag.with_target(target);
    }
    if let Some(task) = d.task {
        diag = diag.with_task(task);
    }
    if let Some(detail) = d.detail {
        diag = diag.with_detail(detail);
    }
    diag
}

fn verb_from_str(s: &str) -> Result<polyorch_adapters::Verb, PolyError> {
    match s {
        "build" => Ok(polyorch_adapters::Verb::Build),
        "test" => Ok(polyorch_adapters::Verb::Test),
        "pack" => Ok(polyorch_adapters::Verb::Pack),
        "clean" => Ok(polyorch_adapters::Verb::Clean),
        "run" => Ok(polyorch_adapters::Verb::Run),
        other => Err(usage_err(format!("unknown verb {other}"))),
    }
}

#[allow(clippy::too_many_arguments)]
fn execute_target_adapter(
    root: &Path,
    config: &Config,
    adapter_ctx: &AdapterContext,
    provider_results: &[ProviderRunResult],
    dependency_results: &[ProviderRunResult],
    extra_env: &BTreeMap<String, String>,
    env_override: Option<&str>,
    target_id: &str,
    verb: &str,
    meta: NodeMeta,
    redactor: SecretRedactor,
) -> NodeExecResult {
    let target = match config.targets.get(target_id) {
        Some(target) => target,
        None => {
            let error = usage_err(format!("unknown target {target_id}"));
            let result = NodeExecResult {
                status: TaskStatus::Failed,
                exit_code: error.exit_code,
                error: None,
                diagnostics: Vec::new(),
                stdout: String::new(),
                stderr: String::new(),
                artifacts: Vec::new(),
                meta,
                redactor,
            };
            return result.failed(TaskStatus::Failed, error);
        }
    };
    let env_binding = match crate::env_select::resolve_target_env(config, target, env_override) {
        Ok(id) => id,
        Err(error) => {
            let result = NodeExecResult {
                status: TaskStatus::Failed,
                exit_code: error.exit_code,
                error: None,
                diagnostics: Vec::new(),
                stdout: String::new(),
                stderr: String::new(),
                artifacts: Vec::new(),
                meta,
                redactor,
            };
            return result.failed(TaskStatus::Failed, error);
        }
    };
    let mut dep_env = provider_results
        .iter()
        .find(|result| result.id == env_binding)
        .map(|result| result.env_delta.clone())
        .unwrap_or_default();
    if let Ok((_, _, Some(deps_id))) = config.resolve_target_bindings(target) {
        if let Some(result) = dependency_results.iter().find(|r| r.id == deps_id) {
            dep_env.extend(result.env_delta.clone());
        }
    }
    for (key, value) in extra_env {
        dep_env.entry(key.clone()).or_insert_with(|| value.clone());
    }
    let base_ctx = adapter_ctx.clone().with_cancel(TASK_CANCEL.clone());
    let local_ctx = if dep_env.is_empty() {
        None
    } else {
        Some(base_ctx.clone().with_envs(dep_env))
    };
    let adapter_ctx = local_ctx.as_ref().unwrap_or(&base_ctx);
    let adapter = match make_adapter(target_id, config) {
        Ok(a) => a,
        Err(e) => {
            let result = NodeExecResult {
                status: TaskStatus::Failed,
                exit_code: e.exit_code,
                error: None,
                diagnostics: Vec::new(),
                stdout: String::new(),
                stderr: String::new(),
                artifacts: Vec::new(),
                meta,
                redactor,
            };
            return result.failed(TaskStatus::Failed, e);
        }
    };
    let verb_enum = match verb_from_str(verb) {
        Ok(v) => v,
        Err(e) => {
            let result = NodeExecResult {
                status: TaskStatus::Failed,
                exit_code: e.exit_code,
                error: None,
                diagnostics: Vec::new(),
                stdout: String::new(),
                stderr: String::new(),
                artifacts: Vec::new(),
                meta,
                redactor,
            };
            return result.failed(TaskStatus::Failed, e);
        }
    };
    let adapter_name = adapter.adapter().to_string();
    match adapter.run(adapter_ctx, verb_enum) {
        Ok(out) => {
            let artifacts = adapter_artifacts(root, target_id, &out.artifacts);
            let mut stdout = out.stdout;
            let stderr = out.stderr;
            if stdout.is_empty() && stderr.is_empty() && !out.logs.is_empty() {
                stdout = out.logs.clone();
            }
            let mut extra_diags = Vec::new();
            for d in out.diagnostics {
                let diag = adapter_diag_to_core(d);
                if diag.severity != Severity::Error {
                    extra_diags.push(diag);
                }
            }
            let mut meta = meta;
            meta.adapter = Some(adapter_name.clone());
            let mut result = NodeExecResult {
                status: TaskStatus::Success,
                exit_code: 0,
                error: None,
                diagnostics: extra_diags,
                stdout,
                stderr,
                artifacts,
                meta,
                redactor,
            };
            if !out.success {
                let code = match adapter_name.as_str() {
                    "cmake" => "POLYORCH_ADAPTER_CMAKE_BUILD_FAILED",
                    "cargo" => "POLYORCH_ADAPTER_CARGO_BUILD_FAILED",
                    "python" | "node" | "dotnet" | "gradle" | "flutter" | "swiftpm" | "colcon" => {
                        "POLYORCH_ADAPTER_NATIVE_RUN_FAILED"
                    }
                    _ => "POLYORCH_ADAPTER_PROCESS_EXEC_FAILED",
                };
                let diag = Diagnostic::error(code, format!("{} {} failed", target_id, verb))
                    .with_target(target_id.to_string())
                    .with_detail(json!({
                        "stdout": result.redactor.redact(&result.stdout),
                        "stderr": result.redactor.redact(&result.stderr),
                    }));
                let error = PolyError::runtime(diag);
                return result.failed(TaskStatus::Failed, error);
            }
            result.exit_code = out.exit_code.unwrap_or(0);
            result.meta = NodeMeta {
                outputs: out.outputs,
                ..result.meta
            };
            result
        }
        Err(e) => {
            let d = e.diagnostic;
            let mut diag = Diagnostic::error(d.code, d.message).with_target(target_id.to_string());
            if let Some(detail) = d.detail {
                diag = diag.with_detail(detail);
            }
            let error = PolyError::runtime(diag);
            NodeExecResult {
                status: TaskStatus::Failed,
                exit_code: error.exit_code,
                error: Some(error),
                diagnostics: Vec::new(),
                stdout: String::new(),
                stderr: String::new(),
                artifacts: Vec::new(),
                meta,
                redactor,
            }
        }
    }
}

fn missing_env_error(code: &str, message: String) -> PolyError {
    PolyError::validation(Diagnostic::error(code, message))
}

fn build_task_env(
    config: &Config,
    task: &Task,
    provider_results: &[ProviderRunResult],
    dependency_results: &[ProviderRunResult],
    extra_env: &BTreeMap<String, String>,
    env_override: Option<&str>,
) -> Result<(BTreeMap<String, String>, SecretRedactor), PolyError> {
    let env_binding = crate::env_select::resolve_task_env(config, task, env_override)?;
    let (_env_binding_cfg, _exec, deps_binding) =
        config.resolve_task_bindings(task).map_err(config_err)?;
    let mut base = provider_results
        .iter()
        .find(|r| r.id == env_binding)
        .map(|r| r.env_delta.clone())
        .unwrap_or_default();
    if let Some(deps_id) = deps_binding {
        if let Some(result) = dependency_results.iter().find(|r| r.id == deps_id) {
            base.extend(result.env_delta.clone());
        }
    }
    for (key, value) in extra_env {
        base.entry(key.clone()).or_insert_with(|| value.clone());
    }
    for name in &task.pass_env {
        match env::var(name) {
            Ok(value) => {
                base.insert(name.clone(), value);
            }
            Err(_) => {
                return Err(missing_env_error(
                    "POLYORCH_TASK_PASS_ENV_MISSING",
                    format!("pass_env {name} is not set"),
                ))
            }
        }
    }
    let mut secrets = Vec::new();
    for name in &task.secrets {
        match env::var(name) {
            Ok(value) => {
                secrets.push((name.clone(), value.clone()));
                base.insert(name.clone(), value);
            }
            Err(_) => {
                return Err(missing_env_error(
                    "POLYORCH_TASK_SECRET_MISSING",
                    format!("secret {name} is not set"),
                ))
            }
        }
    }
    for (k, v) in &task.env {
        base.insert(k.clone(), v.clone());
    }
    let redactor = SecretRedactor::new(secrets);
    Ok((base, redactor))
}

fn executable_in_path(program: &str, env_map: &BTreeMap<String, String>) -> Option<PathBuf> {
    if program.contains('/') {
        return None;
    }
    let path = env_map.get("PATH").cloned()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for dir in path.split(':') {
            if dir.is_empty() {
                continue;
            }
            let candidate = Path::new(dir).join(program);
            if let Ok(meta) = fs::metadata(&candidate) {
                if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
                    return Some(candidate);
                }
            }
        }
    }
    let _ = (program, path);
    None
}

fn resolve_program(program: &str, env_map: &BTreeMap<String, String>) -> Result<String, PolyError> {
    if program.contains('/') {
        return Ok(program.to_string());
    }
    executable_in_path(program, env_map)
        .map(|found| found.to_string_lossy().into_owned())
        .ok_or_else(|| {
            PolyError::runtime(Diagnostic::error(
                "POLYORCH_TASK_FAILED",
                format!("program `{program}` not found in task PATH"),
            ))
        })
}

fn script_limits(task: &Task) -> EngineOptions {
    let mut limits = EngineOptions::default();
    if let Some(l) = &task.limits {
        if let Some(t) = &l.time {
            limits.time_ms = crate::parse_duration_ms(t, limits.time_ms);
        }
        if let Some(m) = &l.memory {
            limits.memory_limit = crate::parse_size(m, limits.memory_limit);
        }
        if let Some(s) = &l.stack {
            limits.stack_size = crate::parse_size(s, limits.stack_size);
        }
        if let Some(t) = &l.ticks {
            limits.interrupt_ticks = *t;
        }
        if let Some(b) = &l.log_buffer {
            limits.log_buffer_bytes = crate::parse_size(b, limits.log_buffer_bytes);
        }
    }
    if let Some(t) = &task.timeout {
        limits.time_ms = crate::parse_duration_ms(t, limits.time_ms);
    }
    limits
}

#[allow(clippy::too_many_arguments)]
fn execute_script_task(
    root: &Path,
    run_dir: &Path,
    task: &Task,
    id: &str,
    env_map: BTreeMap<String, String>,
    redactor: SecretRedactor,
    meta: NodeMeta,
) -> NodeExecResult {
    let script = match &task.script {
        Some(s) => s.clone(),
        None => {
            let err = usage_err("exec script task missing script");
            return NodeExecResult {
                status: TaskStatus::Failed,
                exit_code: err.exit_code,
                error: Some(err),
                diagnostics: Vec::new(),
                stdout: String::new(),
                stderr: String::new(),
                artifacts: Vec::new(),
                meta,
                redactor,
            };
        }
    };
    let limits = script_limits(task);
    let timeout_ms = limits.time_ms;
    let spec = ScriptTaskSpec {
        id: id.to_string(),
        kind: "exec".into(),
        cwd: task.cwd.clone().unwrap_or_else(|| ".".into()),
        workspace_root: root.to_path_buf(),
        declared_outputs: task.effective_outputs(),
        args: task.args.clone(),
        env: env_map,
        secret_names: task.secrets.clone(),
        script_path: script,
        source: None,
        limits,
        seed: 0,
        fixed_clock: 0,
    };
    let spec_name = format!("script-spec-{}.json", sanitize_id_path(id));
    let spec_path = run_dir.join(&spec_name);
    if let Err(e) = provenance::write_private_json(
        &spec_path,
        &serde_json::to_value(&spec).unwrap_or(Value::Null),
    ) {
        let error = PolyError::runtime(Diagnostic::error(
            "POLYORCH_TASK_SCRIPT_FAILED",
            format!(
                "failed to write script runner spec: {}",
                e.diagnostic.message
            ),
        ));
        return NodeExecResult {
            status: TaskStatus::Failed,
            exit_code: 1,
            error: Some(error),
            diagnostics: Vec::new(),
            stdout: String::new(),
            stderr: String::new(),
            artifacts: Vec::new(),
            meta,
            redactor,
        };
    }
    let exe = match env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            let _ = fs::remove_file(&spec_path);
            let error = PolyError::runtime(Diagnostic::error(
                "POLYORCH_TASK_SCRIPT_FAILED",
                format!("cannot locate current executable: {e}"),
            ));
            return NodeExecResult {
                status: TaskStatus::Failed,
                exit_code: 1,
                error: Some(error),
                diagnostics: Vec::new(),
                stdout: String::new(),
                stderr: String::new(),
                artifacts: Vec::new(),
                meta,
                redactor,
            };
        }
    };
    let spec_path_str = spec_path.to_string_lossy().into_owned();
    let cwd = root.join(task.cwd.as_deref().unwrap_or("."));
    let cmd_spec = RunCommandSpec::new(
        exe.to_string_lossy().into_owned(),
        ["__script-runner".to_string(), spec_path_str.clone()],
    )
    .cwd(cwd)
    .env_clear(true)
    .env("POLYORCH_SCRIPT_RUNNER_SPEC", spec_path_str)
    .timeout(Duration::from_millis(timeout_ms.max(1)))
    .kill_grace(Duration::from_millis(200));
    let started = Instant::now();
    let outcome = run_command(&cmd_spec, Some(&TASK_CANCEL));
    let _ = fs::remove_file(&spec_path);
    match outcome {
        Err(e) => NodeExecResult {
            status: TaskStatus::Failed,
            exit_code: e.exit_code,
            error: Some(e),
            diagnostics: Vec::new(),
            stdout: String::new(),
            stderr: String::new(),
            artifacts: Vec::new(),
            meta,
            redactor,
        },
        Ok(out) => {
            let stderr_raw = String::from_utf8_lossy(&out.stderr).into_owned();
            if out.cancelled {
                let error = PolyError::runtime(
                    Diagnostic::error(
                        "POLYORCH_TASK_CANCELLED",
                        format!("task {id} was cancelled"),
                    )
                    .with_task(id.to_string()),
                );
                return NodeExecResult {
                    status: TaskStatus::Cancelled,
                    exit_code: 1,
                    error: Some(error),
                    diagnostics: Vec::new(),
                    stdout: String::new(),
                    stderr: stderr_raw,
                    artifacts: Vec::new(),
                    meta,
                    redactor,
                };
            }
            if out.timed_out {
                let error = PolyError::runtime(
                    Diagnostic::error("POLYORCH_TASK_TIMEOUT", format!("task {id} timed out"))
                        .with_task(id.to_string()),
                );
                return NodeExecResult {
                    status: TaskStatus::TimedOut,
                    exit_code: 1,
                    error: Some(error),
                    diagnostics: Vec::new(),
                    stdout: String::new(),
                    stderr: stderr_raw,
                    artifacts: Vec::new(),
                    meta,
                    redactor,
                };
            }
            let stdout_text = String::from_utf8_lossy(&out.stdout).into_owned();
            let parsed: Option<Value> = serde_json::from_str(stdout_text.trim()).ok();
            let runner_exit = out.exit_code.unwrap_or(1);
            let (logs_text, json_exit, code, message, stack) = match &parsed {
                Some(value) => {
                    let logs = value
                        .get("logs")
                        .and_then(Value::as_array)
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect::<Vec<_>>()
                                .join("\n")
                        })
                        .unwrap_or_default();
                    let json_exit = value
                        .get("exitCode")
                        .and_then(Value::as_i64)
                        .unwrap_or(runner_exit as i64) as i32;
                    let code = value
                        .get("code")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let message = value
                        .get("message")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let stack = value
                        .get("stack")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    (logs, json_exit, code, message, stack)
                }
                None => (String::new(), runner_exit, None, None, None),
            };
            let logs_redacted = redactor.redact(&logs_text);
            let stderr_redacted = redactor.redact(&stderr_raw);
            if runner_exit == 0 && json_exit == 0 {
                return NodeExecResult {
                    status: TaskStatus::Success,
                    exit_code: 0,
                    error: None,
                    diagnostics: Vec::new(),
                    stdout: logs_redacted,
                    stderr: stderr_redacted,
                    artifacts: Vec::new(),
                    meta,
                    redactor,
                };
            }
            let raw_code = code.unwrap_or_else(|| "POLYORCH_TASK_SCRIPT_FAILED".into());
            let message = message.unwrap_or_else(|| "script task failed".into());
            let elapsed_expired = task.timeout.is_some()
                && started.elapsed() >= Duration::from_millis(timeout_ms.max(1));
            let timed_out = raw_code == "POLYORCH_TASK_SCRIPT_LIMIT_EXCEEDED"
                && (message.to_ascii_lowercase().contains("interrupt")
                    || message.to_ascii_lowercase().contains("time")
                    || elapsed_expired);
            if raw_code == "POLYORCH_TASK_CANCELLED" {
                let error = PolyError::runtime(
                    Diagnostic::error("POLYORCH_TASK_CANCELLED", redactor.redact(&message))
                        .with_task(id.to_string()),
                );
                return NodeExecResult {
                    status: TaskStatus::Cancelled,
                    exit_code: 1,
                    error: Some(error),
                    diagnostics: Vec::new(),
                    stdout: logs_redacted,
                    stderr: stderr_redacted,
                    artifacts: Vec::new(),
                    meta,
                    redactor,
                };
            }
            if timed_out {
                let error = PolyError::runtime(
                    Diagnostic::error("POLYORCH_TASK_TIMEOUT", format!("task {id} timed out"))
                        .with_task(id.to_string())
                        .with_detail(json!({"message": redactor.redact(&message)})),
                );
                return NodeExecResult {
                    status: TaskStatus::TimedOut,
                    exit_code: 1,
                    error: Some(error),
                    diagnostics: Vec::new(),
                    stdout: logs_redacted,
                    stderr: stderr_redacted,
                    artifacts: Vec::new(),
                    meta,
                    redactor,
                };
            }
            let code = if raw_code.starts_with("POLYORCH_") {
                raw_code
            } else {
                "POLYORCH_TASK_SCRIPT_FAILED".into()
            };
            let mut diag =
                Diagnostic::error(code, redactor.redact(&message)).with_task(id.to_string());
            if let Some(stack) = stack {
                diag = diag.with_detail(json!({"stack": redactor.redact(&stack)}));
            }
            let error = PolyError::runtime(diag);
            NodeExecResult {
                status: TaskStatus::Failed,
                exit_code: 1,
                error: Some(error),
                diagnostics: Vec::new(),
                stdout: logs_redacted,
                stderr: stderr_redacted,
                artifacts: Vec::new(),
                meta,
                redactor,
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn execute_command_task(
    root: &Path,
    task: &Task,
    id: &str,
    env_map: BTreeMap<String, String>,
    redactor: SecretRedactor,
    meta: NodeMeta,
    exec_binding: Option<&ExecBinding>,
    mode: LockMode,
    platform: &str,
) -> NodeExecResult {
    if task.command.is_empty() {
        let err = usage_err("exec task missing command");
        return NodeExecResult {
            status: TaskStatus::Failed,
            exit_code: err.exit_code,
            error: Some(err),
            diagnostics: Vec::new(),
            stdout: String::new(),
            stderr: String::new(),
            artifacts: Vec::new(),
            meta,
            redactor,
        };
    }
    let (program, args) = if let Some(binding) =
        exec_binding.filter(|binding| binding.provider != "host")
    {
        let provider = match make_container_runner(binding) {
            Ok(provider) => provider,
            Err(e) => {
                return NodeExecResult {
                    status: TaskStatus::Failed,
                    exit_code: e.exit_code,
                    error: Some(e),
                    diagnostics: Vec::new(),
                    stdout: String::new(),
                    stderr: String::new(),
                    artifacts: Vec::new(),
                    meta,
                    redactor,
                };
            }
        };
        let mut pctx = polyorch_providers::RunContext::new(
            root,
            platform,
            crate::lockfile::provider_mode(mode),
        );
        for key in ["PATH", "HOME", "TMPDIR", "TMP"] {
            if let Ok(value) = std::env::var(key) {
                pctx.env.insert(key.to_string(), value);
            }
        }
        let request = polyorch_providers::ExecRequest {
            command: task.command.clone(),
            cwd_rel: task.cwd.clone().unwrap_or_else(|| ".".to_string()),
            env: env_map.clone(),
        };
        match polyorch_providers::ExecutionProvider::run_invocation(&provider, &pctx, &request) {
            Ok(invocation) => (invocation.program, invocation.args),
            Err(e) => {
                let poly = provider_to_poly(e);
                return NodeExecResult {
                    status: TaskStatus::Failed,
                    exit_code: poly.exit_code,
                    error: Some(poly),
                    diagnostics: Vec::new(),
                    stdout: String::new(),
                    stderr: String::new(),
                    artifacts: Vec::new(),
                    meta,
                    redactor,
                };
            }
        }
    } else {
        let program = match resolve_program(&task.command[0], &env_map) {
            Ok(p) => p,
            Err(e) => {
                return NodeExecResult {
                    status: TaskStatus::Failed,
                    exit_code: e.exit_code,
                    error: Some(e),
                    diagnostics: Vec::new(),
                    stdout: String::new(),
                    stderr: String::new(),
                    artifacts: Vec::new(),
                    meta,
                    redactor,
                };
            }
        };
        (PathBuf::from(program), task.command[1..].to_vec())
    };
    let mut spec = RunCommandSpec::new(program.to_string_lossy().into_owned(), args)
        .cwd(root.join(task.cwd.as_deref().unwrap_or(".")))
        .env_clear(true)
        .kill_grace(Duration::from_millis(200));
    for (k, v) in &env_map {
        spec = spec.env(k.clone(), v.clone());
    }
    if let Some(t) = &task.timeout {
        let ms = crate::parse_duration_ms(t, 60_000);
        spec = spec.timeout(Duration::from_millis(ms.max(1)));
    }
    match run_command(&spec, Some(&TASK_CANCEL)) {
        Err(e) => NodeExecResult {
            status: TaskStatus::Failed,
            exit_code: e.exit_code,
            error: Some(e),
            diagnostics: Vec::new(),
            stdout: String::new(),
            stderr: String::new(),
            artifacts: Vec::new(),
            meta,
            redactor,
        },
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
            if out.cancelled {
                let error = PolyError::runtime(
                    Diagnostic::error(
                        "POLYORCH_TASK_CANCELLED",
                        format!("task {id} was cancelled"),
                    )
                    .with_task(id.to_string()),
                );
                return NodeExecResult {
                    status: TaskStatus::Cancelled,
                    exit_code: 1,
                    error: Some(error),
                    diagnostics: Vec::new(),
                    stdout,
                    stderr,
                    artifacts: Vec::new(),
                    meta,
                    redactor,
                };
            }
            if out.timed_out {
                let error = PolyError::runtime(
                    Diagnostic::error("POLYORCH_TASK_TIMEOUT", format!("task {id} timed out"))
                        .with_task(id.to_string()),
                );
                return NodeExecResult {
                    status: TaskStatus::TimedOut,
                    exit_code: 1,
                    error: Some(error),
                    diagnostics: Vec::new(),
                    stdout,
                    stderr,
                    artifacts: Vec::new(),
                    meta,
                    redactor,
                };
            }
            if !out.success() {
                let detail = json!({
                    "exitCode": out.exit_code,
                    "stdout": redactor.redact(&stdout),
                    "stderr": redactor.redact(&stderr),
                });
                let error = PolyError::runtime(
                    Diagnostic::error("POLYORCH_TASK_FAILED", format!("task {id} failed"))
                        .with_task(id.to_string())
                        .with_detail(detail),
                );
                return NodeExecResult {
                    status: TaskStatus::Failed,
                    exit_code: 1,
                    error: Some(error),
                    diagnostics: Vec::new(),
                    stdout,
                    stderr,
                    artifacts: Vec::new(),
                    meta,
                    redactor,
                };
            }
            NodeExecResult {
                status: TaskStatus::Success,
                exit_code: 0,
                error: None,
                diagnostics: Vec::new(),
                stdout,
                stderr,
                artifacts: Vec::new(),
                meta,
                redactor,
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn dispatch_plan_node(
    root: &Path,
    run_dir: &Path,
    config: &Config,
    adapter_ctx: &AdapterContext,
    dependency_results: &[ProviderRunResult],
    extra_env: &BTreeMap<String, String>,
    provider_results: &[ProviderRunResult],
    env_override: Option<&str>,
    mode: LockMode,
    platform: &str,
    node: &polyorch_core::graph::PlanNode,
    explicit_verb: Option<&str>,
) -> NodeExecResult {
    let task_id = node
        .task
        .clone()
        .or_else(|| node.target.clone())
        .unwrap_or_else(|| node.id.clone());
    if node.id.starts_with("target:") {
        let target_id = node.target.clone().unwrap_or_default();
        let verb = node
            .verb
            .clone()
            .unwrap_or_else(|| explicit_verb.unwrap_or("build").to_string());
        let meta = NodeMeta {
            task_id: task_id.clone(),
            kind: "native".into(),
            adapter: None,
            command: Vec::new(),
            cwd: None,
            script: None,
            input_patterns: Vec::new(),
            outputs: Vec::new(),
            secret_names: Vec::new(),
            log_buffer: 16 * 1024 * 1024,
        };
        execute_target_adapter(
            root,
            config,
            adapter_ctx,
            provider_results,
            dependency_results,
            extra_env,
            env_override,
            &target_id,
            &verb,
            meta,
            SecretRedactor::default(),
        )
    } else if let Some(tid) = &node.task {
        let Some(task) = config.tasks.get(tid) else {
            let error = usage_err(format!("unknown task {tid}"));
            let mut result = parallel_skipped_result(node, "unknown task".into());
            result.status = TaskStatus::Failed;
            result.exit_code = error.exit_code;
            result.error = Some(error);
            return result;
        };
        execute_task_node(
            root,
            run_dir,
            config,
            tid,
            task,
            provider_results,
            dependency_results,
            extra_env,
            env_override,
            mode,
            platform,
        )
    } else {
        NodeExecResult {
            status: TaskStatus::Success,
            exit_code: 0,
            error: None,
            diagnostics: Vec::new(),
            stdout: String::new(),
            stderr: String::new(),
            artifacts: Vec::new(),
            meta: NodeMeta {
                task_id: task_id.clone(),
                kind: node.kind.clone(),
                adapter: None,
                command: Vec::new(),
                cwd: None,
                script: None,
                input_patterns: Vec::new(),
                outputs: Vec::new(),
                secret_names: Vec::new(),
                log_buffer: 16 * 1024 * 1024,
            },
            redactor: SecretRedactor::default(),
        }
    }
}

fn parallel_skipped_result(
    node: &polyorch_core::graph::PlanNode,
    reason: String,
) -> NodeExecResult {
    let task_id = node
        .task
        .clone()
        .or_else(|| node.target.clone())
        .unwrap_or_else(|| node.id.clone());
    let mut diag = Diagnostic::warning(
        "POLYORCH_TASK_SKIPPED",
        format!("{} skipped: {reason}", node.id),
    )
    .with_task(task_id.clone());
    if let Some(target) = &node.target {
        diag = diag.with_target(target.clone());
    }
    NodeExecResult {
        status: TaskStatus::Skipped,
        exit_code: 0,
        error: None,
        diagnostics: vec![diag],
        stdout: String::new(),
        stderr: String::new(),
        artifacts: Vec::new(),
        meta: NodeMeta {
            task_id,
            kind: node.kind.clone(),
            adapter: None,
            command: Vec::new(),
            cwd: None,
            script: None,
            input_patterns: Vec::new(),
            outputs: Vec::new(),
            secret_names: Vec::new(),
            log_buffer: 16 * 1024 * 1024,
        },
        redactor: SecretRedactor::default(),
    }
}

#[allow(clippy::too_many_arguments)]
fn execute_plan_parallel(
    root: &Path,
    run_dir: &Path,
    config: &Config,
    adapter_ctx: &AdapterContext,
    dependency_results: &[ProviderRunResult],
    provider_results: &[ProviderRunResult],
    env_override: Option<String>,
    mode: LockMode,
    platform: &str,
    plan: &polyorch_core::graph::Plan,
    jobs: u32,
    keep_going: bool,
    explicit_verb: Option<String>,
) -> BTreeMap<String, NodeExecResult> {
    use polyorch_core::parallel::{NodeOutcome, ScheduledNode};
    let active: Vec<polyorch_core::graph::PlanNode> = plan
        .nodes
        .iter()
        .filter(|node| !node.skipped)
        .cloned()
        .collect();
    let mut scheduled = Vec::with_capacity(active.len());
    for node in &active {
        let mut spec = ScheduledNode::new(node.id.clone()).dependencies(node.dependencies.clone());
        if node.target.is_some() {
            // Built-in adapters do not yet declare complete output sets: serialize as exclusive.
            spec = spec.exclusive(true).bounded(false);
        } else if let Some(tid) = &node.task {
            if let Some(task) = config.tasks.get(tid) {
                spec = spec
                    .outputs(task.effective_outputs())
                    .exclusive(task.exclusive);
            } else {
                spec = spec.bounded(false);
            }
        } else {
            spec = spec.bounded(false);
        }
        scheduled.push(spec);
    }
    let nodes = Arc::new(active);
    let config = Arc::new(config.clone());
    let root = root.to_path_buf();
    let run_dir = run_dir.to_path_buf();
    let adapter_ctx = adapter_ctx.clone();
    let dependency_results = Arc::new(dependency_results.to_vec());
    let provider_results = Arc::new(provider_results.to_vec());
    let env_override = Arc::new(env_override.clone());
    let platform = platform.to_string();
    let cancel = Arc::new(AtomicBool::new(false));
    let fifo_path = run_dir.join("jobserver.fifo");
    let jobserver =
        polyorch_core::parallel::JobserverServer::create(&fifo_path, jobs as usize).ok();
    let mut extra_env = BTreeMap::new();
    if jobserver.is_some() {
        extra_env.insert(
            "MAKEFLAGS".to_string(),
            format!("--jobserver-auth=fifo:{} -j{}", fifo_path.display(), jobs),
        );
        extra_env.insert("CARGO_BUILD_JOBS".to_string(), jobs.to_string());
        extra_env.insert("CMAKE_BUILD_PARALLEL_LEVEL".to_string(), jobs.to_string());
    }
    let failed_results: Arc<std::sync::Mutex<BTreeMap<String, NodeExecResult>>> =
        Arc::new(std::sync::Mutex::new(BTreeMap::new()));
    let failed_for_worker = Arc::clone(&failed_results);
    let extra_env = Arc::new(extra_env);
    let extra_for_worker = Arc::clone(&extra_env);
    let execute = move |spec: &polyorch_core::parallel::ScheduledNode| -> Result<(NodeExecResult, u64), String> {
        if CANCEL_REQUESTED.load(Ordering::SeqCst) || TASK_CANCEL.load(Ordering::SeqCst) {
            return Err("cancelled".to_string());
        }
        let node = nodes
            .iter()
            .find(|node| node.id == spec.id)
            .expect("scheduled node exists");
        let result = dispatch_plan_node(
            &root,
            &run_dir,
            &config,
            &adapter_ctx,
            &dependency_results,
            &extra_for_worker,
            &provider_results,
            env_override.as_deref(),
            mode,
            &platform,
            node,
            explicit_verb.as_deref(),
        );
        if result.status == TaskStatus::Success {
            Ok::<(NodeExecResult, u64), String>((result, 0))
        } else {
            if !keep_going && result.status != TaskStatus::Cancelled {
                TASK_CANCEL.store(true, Ordering::SeqCst);
            }
            failed_for_worker
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(node.id.clone(), result);
            Err("task failed".to_string())
        }
    };
    let runs = if let Some(server) = &jobserver {
        polyorch_core::parallel::run_parallel_with_jobserver(
            &scheduled,
            jobs,
            keep_going,
            cancel,
            server.path(),
            execute,
        )
    } else {
        polyorch_core::parallel::run_parallel(&scheduled, jobs, keep_going, cancel, execute)
    };
    let mut out = BTreeMap::new();
    for run in runs {
        let result = match run.outcome {
            NodeOutcome::Completed((result, _)) => result,
            NodeOutcome::Failed(reason) => {
                if let Some(result) = failed_results
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&run.id)
                {
                    result
                } else {
                    let node = plan
                        .nodes
                        .iter()
                        .find(|n| n.id == run.id)
                        .expect("node exists");
                    let mut result = parallel_skipped_result(node, reason);
                    result.status = TaskStatus::Failed;
                    result.exit_code = 1;
                    result.error = Some(PolyError::runtime(Diagnostic::error(
                        "POLYORCH_TASK_CANCELLED",
                        "parallel task cancelled",
                    )));
                    result
                }
            }
            NodeOutcome::Skipped(reason) => {
                let node = plan
                    .nodes
                    .iter()
                    .find(|n| n.id == run.id)
                    .expect("node exists");
                parallel_skipped_result(node, reason)
            }
        };
        out.insert(run.id, result);
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn execute_task_node(
    root: &Path,
    run_dir: &Path,
    config: &Config,
    task_id: &str,
    task: &Task,
    provider_results: &[ProviderRunResult],
    dependency_results: &[ProviderRunResult],
    extra_env: &BTreeMap<String, String>,
    env_override: Option<&str>,
    mode: LockMode,
    platform: &str,
) -> NodeExecResult {
    let mut meta = task_meta(root, task_id, task);
    let exec_binding = config
        .resolve_task_bindings(task)
        .ok()
        .and_then(|(_, exec_id, _)| config.exec.get(&exec_id));
    let (env_map, redactor) = match build_task_env(
        config,
        task,
        provider_results,
        dependency_results,
        extra_env,
        env_override,
    ) {
        Ok(v) => v,
        Err(e) => {
            // Still attempt redaction with no secrets for the error itself.
            return NodeExecResult {
                status: TaskStatus::Failed,
                exit_code: e.exit_code,
                error: Some(e),
                diagnostics: Vec::new(),
                stdout: String::new(),
                stderr: String::new(),
                artifacts: Vec::new(),
                meta,
                redactor: SecretRedactor::default(),
            };
        }
    };
    match task.kind {
        TaskKind::Copy => {
            let result = (|| -> Result<(), PolyError> {
                let to = task
                    .to
                    .clone()
                    .ok_or_else(|| usage_err("copy task missing to"))?;
                let fsroot = FsRoot::open(root)?;
                ensure_parent(&fsroot, &to)?;
                let opts = CopyOptions::new(task.from.clone(), to)
                    .replace(task.replace)
                    .exclude(task.exclude.clone());
                fsroot.copy(&opts)
            })();
            match result {
                Ok(()) => NodeExecResult {
                    status: TaskStatus::Success,
                    exit_code: 0,
                    error: None,
                    diagnostics: Vec::new(),
                    stdout: String::new(),
                    stderr: String::new(),
                    artifacts: Vec::new(),
                    meta,
                    redactor,
                },
                Err(e) => NodeExecResult {
                    status: TaskStatus::Failed,
                    exit_code: e.exit_code,
                    error: Some(e),
                    diagnostics: Vec::new(),
                    stdout: String::new(),
                    stderr: String::new(),
                    artifacts: Vec::new(),
                    meta,
                    redactor,
                },
            }
        }
        TaskKind::Link => {
            let result = (|| -> Result<(), PolyError> {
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
                let fsroot = FsRoot::open(root)?;
                ensure_parent(&fsroot, &to)?;
                let opts = LinkOptions::new(mode, from, to).replace(task.replace);
                fsroot.link(&opts)
            })();
            match result {
                Ok(()) => NodeExecResult {
                    status: TaskStatus::Success,
                    exit_code: 0,
                    error: None,
                    diagnostics: Vec::new(),
                    stdout: String::new(),
                    stderr: String::new(),
                    artifacts: Vec::new(),
                    meta,
                    redactor,
                },
                Err(e) => NodeExecResult {
                    status: TaskStatus::Failed,
                    exit_code: e.exit_code,
                    error: Some(e),
                    diagnostics: Vec::new(),
                    stdout: String::new(),
                    stderr: String::new(),
                    artifacts: Vec::new(),
                    meta,
                    redactor,
                },
            }
        }
        TaskKind::Exec => {
            if task.script.is_some() {
                execute_script_task(root, run_dir, task, task_id, env_map, redactor, meta)
            } else {
                execute_command_task(
                    root,
                    task,
                    task_id,
                    env_map,
                    redactor,
                    meta,
                    exec_binding,
                    mode,
                    platform,
                )
            }
        }
        TaskKind::Group => NodeExecResult {
            status: TaskStatus::Success,
            exit_code: 0,
            error: None,
            diagnostics: Vec::new(),
            stdout: String::new(),
            stderr: String::new(),
            artifacts: Vec::new(),
            meta,
            redactor,
        },
        TaskKind::Native => {
            // The native task node depends on target:<target>#<verb>, which the
            // augmented plan executes; this node validates the metadata adapter id.
            if let Some(target) = &task.target {
                if let Some(t) = config.targets.get(target) {
                    meta.adapter = Some(t.adapter.clone());
                }
            }
            NodeExecResult {
                status: TaskStatus::Success,
                exit_code: 0,
                error: None,
                diagnostics: Vec::new(),
                stdout: String::new(),
                stderr: String::new(),
                artifacts: Vec::new(),
                meta,
                redactor,
            }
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

fn build_provenance_task(
    root: &Path,
    meta: &NodeMeta,
    result: &NodeExecResult,
    artifacts: &[ArtifactInfo],
    outputs_digest: Option<String>,
) -> Value {
    let mut core_fields: Vec<String> = Vec::new();
    let mut obj = Map::new();
    obj.insert("taskId".into(), json!(meta.task_id));
    obj.insert("kind".into(), json!(meta.kind));
    if let Some(adapter) = &meta.adapter {
        if adapter
            .chars()
            .next()
            .map(|c| c.is_ascii_lowercase())
            .unwrap_or(false)
        {
            obj.insert("adapter".into(), json!(adapter));
        }
    }
    if !meta.command.is_empty() {
        obj.insert("command".into(), json!(meta.command));
    }
    if let Some(cwd) = &meta.cwd {
        obj.insert("cwd".into(), json!(cwd));
    }
    if let Some((path, digest)) = &meta.script {
        obj.insert("script".into(), json!({"path": path, "digest": digest}));
    }
    if !meta.input_patterns.is_empty() {
        if let Ok(digest) = input_digest(root, &meta.input_patterns) {
            obj.insert("inputsDigest".into(), json!(digest));
            core_fields.push("inputsDigest".into());
        }
    }
    if let Some(digest) = outputs_digest {
        obj.insert("outputsDigest".into(), json!(digest));
        core_fields.push("outputsDigest".into());
    }
    if !artifacts.is_empty() {
        obj.insert(
            "artifacts".into(),
            Value::Array(artifacts.iter().map(|a| a.to_json()).collect()),
        );
        core_fields.push("artifacts".into());
    }
    if !meta.secret_names.is_empty() {
        obj.insert("secretNames".into(), json!(meta.secret_names));
        obj.insert(
            "redaction".into(),
            json!({"mode": "literal", "limits": {"bufferBytes": meta.log_buffer}}),
        );
    }
    obj.insert(
        "classification".into(),
        json!({"coreComputed": core_fields, "reported": []}),
    );
    let _ = result;
    Value::Object(obj)
}

fn write_task_logs(
    root: &Path,
    run_dir: &Path,
    run_id: &str,
    task_id: &str,
    stdout: &str,
    stderr: &str,
) -> Result<Vec<String>, PolyError> {
    let log_dir = run_dir.join("logs");
    let safe = sanitize_id_path(task_id);
    let stdout_path = log_dir.join(format!("{safe}.stdout.log"));
    let stderr_path = log_dir.join(format!("{safe}.stderr.log"));
    provenance::write_private_file(&stdout_path, stdout.as_bytes())?;
    provenance::write_private_file(&stderr_path, stderr.as_bytes())?;
    let rel = |name: &str| {
        root.join(".polyorch/runs")
            .join(run_id)
            .join("logs")
            .join(name)
            .strip_prefix(root)
            .unwrap_or(Path::new(""))
            .to_string_lossy()
            .into_owned()
    };
    Ok(vec![
        rel(&format!("{safe}.stdout.log")),
        rel(&format!("{safe}.stderr.log")),
    ])
}

#[allow(clippy::too_many_arguments)]
fn emit_task_logs(
    events: &EventSink,
    root: &Path,
    run_dir: &Path,
    run_id: &str,
    task_id: &str,
    redactor: &SecretRedactor,
    stdout: &str,
    stderr: &str,
) -> Result<Vec<String>, PolyError> {
    let stdout_red = redactor.redact(stdout);
    let stderr_red = redactor.redact(stderr);
    for chunk in chunk_text(&stdout_red, 8192) {
        events.task_log(task_id, "stdout", &chunk);
    }
    for chunk in chunk_text(&stderr_red, 8192) {
        events.task_log(task_id, "stderr", &chunk);
    }
    write_task_logs(root, run_dir, run_id, task_id, &stdout_red, &stderr_red)
}

struct ProviderTaskStream {
    events: EventSink,
    task_id: String,
    ref_: String,
    started: Arc<AtomicBool>,
    streamed: Arc<AtomicBool>,
}

impl ProviderTaskStream {
    fn new(events: &EventSink, task_id: String, ref_: String) -> (Self, ProviderLogSink) {
        let started = Arc::new(AtomicBool::new(false));
        let streamed = Arc::new(AtomicBool::new(false));
        let sink_events = events.clone();
        let sink_task_id = task_id.clone();
        let sink_ref = ref_.clone();
        let cb_started = Arc::clone(&started);
        let cb_streamed = Arc::clone(&streamed);
        let sink = ProviderLogSink::new(move |stream, text| {
            if !cb_started.swap(true, Ordering::SeqCst) {
                sink_events.task_started(&sink_task_id, "exec", &sink_ref, None);
            }
            cb_streamed.store(true, Ordering::SeqCst);
            sink_events.task_log(&sink_task_id, stream, text);
        });
        (
            Self {
                events: events.clone(),
                task_id,
                ref_,
                started,
                streamed,
            },
            sink,
        )
    }

    fn start(&self) {
        if !self.started.swap(true, Ordering::SeqCst) {
            self.events
                .task_started(&self.task_id, "exec", &self.ref_, None);
        }
    }

    fn finish_success(
        &self,
        root: &Path,
        run_dir: &Path,
        run_id: &str,
        logs: &str,
        duration_ms: u64,
    ) -> Vec<String> {
        let started = self.started.load(Ordering::SeqCst);
        if !started && logs.is_empty() {
            return Vec::new();
        }
        if !started {
            self.events
                .task_started(&self.task_id, "exec", &self.ref_, None);
        }
        let redactor = SecretRedactor::default();
        let log_paths = if self.streamed.load(Ordering::SeqCst) {
            let redacted = redactor.redact(logs);
            write_task_logs(root, run_dir, run_id, &self.task_id, &redacted, "").unwrap_or_default()
        } else {
            emit_task_logs(
                &self.events,
                root,
                run_dir,
                run_id,
                &self.task_id,
                &redactor,
                logs,
                "",
            )
            .unwrap_or_default()
        };
        self.events.task_finished(
            &self.task_id,
            TaskStatus::Success,
            0,
            duration_ms,
            &log_paths,
            &[],
        );
        log_paths
    }

    fn finish_failure(
        &self,
        root: &Path,
        run_dir: &Path,
        run_id: &str,
        logs: &str,
        error: &PolyError,
        duration_ms: u64,
    ) -> Vec<String> {
        if !self.started.load(Ordering::SeqCst) {
            self.events
                .task_started(&self.task_id, "exec", &self.ref_, None);
        }
        let redactor = SecretRedactor::default();
        let log_paths = if !logs.is_empty() && self.streamed.load(Ordering::SeqCst) {
            let redacted = redactor.redact(logs);
            write_task_logs(root, run_dir, run_id, &self.task_id, &redacted, "").unwrap_or_default()
        } else if !logs.is_empty() {
            emit_task_logs(
                &self.events,
                root,
                run_dir,
                run_id,
                &self.task_id,
                &redactor,
                logs,
                "",
            )
            .unwrap_or_default()
        } else {
            Vec::new()
        };
        self.events
            .task_diagnostic(&self.task_id, &error.diagnostic);
        self.events.task_finished(
            &self.task_id,
            TaskStatus::Failed,
            error.exit_code,
            duration_ms,
            &log_paths,
            &[],
        );
        log_paths
    }

    fn provenance_task(&self) -> Value {
        json!({
            "taskId": self.task_id,
            "kind": "exec",
            "classification": {"coreComputed": [], "reported": []}
        })
    }
}

struct ProviderPhaseOutcome {
    env_results: Vec<ProviderRunResult>,
    dependency_results: Vec<ProviderRunResult>,
    succeeded: u32,
    failed: u32,
    prov_tasks: Vec<Value>,
    diagnostics: Vec<Diagnostic>,
    failure: Option<PolyError>,
}

fn stream_provider_task(
    events: &EventSink,
    task_id: String,
    ref_: String,
) -> (ProviderTaskStream, ProviderLogSink) {
    ProviderTaskStream::new(events, task_id, ref_)
}

#[allow(clippy::too_many_arguments)]
fn run_provider_phase(
    root: &Path,
    config: &Config,
    platform: &str,
    mode: LockMode,
    active_env_ids: &BTreeSet<String>,
    active_dep_ids: &BTreeSet<String>,
    toolchain_override: Option<&str>,
    events: &EventSink,
    run_dir: &Path,
    run_id: &str,
) -> ProviderPhaseOutcome {
    let mut outcome = ProviderPhaseOutcome {
        env_results: Vec::new(),
        dependency_results: Vec::new(),
        succeeded: 0,
        failed: 0,
        prov_tasks: Vec::new(),
        diagnostics: Vec::new(),
        failure: None,
    };
    for id in config.env.keys() {
        if !active_env_ids.contains(id) {
            continue;
        }
        let task_id = format!("env-{id}");
        let (task, sink) = stream_provider_task(events, task_id, format!("env:{id}"));
        let started = Instant::now();
        match process_providers(
            root,
            config,
            platform,
            mode,
            Some(std::slice::from_ref(id)),
            Some(&sink),
        ) {
            Ok(items) => {
                if let Some(item) = items.into_iter().next() {
                    let duration = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                    task.finish_success(root, run_dir, run_id, &item.logs, duration);
                    if task.started.load(Ordering::SeqCst) {
                        outcome.succeeded += 1;
                        outcome.prov_tasks.push(task.provenance_task());
                    }
                    outcome.env_results.push(item);
                }
            }
            Err(error) => {
                let duration = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                task.finish_failure(root, run_dir, run_id, "", &error, duration);
                outcome.failed += 1;
                outcome.diagnostics.push(error.diagnostic.clone());
                outcome.failure = Some(error);
                return outcome;
            }
        }
    }
    for dep_id in active_dep_ids {
        let task_id = format!("deps-{dep_id}");
        let (task, sink) = stream_provider_task(events, task_id, format!("deps:{dep_id}"));
        let started = Instant::now();
        match process_dependencies_selected(
            root,
            config,
            platform,
            mode,
            &outcome.env_results,
            toolchain_override,
            Some(std::slice::from_ref(dep_id)),
            Some(&sink),
        ) {
            Ok(items) => {
                if let Some(item) = items.into_iter().next() {
                    let duration = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                    task.finish_success(root, run_dir, run_id, &item.logs, duration);
                    if task.started.load(Ordering::SeqCst) {
                        outcome.succeeded += 1;
                        outcome.prov_tasks.push(task.provenance_task());
                    }
                    outcome.dependency_results.push(item);
                }
            }
            Err(error) => {
                let duration = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                task.finish_failure(root, run_dir, run_id, "", &error, duration);
                outcome.failed += 1;
                outcome.diagnostics.push(error.diagnostic.clone());
                outcome.failure = Some(error);
                return outcome;
            }
        }
    }
    outcome
}

#[allow(clippy::too_many_arguments)]
fn finish_pre_task_failure(
    flags: &Flags,
    command: &str,
    root: &Path,
    run_dir: &Path,
    run_id: &str,
    mode: LockMode,
    platform: &str,
    started_at: &str,
    origin: Origin,
    prov_tasks: Vec<Value>,
    diagnostics: Vec<Diagnostic>,
    failure: &PolyError,
    env_bindings: Vec<String>,
    events: &EventSink,
    succeeded: u32,
    failed: u32,
) -> i32 {
    let exit_code = failure.exit_code;
    let status = if exit_code == 2 {
        RunStatus::ValidationFailed
    } else {
        RunStatus::Failed
    };
    let finished_at = now_rfc3339();
    write_provenance(
        root,
        run_dir,
        run_id,
        command,
        mode,
        platform,
        status,
        exit_code,
        started_at,
        &finished_at,
        origin,
        false,
        None,
        prov_tasks,
        Vec::new(),
        Vec::new(),
        env_bindings,
    );
    let counts = json!({
        "tasks": succeeded + failed,
        "succeeded": succeeded,
        "failed": failed,
        "skipped": 0,
        "cancelled": 0,
        "timedOut": 0
    });
    events.run_finished(status, exit_code, counts, &diagnostics, run_id);
    events.write_events(run_dir);
    if !flags.json {
        eprintln!(
            "polyorch {command}: {}: {}",
            failure.code(),
            failure.diagnostic.message
        );
    }
    exit_code
}

fn protected_paths(config: &Config) -> Vec<String> {
    let mut paths: Vec<String> = vec![
        "polyorch.toml".into(),
        "polyorch.lock".into(),
        ".polyorch-version".into(),
    ];
    for task in config.tasks.values() {
        if let Some(script) = &task.script {
            paths.push(script.clone());
        }
    }
    for plugin in config.plugins.values() {
        if let Some(program) = plugin.command.first() {
            if !Path::new(program).is_absolute()
                && !program.starts_with("../")
                && !program.contains("/../")
            {
                paths.push(program.trim_start_matches("./").to_string());
            }
        }
    }
    paths.sort();
    paths.dedup();
    paths
}

fn git_commit(root: &Path) -> Option<String> {
    let output = Command::new("git")
        .current_dir(root)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let commit = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if commit.is_empty() {
        None
    } else {
        Some(commit)
    }
}

fn git_dirty(root: &Path) -> bool {
    let Ok(Some(entries)) = ReleaseGuard::new(root).status_entries() else {
        return false;
    };
    entries.iter().any(|entry| {
        if entry.kind == StatusKind::Ignored {
            return false;
        }
        !(entry.path == ".polyorch" || entry.path.starts_with(".polyorch/"))
    })
}

fn skip_diagnostic(node: &polyorch_core::graph::PlanNode, platform: &str) -> Diagnostic {
    let task_id = node
        .task
        .clone()
        .or_else(|| node.target.clone())
        .unwrap_or_else(|| node.id.clone());
    let reason = node
        .skip_reason
        .clone()
        .unwrap_or_else(|| format!("not configured for platform {platform}"));
    let mut diag = Diagnostic::warning(
        "POLYORCH_TASK_SKIPPED",
        format!("{} skipped on {platform}: {reason}", node.id),
    )
    .with_task(task_id);
    if let Some(target) = &node.target {
        diag = diag.with_target(target.clone());
    }
    diag
}

#[allow(clippy::too_many_arguments)]
fn write_provenance(
    root: &Path,
    run_dir: &Path,
    run_id: &str,
    command: &str,
    mode: LockMode,
    platform: &str,
    status: RunStatus,
    exit_code: i32,
    started_at: &str,
    finished_at: &str,
    origin: Origin,
    dirty: bool,
    commit: Option<&str>,
    tasks: Vec<Value>,
    artifacts: Vec<Value>,
    secret_names: Vec<String>,
    env_bindings: Vec<String>,
) {
    let builder = ProvenanceBuilder::new(run_id, command, run_mode(mode), platform)
        .source(origin, dirty, commit)
        .secrets(secret_names)
        .env_bindings(env_bindings)
        .determinism(Some("0"), Some("0"));
    let builder = match builder.run_result(status, exit_code, Some(started_at), Some(finished_at)) {
        Ok(b) => b,
        Err(_) => ProvenanceBuilder::new(run_id, command, run_mode(mode), platform),
    };
    let mut builder = builder;
    for task in tasks {
        builder = builder.add_task(task);
    }
    for artifact in artifacts {
        builder = builder.add_artifact(artifact);
    }
    let value = builder.build();
    let _ = provenance::write_private_json(&run_dir.join("provenance.json"), &value);
    let _ = root;
}

fn check_platform_prerequisites(
    config: &Config,
    plan: &polyorch_core::graph::Plan,
    platform: &str,
) -> Result<(), PolyError> {
    if plan.active_nodes().next().is_none() {
        return Ok(());
    }
    let host_id = host_platform_id();
    if platform != host_id {
        return Err(PolyError::unsupported(
            Diagnostic::error(
                "POLYORCH_PLATFORM_UNSUPPORTED_CAPABILITY",
                format!("platform `{platform}` is not supported by host `{host_id}`"),
            )
            .with_help(
                "Run on a host of the requested canonical platform or select the host platform slice.",
            ),
        ));
    }
    let host = HostPlatform::probe_host();
    for node in plan.active_nodes() {
        if let Some(target_id) = &node.target {
            let Some(target) = config.targets.get(target_id) else {
                continue;
            };
            if let Some(required_host) = &target.requires_host {
                if required_host != host_id {
                    return Err(PolyError::unsupported(
                        Diagnostic::error(
                            "POLYORCH_PLATFORM_UNSUPPORTED_CAPABILITY",
                            format!(
                                "target `{target_id}` requires host `{required_host}`, host is `{host_id}`"
                            ),
                        )
                        .with_target(target_id.clone()),
                    ));
                }
            }
            if let Some(prerequisites) = &target.prerequisites {
                let parsed = core_platform_prerequisites(prerequisites)?;
                parsed
                    .check_against(&host)
                    .map_err(|error| poly_with_target(error, target_id))?;
            }
        }
        if let Some(task_id) = &node.task {
            let Some(task) = config.tasks.get(task_id) else {
                continue;
            };
            if let Some(prerequisites) = &task.prerequisites {
                let parsed = core_platform_prerequisites(prerequisites)?;
                parsed
                    .check_against(&host)
                    .map_err(|error| poly_with_task(error, task_id))?;
            }
        }
    }
    Ok(())
}

fn poly_with_target(mut error: PolyError, target: &str) -> PolyError {
    if error.diagnostic.target.is_none() {
        error.diagnostic.target = Some(target.to_string());
    }
    error
}

fn poly_with_task(mut error: PolyError, task: &str) -> PolyError {
    if error.diagnostic.task.is_none() {
        error.diagnostic.task = Some(task.to_string());
    }
    error
}

pub(crate) fn execute(
    flags: &Flags,
    command: &str,
    selector: Option<&str>,
    explicit_verb: Option<&str>,
) -> i32 {
    install_signal_handlers();
    TASK_CANCEL.store(false, Ordering::SeqCst);
    let (root, manifest, config) = match crate::load_config(flags) {
        Ok(v) => v,
        Err(e) => pre_run_error(flags, command, &e),
    };
    let mode = lock_mode(flags);
    let dev_override: Option<DevOverrideInfo> =
        match resolve_dev_override(&root, flags.source.as_deref(), mode) {
            Ok(v) => v,
            Err(e) => pre_run_error(flags, command, &e),
        };
    let platform = flags
        .platform
        .clone()
        .unwrap_or_else(|| polyorch_core::platform::host_platform_id().to_string());
    if let Err(e) = validate_platform(&platform) {
        pre_run_error(flags, command, &e);
    }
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
    let plan = match build_plan_with_native_deps(&config, &platform, chosen_selector) {
        Ok(p) => p,
        Err(e) => pre_run_error(flags, command, &e),
    };
    if let Err(e) = check_platform_prerequisites(&config, &plan, &platform) {
        pre_run_error(flags, command, &e);
    }
    let active_env_ids = match crate::env_select::active_env_ids(
        &config,
        &plan,
        flags.env.as_deref(),
        flags.toolchain.as_deref(),
    ) {
        Ok(v) => v,
        Err(e) => pre_run_error(flags, command, &e),
    };
    let active_dep_ids = match crate::env_select::active_dep_ids(&config, &plan) {
        Ok(v) => v,
        Err(e) => pre_run_error(flags, command, &e),
    };
    let env_bindings: Vec<String> = active_env_ids.iter().cloned().collect();
    let plan_digest = plan
        .plan_digest
        .clone()
        .unwrap_or_else(|| digest_bytes(&serde_json::to_vec(&plan).unwrap_or_default()));
    let started_at = now_rfc3339();

    let lock_existed = root.join("polyorch.lock").is_file();
    let guard = ReleaseGuard::new(&root)
        .with_dev_override(dev_override.as_ref().map(|d| d.path.clone()))
        .with_protected_paths(protected_paths(&config));
    let start_result = guard.check_start();
    let dev_override_active = dev_override.is_some();
    match &start_result {
        Ok(_) => {}
        Err(e) if dev_override_active && e.code() == "POLYORCH_RELEASE_DEV_OVERRIDE" => {}
        Err(e) => pre_run_error(flags, command, e),
    }
    let start_ok = start_result.is_ok();
    let commit = git_commit(&root);
    let dirty = git_dirty(&root);

    let _lock_guard = match WorkspaceLock::acquire(&root) {
        Ok(g) => g,
        Err(e) => pre_run_error(flags, command, &e),
    };
    let adapter_ctx = AdapterContext::new(&root, &platform, crate::adapter_mode(mode));
    let probe_ctx = crate::lockfile::host_adapter_context(&root, &platform, mode);
    let expected = match expected_lock(
        &root,
        &manifest,
        &config,
        &platform,
        &probe_ctx,
        mode,
        Some(&active_env_ids),
        Some(&active_dep_ids),
    ) {
        Ok(l) => l,
        Err(e) => pre_run_error(flags, command, &e),
    };
    let lock_matches = match apply_lock_identity(&root, mode, &expected) {
        Ok(v) => v,
        Err(e) => pre_run_error(flags, command, &e),
    };
    let actual_lock = if mode == LockMode::Default {
        expected.clone()
    } else {
        match Lockfile::read(root.join("polyorch.lock")) {
            Ok(l) => l,
            Err(e) => pre_run_error(flags, command, &e),
        }
    };
    let run_id = format!(
        "r-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let run_dir = match provenance::create_run_dir(&root, &run_id) {
        Ok(p) => p,
        Err(e) => pre_run_error(flags, command, &e),
    };
    let events = EventSink::new(flags.json);
    events.run_started(
        command,
        mode,
        &platform,
        &run_id,
        &plan_digest,
        &env_bindings,
    );
    let failure_origin = if dev_override.is_some() {
        Origin::Dev
    } else {
        Origin::Unverified
    };
    let phase = run_provider_phase(
        &root,
        &config,
        &platform,
        mode,
        &active_env_ids,
        &active_dep_ids,
        flags.toolchain.as_deref(),
        &events,
        &run_dir,
        &run_id,
    );
    if let Some(failure) = &phase.failure {
        return finish_pre_task_failure(
            flags,
            command,
            &root,
            &run_dir,
            &run_id,
            mode,
            &platform,
            &started_at,
            failure_origin,
            phase.prov_tasks.clone(),
            phase.diagnostics.clone(),
            failure,
            env_bindings.clone(),
            &events,
            phase.succeeded,
            phase.failed,
        );
    }
    let provider_results = phase.env_results;
    let dependency_results = phase.dependency_results;
    let mut succeeded = phase.succeeded;
    let mut failed = phase.failed;
    let mut provenance_tasks = phase.prov_tasks;
    let mut run_diagnostics = phase.diagnostics;
    if let Err(error) = process_exec_providers(&root, &config, &platform, mode) {
        run_diagnostics.push(error.diagnostic.clone());
        return finish_pre_task_failure(
            flags,
            command,
            &root,
            &run_dir,
            &run_id,
            mode,
            &platform,
            &started_at,
            failure_origin,
            provenance_tasks,
            run_diagnostics,
            &error,
            env_bindings,
            &events,
            succeeded,
            failed,
        );
    }
    let status_info = provider_status(
        &config,
        &platform,
        mode,
        &provider_results,
        &dependency_results,
    );
    if let Err(error) = check_mode(
        &actual_lock,
        &expected,
        mode,
        &status_info,
        dev_override.as_ref().map(|d| &d.lock),
    ) {
        run_diagnostics.push(error.diagnostic.clone());
        return finish_pre_task_failure(
            flags,
            command,
            &root,
            &run_dir,
            &run_id,
            mode,
            &platform,
            &started_at,
            failure_origin,
            provenance_tasks,
            run_diagnostics,
            &error,
            env_bindings,
            &events,
            succeeded,
            failed,
        );
    }

    // Valid platform with all requested work skipped: terminal skipped exit 3, no execution.
    if plan.active_nodes().next().is_none() {
        let mut diags = run_diagnostics;
        let mut prov_tasks = provenance_tasks;
        let mut task_records: Vec<TaskRecord> = Vec::new();
        let mut skipped = 0u32;
        for node in &plan.nodes {
            let task_id = node
                .task
                .clone()
                .or_else(|| node.target.clone())
                .unwrap_or_else(|| node.id.clone());
            events.task_started(&task_id, &node.kind, &node.selector, node.verb.as_deref());
            let diag = skip_diagnostic(node, &platform);
            events.task_diagnostic(&task_id, &diag);
            events.task_finished(&task_id, TaskStatus::Skipped, 0, 0, &[], &[]);
            skipped += 1;
            diags.push(diag);
            task_records.push(TaskRecord {
                task_id: task_id.clone(),
                kind: node.kind.clone(),
                status: "skipped".into(),
                exit_code: 0,
                duration_ms: 0,
                message: None,
            });
            prov_tasks.push(json!({
                "taskId": task_id,
                "kind": node.kind,
                "classification": {"coreComputed": [], "reported": []}
            }));
        }
        let counts = json!({
            "tasks": succeeded + failed + skipped,
            "succeeded": succeeded,
            "failed": failed,
            "skipped": skipped,
            "cancelled": 0,
            "timedOut": 0
        });
        let finished_at = now_rfc3339();
        write_provenance(
            &root,
            &run_dir,
            &run_id,
            command,
            mode,
            &platform,
            RunStatus::Skipped,
            3,
            &started_at,
            &finished_at,
            Origin::Unverified,
            false,
            None,
            prov_tasks,
            Vec::new(),
            Vec::new(),
            env_bindings.clone(),
        );
        events.run_finished(RunStatus::Skipped, 3, counts, &diags, &run_id);
        events.write_events(&run_dir);
        write_run_exports(
            &run_dir,
            flags.diagnostics_format.as_deref(),
            flags.test_report.as_deref(),
            &run_id,
            command,
            &platform,
            &diags,
            &task_records,
        );
        return 3;
    }

    let mut skipped = 0u32;
    let mut cancelled_count = 0u32;
    let mut timed_out_count = 0u32;
    let mut secret_names: Vec<String> = Vec::new();
    let mut declared_outputs: Vec<String> = Vec::new();
    let mut task_records: Vec<TaskRecord> = Vec::new();
    let mut provenance_artifacts: Vec<ArtifactInfo> = Vec::new();
    let mut first_error: Option<PolyError> = None;
    let mut terminal_status: Option<RunStatus> = None;
    let jobs = flags.jobs.unwrap_or(1);
    let no_extra_env: BTreeMap<String, String> = BTreeMap::new();
    let mut precomputed = if jobs > 1 || flags.keep_going {
        Some(execute_plan_parallel(
            &root,
            &run_dir,
            &config,
            &adapter_ctx,
            &dependency_results,
            &provider_results,
            flags.env.clone(),
            mode,
            &platform,
            &plan,
            jobs,
            flags.keep_going,
            explicit_verb.map(str::to_string),
        ))
    } else {
        None
    };
    let host = HostPlatform::probe_host();
    for node in &plan.nodes {
        let task_id = node
            .task
            .clone()
            .or_else(|| node.target.clone())
            .unwrap_or_else(|| node.id.clone());
        if node.skipped {
            events.task_started(&task_id, &node.kind, &node.selector, node.verb.as_deref());
            let diag = skip_diagnostic(node, &platform);
            events.task_diagnostic(&task_id, &diag);
            events.task_finished(&task_id, TaskStatus::Skipped, 0, 0, &[], &[]);
            run_diagnostics.push(diag);
            skipped += 1;
            task_records.push(TaskRecord {
                task_id: task_id.clone(),
                kind: node.kind.clone(),
                status: "skipped".into(),
                exit_code: 0,
                duration_ms: 0,
                message: None,
            });
            provenance_tasks.push(json!({
                "taskId": task_id,
                "kind": node.kind,
                "classification": {"coreComputed": [], "reported": []}
            }));
            continue;
        }
        if CANCEL_REQUESTED.load(Ordering::SeqCst) {
            let error = PolyError::runtime(Diagnostic::error(
                "POLYORCH_TASK_CANCELLED",
                "run cancelled".to_string(),
            ));
            run_diagnostics.push(error.diagnostic.clone());
            first_error = Some(error);
            terminal_status = Some(RunStatus::Cancelled);
            break;
        }
        let started = Instant::now();
        events.task_started(&task_id, &node.kind, &node.selector, node.verb.as_deref());
        if let Some(tid) = &node.task {
            if let Some(task) = config.tasks.get(tid) {
                secret_names.extend(task.secrets.iter().cloned());
                declared_outputs.extend(task.effective_outputs());
            }
        }
        let mut result = if let Some(pre) = precomputed.as_mut().and_then(|m| m.remove(&node.id)) {
            pre
        } else {
            dispatch_plan_node(
                &root,
                &run_dir,
                &config,
                &adapter_ctx,
                &dependency_results,
                &no_extra_env,
                &provider_results,
                flags.env.as_deref(),
                mode,
                &platform,
                node,
                explicit_verb,
            )
        };

        let log_paths = match emit_task_logs(
            &events,
            &root,
            &run_dir,
            &run_id,
            &task_id,
            &result.redactor,
            &result.stdout,
            &result.stderr,
        ) {
            Ok(p) => p,
            Err(e) => {
                result.diagnostics.push(e.diagnostic.clone());
                Vec::new()
            }
        };
        // Compute task artifacts (declared outputs and adapter artifacts).
        let mut artifacts = result.artifacts.clone();
        if !result.meta.outputs.is_empty() {
            let extra = output_artifacts(&root, &result.meta.task_id, &result.meta.outputs);
            for artifact in extra {
                if !artifacts
                    .iter()
                    .any(|a| a.locator.is_some() && a.locator == artifact.locator)
                {
                    artifacts.push(artifact);
                }
            }
            declared_outputs.extend(result.meta.outputs.iter().cloned());
        }
        // Validate produced ELF artifacts against the host (or the selected
        // provider environment's libstdc++ when the env supplies the runtime).
        let artifact_host = {
            let env_id = if let Some(target_id) = &node.target {
                config.targets.get(target_id).and_then(|target| {
                    crate::env_select::resolve_target_env(&config, target, flags.env.as_deref())
                        .ok()
                })
            } else if let Some(task_id) = &node.task {
                config.tasks.get(task_id).and_then(|task| {
                    crate::env_select::resolve_task_env(&config, task, flags.env.as_deref()).ok()
                })
            } else {
                None
            };
            effective_artifact_host(&root, &config, env_id.as_deref(), &host)
        };
        let mut artifact_error: Option<PolyError> = None;
        if result.status == TaskStatus::Success {
            for artifact in &mut artifacts {
                let Some(locator) = artifact.locator.clone() else {
                    continue;
                };
                match inspect_artifact_prerequisites(&root, &locator, &artifact_host) {
                    Ok(prerequisites) => artifact.prerequisites = prerequisites,
                    Err(mut error) => {
                        error.diagnostic.message =
                            format!("artifact `{locator}`: {}", error.diagnostic.message);
                        artifact_error = Some(if let Some(target) = &node.target {
                            poly_with_target(error, target)
                        } else if let Some(task) = &node.task {
                            poly_with_task(error, task)
                        } else {
                            error
                        });
                        break;
                    }
                }
            }
        }
        let artifact_rejected = artifact_error.is_some();
        if let Some(error) = artifact_error {
            artifacts.clear();
            result = result.failed(TaskStatus::Failed, error);
        }
        for diag in &result.diagnostics {
            events.task_diagnostic(&task_id, diag);
            run_diagnostics.push(diag.clone());
        }
        if let Some(error) = &result.error {
            events.task_diagnostic(&task_id, &error.diagnostic);
            run_diagnostics.push(error.diagnostic.clone());
        }
        for artifact in &artifacts {
            if let Some(locator) = &artifact.locator {
                declared_outputs.push(locator.clone());
            }
            events.task_artifact(&task_id, &artifact.to_json());
        }
        let outputs_for_digest: Vec<String> = result
            .meta
            .outputs
            .iter()
            .map(|o| normalize_output_path(o))
            .filter(|o| !o.is_empty())
            .collect();
        let outputs_digest = if artifact_rejected || outputs_for_digest.is_empty() {
            None
        } else {
            digest_paths(&root, &outputs_for_digest).ok()
        };
        let task_prov =
            build_provenance_task(&root, &result.meta, &result, &artifacts, outputs_digest);
        provenance_tasks.push(task_prov);
        for artifact in &artifacts {
            if !provenance_artifacts.iter().any(|a| a.id == artifact.id) {
                provenance_artifacts.push(artifact.clone());
            }
        }
        let artifact_ids: Vec<String> = artifacts.iter().map(|a| a.id.clone()).collect();
        let duration_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
        task_records.push(TaskRecord {
            task_id: task_id.clone(),
            kind: node.kind.clone(),
            status: result.status.as_str().to_string(),
            exit_code: result.exit_code,
            duration_ms,
            message: result
                .error
                .as_ref()
                .map(|e| result.redactor.redact(&e.diagnostic.message)),
        });
        match result.status {
            TaskStatus::Success => {
                succeeded += 1;
                events.task_finished(
                    &task_id,
                    TaskStatus::Success,
                    result.exit_code,
                    duration_ms,
                    &log_paths,
                    &artifact_ids,
                );
            }
            TaskStatus::Failed => {
                failed += 1;
                let error = result.error.clone().unwrap_or_else(|| {
                    PolyError::runtime(Diagnostic::error(
                        "POLYORCH_TASK_FAILED",
                        format!("task {task_id} failed"),
                    ))
                });
                terminal_status = Some(if error.exit_code == 2 {
                    RunStatus::ValidationFailed
                } else {
                    RunStatus::Failed
                });
                if first_error.is_none() {
                    first_error = Some(error);
                }
                events.task_finished(
                    &task_id,
                    TaskStatus::Failed,
                    result.exit_code,
                    duration_ms,
                    &log_paths,
                    &artifact_ids,
                );
                if !flags.keep_going && precomputed.is_none() {
                    break;
                }
            }
            TaskStatus::Cancelled => {
                cancelled_count += 1;
                let error = result.error.clone().unwrap_or_else(|| {
                    PolyError::runtime(Diagnostic::error(
                        "POLYORCH_TASK_CANCELLED",
                        format!("task {task_id} was cancelled"),
                    ))
                });
                terminal_status = Some(RunStatus::Cancelled);
                if first_error.is_none() {
                    first_error = Some(error);
                }
                events.task_finished(
                    &task_id,
                    TaskStatus::Cancelled,
                    1,
                    duration_ms,
                    &log_paths,
                    &artifact_ids,
                );
                if !flags.keep_going && precomputed.is_none() {
                    break;
                }
            }
            TaskStatus::TimedOut => {
                timed_out_count += 1;
                let error = result.error.clone().unwrap_or_else(|| {
                    PolyError::runtime(Diagnostic::error(
                        "POLYORCH_TASK_TIMEOUT",
                        format!("task {task_id} timed out"),
                    ))
                });
                terminal_status = Some(RunStatus::TimedOut);
                if first_error.is_none() {
                    first_error = Some(error);
                }
                events.task_finished(
                    &task_id,
                    TaskStatus::TimedOut,
                    1,
                    duration_ms,
                    &log_paths,
                    &artifact_ids,
                );
                if !flags.keep_going && precomputed.is_none() {
                    break;
                }
            }
            TaskStatus::Skipped => {
                skipped += 1;
                events.task_finished(
                    &task_id,
                    TaskStatus::Skipped,
                    0,
                    duration_ms,
                    &log_paths,
                    &artifact_ids,
                );
            }
        }
    }

    // End release guard check.
    let mut guard_outputs = declared_outputs.clone();
    if !lock_existed && root.join("polyorch.lock").is_file() {
        guard_outputs.push("polyorch.lock".into());
    }
    if config.env.values().any(|e| e.provider == "pixi") && root.join(".pixi").exists() {
        guard_outputs.push(".pixi".into());
    }
    let end_result = guard.check_end(&guard_outputs);
    let mut end_ok = end_result.is_ok();
    match &end_result {
        Ok(_) => {}
        Err(e) if dev_override_active && e.code() == "POLYORCH_RELEASE_DEV_OVERRIDE" => {
            end_ok = false;
        }
        Err(e) => {
            end_ok = false;
            run_diagnostics.push(e.diagnostic.clone());
            if first_error.is_none() {
                first_error = Some(e.clone());
                terminal_status = Some(RunStatus::ValidationFailed);
            }
        }
    }
    let exit_code = first_error.as_ref().map(|e| e.exit_code).unwrap_or(0);
    let status = if let Some(t) = terminal_status {
        t
    } else if failed > 0 || cancelled_count > 0 || timed_out_count > 0 {
        RunStatus::Failed
    } else if skipped > 0 && succeeded == 0 {
        RunStatus::Skipped
    } else if skipped > 0 {
        RunStatus::SuccessWithSkips
    } else {
        RunStatus::Success
    };
    let exit_code = if status == RunStatus::Skipped {
        3
    } else {
        exit_code
    };
    let origin = if dev_override_active {
        Origin::Dev
    } else {
        guard
            .origin_marker(start_ok, end_ok, lock_matches)
            .unwrap_or(Origin::Unverified)
    };
    let finished_at = now_rfc3339();
    let prov_artifact_values: Vec<Value> =
        provenance_artifacts.iter().map(|a| a.to_json()).collect();
    write_provenance(
        &root,
        &run_dir,
        &run_id,
        command,
        mode,
        &platform,
        status,
        exit_code,
        &started_at,
        &finished_at,
        origin,
        dirty,
        commit.as_deref(),
        provenance_tasks,
        prov_artifact_values,
        secret_names,
        env_bindings,
    );
    let counts = json!({
        "tasks": succeeded + failed + skipped + cancelled_count + timed_out_count,
        "succeeded": succeeded,
        "failed": failed,
        "skipped": skipped,
        "cancelled": cancelled_count,
        "timedOut": timed_out_count
    });
    events.run_finished(status, exit_code, counts, &run_diagnostics, &run_id);
    events.write_events(&run_dir);
    write_run_exports(
        &run_dir,
        flags.diagnostics_format.as_deref(),
        flags.test_report.as_deref(),
        &run_id,
        command,
        &platform,
        &run_diagnostics,
        &task_records,
    );
    if !flags.json {
        if let Some(e) = &first_error {
            eprintln!("polyorch: {}: {}", e.code(), e.diagnostic.message);
        }
    }
    exit_code
}

pub(crate) fn cmd_deps_install(flags: &Flags) -> i32 {
    install_signal_handlers();
    if flags.dry_run {
        let e = usage_err("--dry-run is not supported for deps install");
        pre_run_error(flags, "deps install", &e);
    }
    let (root, manifest, config) = match crate::load_config(flags) {
        Ok(v) => v,
        Err(e) => pre_run_error(flags, "deps install", &e),
    };
    let mode = lock_mode(flags);
    let dev_override = match resolve_dev_override(&root, flags.source.as_deref(), mode) {
        Ok(v) => v,
        Err(e) => pre_run_error(flags, "deps install", &e),
    };
    let platform = flags
        .platform
        .clone()
        .unwrap_or_else(|| polyorch_core::platform::host_platform_id().to_string());
    if let Err(e) = validate_platform(&platform) {
        pre_run_error(flags, "deps install", &e);
    }
    let positional_ids: Vec<String> = if flags.args.len() > 2 {
        flags.args[2..].to_vec()
    } else {
        Vec::new()
    };
    let dep_ids: Vec<String> = if !positional_ids.is_empty() {
        positional_ids
    } else {
        config.deps.keys().cloned().collect()
    };
    for id in &dep_ids {
        if !config.deps.contains_key(id) {
            let e = usage_err(format!("unknown deps binding `{id}`"));
            pre_run_error(flags, "deps install", &e);
        }
    }
    let mut active_env_set: BTreeSet<String> = BTreeSet::new();
    if let Some(id) = &flags.env {
        active_env_set.insert(id.clone());
    }
    if let Some(id) = &flags.toolchain {
        active_env_set.insert(id.clone());
    }
    for dep_id in &dep_ids {
        match config.resolve_dep_toolchain(dep_id, flags.toolchain.as_deref()) {
            Ok(Some(id)) => {
                active_env_set.insert(id);
            }
            Ok(None) => {}
            Err(e) => pre_run_error(flags, "deps install", &config_err(e)),
        }
    }
    let dep_id_set: BTreeSet<String> = dep_ids.iter().cloned().collect();
    let env_ids: Vec<String> = active_env_set.iter().cloned().collect();
    let env_bindings: Vec<String> = env_ids.clone();
    let _lock_guard = match WorkspaceLock::acquire(&root) {
        Ok(g) => g,
        Err(e) => pre_run_error(flags, "deps install", &e),
    };
    let probe_ctx = crate::lockfile::host_adapter_context(&root, &platform, mode);
    let expected = match expected_lock(
        &root,
        &manifest,
        &config,
        &platform,
        &probe_ctx,
        mode,
        Some(&active_env_set),
        Some(&dep_id_set),
    ) {
        Ok(l) => l,
        Err(e) => pre_run_error(flags, "deps install", &e),
    };
    let lock_matches = match apply_lock_identity(&root, mode, &expected) {
        Ok(v) => v,
        Err(e) => pre_run_error(flags, "deps install", &e),
    };
    let actual_lock = if mode == LockMode::Default {
        expected.clone()
    } else {
        match Lockfile::read(root.join("polyorch.lock")) {
            Ok(l) => l,
            Err(e) => pre_run_error(flags, "deps install", &e),
        }
    };
    let run_id = format!(
        "r-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let run_dir = match provenance::create_run_dir(&root, &run_id) {
        Ok(p) => p,
        Err(e) => pre_run_error(flags, "deps install", &e),
    };
    let plan_digest = expected
        .platforms
        .get(&platform)
        .map(|p| p.target_graph_digest.clone())
        .unwrap_or_else(|| digest_bytes(run_id.as_bytes()));
    let started_at = now_rfc3339();
    let events = EventSink::new(flags.json);
    events.run_started(
        "deps-install",
        mode,
        &platform,
        &run_id,
        &plan_digest,
        &env_bindings,
    );
    let mut env_results: Vec<ProviderRunResult> = Vec::new();
    let mut dependency_results: Vec<ProviderRunResult> = Vec::new();
    let mut prov_tasks = Vec::new();
    let mut succeeded = 0u32;
    let mut failed = 0u32;
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    let mut failure: Option<PolyError> = None;
    for env_id in &env_ids {
        let (task, sink) =
            ProviderTaskStream::new(&events, format!("env-{env_id}"), format!("env:{env_id}"));
        let task_id = task.task_id.clone();
        task.start();
        let started = Instant::now();
        let outcome = process_providers(
            &root,
            &config,
            &platform,
            mode,
            Some(std::slice::from_ref(env_id)),
            Some(&sink),
        );
        match outcome {
            Ok(items) => {
                if let Some(item) = items.into_iter().next() {
                    let duration = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                    task.finish_success(&root, &run_dir, &run_id, &item.logs, duration);
                    succeeded += 1;
                    prov_tasks.push(task.provenance_task());
                    env_results.push(item);
                } else {
                    events.task_finished(&task_id, TaskStatus::Success, 0, 0, &[], &[]);
                    succeeded += 1;
                }
            }
            Err(e) => {
                let duration = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                task.finish_failure(&root, &run_dir, &run_id, "", &e, duration);
                failed += 1;
                diagnostics.push(e.diagnostic.clone());
                failure = Some(e.clone());
                break;
            }
        }
    }
    if failure.is_none() {
        for dep_id in &dep_ids {
            let (task, sink) = ProviderTaskStream::new(
                &events,
                format!("deps-{dep_id}"),
                format!("deps:{dep_id}"),
            );
            let task_id = task.task_id.clone();
            task.start();
            let started = Instant::now();
            let outcome = process_dependencies_selected(
                &root,
                &config,
                &platform,
                mode,
                &env_results,
                flags.toolchain.as_deref(),
                Some(std::slice::from_ref(dep_id)),
                Some(&sink),
            );
            match outcome {
                Ok(items) => {
                    if let Some(item) = items.into_iter().next() {
                        let duration = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                        task.finish_success(&root, &run_dir, &run_id, &item.logs, duration);
                        succeeded += 1;
                        let binding = config.deps.get(dep_id);
                        let tool_name = binding
                            .map(|binding| binding.provider.clone())
                            .unwrap_or_else(|| "unknown".to_string());
                        let tool_version = binding
                            .and_then(|binding| binding.tool_version.clone())
                            .unwrap_or_else(|| {
                                let source = config
                                    .resolve_dep_tool_source(dep_id, flags.toolchain.as_deref())
                                    .unwrap_or("system");
                                if source == "toolchain" {
                                    "toolchain".to_string()
                                } else {
                                    "system".to_string()
                                }
                            });
                        let mut toolchain = json!({
                            "name": tool_name,
                            "version": tool_version,
                        });
                        let provider = binding
                            .map(|binding| binding.provider.as_str())
                            .unwrap_or("");
                        let dep_toolchain = config
                            .resolve_dep_toolchain(dep_id, flags.toolchain.as_deref())
                            .ok()
                            .flatten()
                            .unwrap_or_else(|| "system".to_string());
                        if let Some(record) = crate::lockfile::read_local_state_dep_tool(
                            &root,
                            provider,
                            dep_id,
                            &dep_toolchain,
                        ) {
                            if let Some(path) = record.get("path").and_then(Value::as_str) {
                                toolchain["path"] = json!(path);
                            }
                        }
                        prov_tasks.push(json!({
                            "taskId": task_id,
                            "kind": "exec",
                            "toolchains": [toolchain],
                            "classification": {"coreComputed": [], "reported": []}
                        }));
                        dependency_results.push(item);
                    } else {
                        events.task_finished(&task_id, TaskStatus::Success, 0, 0, &[], &[]);
                        succeeded += 1;
                    }
                }
                Err(e) => {
                    let duration = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                    task.finish_failure(&root, &run_dir, &run_id, "", &e, duration);
                    failed += 1;
                    diagnostics.push(e.diagnostic.clone());
                    failure = Some(e.clone());
                    break;
                }
            }
        }
    }
    if failure.is_none() && mode != LockMode::Default {
        let status_info =
            provider_status(&config, &platform, mode, &env_results, &dependency_results);
        if let Err(e) = check_mode(
            &actual_lock,
            &expected,
            mode,
            &status_info,
            dev_override.as_ref().map(|d| &d.lock),
        ) {
            diagnostics.push(e.diagnostic.clone());
            failure = Some(e);
        }
    }
    let exit_code = failure.as_ref().map(|e| e.exit_code).unwrap_or(0);
    let status = if exit_code == 2 {
        RunStatus::ValidationFailed
    } else if exit_code != 0 {
        RunStatus::Failed
    } else {
        RunStatus::Success
    };
    let finished_at = now_rfc3339();
    let origin = if dev_override.is_some() {
        Origin::Dev
    } else {
        Origin::Unverified
    };
    write_provenance(
        &root,
        &run_dir,
        &run_id,
        "deps-install",
        mode,
        &platform,
        status,
        exit_code,
        &started_at,
        &finished_at,
        origin,
        false,
        None,
        prov_tasks,
        Vec::new(),
        Vec::new(),
        env_bindings,
    );
    let counts = json!({
        "tasks": succeeded + failed,
        "succeeded": succeeded,
        "failed": failed,
        "skipped": 0,
        "cancelled": 0,
        "timedOut": 0
    });
    events.run_finished(status, exit_code, counts, &diagnostics, &run_id);
    events.write_events(&run_dir);
    let _ = lock_matches;
    if !flags.json {
        if let Some(e) = &failure {
            eprintln!(
                "polyorch deps install: {}: {}",
                e.code(),
                e.diagnostic.message
            );
        } else {
            println!("ok");
        }
    }
    exit_code
}

pub(crate) fn cmd_env_install(flags: &Flags) -> i32 {
    install_signal_handlers();
    let (root, manifest, config) = match crate::load_config(flags) {
        Ok(v) => v,
        Err(e) => pre_run_error(flags, "env install", &e),
    };
    let mode = lock_mode(flags);
    let dev_override = match resolve_dev_override(&root, flags.source.as_deref(), mode) {
        Ok(v) => v,
        Err(e) => pre_run_error(flags, "env install", &e),
    };
    let platform = flags
        .platform
        .clone()
        .unwrap_or_else(|| polyorch_core::platform::host_platform_id().to_string());
    if let Err(e) = validate_platform(&platform) {
        pre_run_error(flags, "env install", &e);
    }
    let positional_ids: Vec<String> = if flags.args.len() > 2 {
        flags.args[2..].to_vec()
    } else {
        Vec::new()
    };
    if flags.env.is_some() && !positional_ids.is_empty() {
        let e = usage_err("--env cannot be combined with env install positional ids");
        pre_run_error(flags, "env install", &e);
    }
    let ids: Vec<String> = if let Some(id) = &flags.env {
        vec![id.clone()]
    } else if !positional_ids.is_empty() {
        positional_ids
    } else {
        config.env.keys().cloned().collect()
    };
    for id in &ids {
        if !config.env.contains_key(id) {
            let e = usage_err(format!("unknown env {id}"));
            pre_run_error(flags, "env install", &e);
        }
    }
    let active_env_set: BTreeSet<String> = ids.iter().cloned().collect();
    let env_bindings: Vec<String> = active_env_set.iter().cloned().collect();
    let _lock_guard = match WorkspaceLock::acquire(&root) {
        Ok(g) => g,
        Err(e) => pre_run_error(flags, "env install", &e),
    };
    let adapter_ctx = AdapterContext::new(&root, &platform, crate::adapter_mode(mode));
    let _ = &adapter_ctx;
    let probe_ctx = crate::lockfile::host_adapter_context(&root, &platform, mode);
    let expected = match expected_lock(
        &root,
        &manifest,
        &config,
        &platform,
        &probe_ctx,
        mode,
        Some(&active_env_set),
        Some(&BTreeSet::new()),
    ) {
        Ok(l) => l,
        Err(e) => pre_run_error(flags, "env install", &e),
    };
    let lock_matches = match apply_lock_identity(&root, mode, &expected) {
        Ok(v) => v,
        Err(e) => pre_run_error(flags, "env install", &e),
    };
    let actual_lock = if mode == LockMode::Default {
        expected.clone()
    } else {
        match Lockfile::read(root.join("polyorch.lock")) {
            Ok(l) => l,
            Err(e) => pre_run_error(flags, "env install", &e),
        }
    };
    let run_id = format!(
        "r-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let run_dir = match provenance::create_run_dir(&root, &run_id) {
        Ok(p) => p,
        Err(e) => pre_run_error(flags, "env install", &e),
    };
    let plan_digest = expected
        .platforms
        .get(&platform)
        .map(|p| p.target_graph_digest.clone())
        .unwrap_or_else(|| digest_bytes(run_id.as_bytes()));
    let started_at = now_rfc3339();
    let events = EventSink::new(flags.json);
    events.run_started(
        "env-install",
        mode,
        &platform,
        &run_id,
        &plan_digest,
        &env_bindings,
    );
    let mut results: Vec<ProviderRunResult> = Vec::new();
    let mut prov_tasks = Vec::new();
    let mut succeeded = 0u32;
    let mut failed = 0u32;
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    let mut failure: Option<PolyError> = None;
    for id in &ids {
        let (task, sink) =
            ProviderTaskStream::new(&events, format!("env-{id}"), format!("env:{id}"));
        let task_id = task.task_id.clone();
        task.start();
        let started = Instant::now();
        let outcome = process_providers(
            &root,
            &config,
            &platform,
            mode,
            Some(std::slice::from_ref(id)),
            Some(&sink),
        );
        match outcome {
            Ok(items) => {
                if let Some(item) = items.into_iter().next() {
                    let duration = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                    task.finish_success(&root, &run_dir, &run_id, &item.logs, duration);
                    succeeded += 1;
                    prov_tasks.push(task.provenance_task());
                    results.push(item);
                } else {
                    events.task_finished(&task_id, TaskStatus::Success, 0, 0, &[], &[]);
                    succeeded += 1;
                }
            }
            Err(e) => {
                let duration = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                task.finish_failure(&root, &run_dir, &run_id, "", &e, duration);
                failed += 1;
                diagnostics.push(e.diagnostic.clone());
                failure = Some(e.clone());
                break;
            }
        }
    }
    if failure.is_none() && mode != LockMode::Default {
        let status_info = provider_status(&config, &platform, mode, &results, &[]);
        if let Err(e) = check_mode(
            &actual_lock,
            &expected,
            mode,
            &status_info,
            dev_override.as_ref().map(|d| &d.lock),
        ) {
            diagnostics.push(e.diagnostic.clone());
            failure = Some(e);
        }
    }
    let exit_code = failure.as_ref().map(|e| e.exit_code).unwrap_or(0);
    let status = if exit_code == 2 {
        RunStatus::ValidationFailed
    } else if exit_code != 0 {
        RunStatus::Failed
    } else {
        RunStatus::Success
    };
    let finished_at = now_rfc3339();
    let origin = if dev_override.is_some() {
        Origin::Dev
    } else {
        Origin::Unverified
    };
    write_provenance(
        &root,
        &run_dir,
        &run_id,
        "env-install",
        mode,
        &platform,
        status,
        exit_code,
        &started_at,
        &finished_at,
        origin,
        false,
        None,
        prov_tasks,
        Vec::new(),
        Vec::new(),
        env_bindings,
    );
    let counts = json!({
        "tasks": succeeded + failed,
        "succeeded": succeeded,
        "failed": failed,
        "skipped": 0,
        "cancelled": 0,
        "timedOut": 0
    });
    events.run_finished(status, exit_code, counts, &diagnostics, &run_id);
    events.write_events(&run_dir);
    let _ = lock_matches;
    if !flags.json {
        if let Some(e) = &failure {
            eprintln!(
                "polyorch env install: {}: {}",
                e.code(),
                e.diagnostic.message
            );
        } else {
            println!("ok");
        }
    }
    exit_code
}
