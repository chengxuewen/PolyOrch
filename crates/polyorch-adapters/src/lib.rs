//! Built-in build adapters (CMake, Cargo, process) and shared adapter contracts.
// Rich diagnostic objects are returned by value across the public contract.
#![allow(clippy::result_large_err)]

//!
//! The types in this crate are intentionally self-contained so that adapters can
//! be exercised against fake in-process harnesses without pulling in the core
//! scheduler. Errors carry the stable diagnostic object from the registry.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use polyorch_core::scheduler::{run_command_streaming, RunCommandOutcome, RunCommandSpec, Stream};
use serde::{Deserialize, Serialize};

pub mod cargo;
pub mod cmake;
pub mod device;
pub mod language;
pub mod process;

pub use cargo::{CargoAdapter, CargoSelector};
pub use cmake::{CmakeAdapter, CmakeSelector};
pub use language::{LanguageAdapter, LanguageKind, LanguageSelector};
pub use process::{
    ProcessAdapter, ProcessArtifact, ProcessArtifactSpec, ProcessManifest, ProcessVerb,
};

/// Built-in adapter/provider protocol revision used in lock identities.
pub const BUILTIN_CONTRACT: &str = "builtin-1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Face {
    Adapter,
    Environment,
    Dependency,
    Execution,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verb {
    Configure,
    Build,
    Test,
    Pack,
    Clean,
    Run,
    Install,
    Deploy,
}

impl Verb {
    pub fn as_str(self) -> &'static str {
        match self {
            Verb::Configure => "configure",
            Verb::Build => "build",
            Verb::Test => "test",
            Verb::Pack => "pack",
            Verb::Clean => "clean",
            Verb::Run => "run",
            Verb::Install => "install",
            Verb::Deploy => "deploy",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "configure" => Some(Verb::Configure),
            "build" => Some(Verb::Build),
            "test" => Some(Verb::Test),
            "pack" => Some(Verb::Pack),
            "clean" => Some(Verb::Clean),
            "run" => Some(Verb::Run),
            "install" => Some(Verb::Install),
            "deploy" => Some(Verb::Deploy),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContributionKind {
    EnvDelta,
    ToolchainFile,
    Prefix,
    LockIdentity,
    ContainerSpec,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityCard {
    pub face: Face,
    pub verbs: Vec<Verb>,
    pub readonly_probe: bool,
    pub probe_requires_configure: bool,
    pub supports_job_hint: bool,
    pub supports_cancel: bool,
    pub supports_events: bool,
    pub contribution_kinds: Vec<ContributionKind>,
    pub declares_outputs: bool,
    pub network_required: bool,
    pub protocol_contract: String,
    #[serde(default)]
    pub owns_dependencies: bool,
    /// Action prerequisite edges declared by the adapter (same-target verbs).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub prerequisites: BTreeMap<Verb, Vec<Verb>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Default,
    Locked,
    Frozen,
}

impl Mode {
    pub fn is_locked(self) -> bool {
        matches!(self, Mode::Locked | Mode::Frozen)
    }

    pub fn is_frozen(self) -> bool {
        matches!(self, Mode::Frozen)
    }
}

/// Execution context handed to an adapter.
///
/// `env` is the resolved provider environment delta (never an implicit copy of
/// the ambient host environment). `secrets` only contains allowlisted values.
#[derive(Debug, Clone)]
pub struct RunContext {
    pub mode: Mode,
    pub platform: String,
    pub workspace_root: PathBuf,
    pub state_dir: PathBuf,
    pub build_root: PathBuf,
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
    pub secrets: BTreeMap<String, String>,
    pub cancel: Option<Arc<AtomicBool>>,
    pub timeout: Option<Duration>,
    /// Explicit workspace-relative output directory for `pack` (optional).
    pub action_out_dir: Option<String>,
    /// Explicit workspace-relative local prefix for `install` (optional).
    pub install_prefix: Option<String>,
    /// Explicit replacement allowance for managed CMake/bundle installs.
    pub install_replace: bool,
    /// Resolved workspace-relative output directory of the `pack` prerequisite
    /// used by `install` (binding or CLI override; local only).
    pub pack_output: Option<String>,
    /// Explicit external destination for `deploy` (optional; never a secret value).
    pub deploy_destination: Option<String>,
    /// Verbatim arguments forwarded by `run` (no shell expansion).
    pub args: Vec<String>,
    /// Effective action/binding/toolchain/activation identity used for local
    /// cache invalidation (host-local only; never written into portable lock).
    pub context_identity: BTreeMap<String, String>,
}

impl RunContext {
    pub fn new(
        workspace_root: impl Into<PathBuf>,
        platform: impl Into<String>,
        mode: Mode,
    ) -> Self {
        let workspace_root = workspace_root.into();
        let state_dir = workspace_root.join(".polyorch");
        let build_root = state_dir.join("build");
        let cwd = workspace_root.clone();
        Self {
            mode,
            platform: platform.into(),
            workspace_root,
            state_dir,
            build_root,
            cwd,
            env: BTreeMap::new(),
            secrets: BTreeMap::new(),
            cancel: None,
            timeout: None,
            action_out_dir: None,
            install_prefix: None,
            install_replace: false,
            pack_output: None,
            deploy_destination: None,
            args: Vec::new(),
            context_identity: BTreeMap::new(),
        }
    }

    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }

    pub fn with_envs(mut self, env: BTreeMap<String, String>) -> Self {
        self.env.extend(env);
        self
    }

    pub fn with_secret(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.secrets.insert(key.into(), value.into());
        self
    }

    pub fn with_identity(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.context_identity.insert(key.into(), value.into());
        self
    }

    pub fn with_cancel(mut self, cancel: Arc<AtomicBool>) -> Self {
        self.cancel = Some(cancel);
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    pub fn with_action_out_dir(mut self, dir: impl Into<String>) -> Self {
        self.action_out_dir = Some(dir.into());
        self
    }

    pub fn with_install_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.install_prefix = Some(prefix.into());
        self
    }

    pub fn with_install_replace(mut self, replace: bool) -> Self {
        self.install_replace = replace;
        self
    }

    pub fn with_pack_output(mut self, output: impl Into<String>) -> Self {
        self.pack_output = Some(output.into());
        self
    }

    pub fn with_deploy_destination(mut self, destination: impl Into<String>) -> Self {
        self.deploy_destination = Some(destination.into());
        self
    }

    pub fn with_args(mut self, args: Vec<String>) -> Self {
        self.args = args;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub code: String,
    pub severity: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<serde_json::Value>,
}

impl Diagnostic {
    pub fn error(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            severity: "error".into(),
            message: message.into(),
            help: None,
            target: None,
            task: None,
            related: None,
            detail: None,
        }
    }

    pub fn warning(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            severity: "warning".into(),
            ..Self::error(code, message)
        }
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    pub fn with_target(mut self, target: impl Into<String>) -> Self {
        self.target = Some(target.into());
        self
    }

    pub fn with_detail(mut self, detail: serde_json::Value) -> Self {
        self.detail = Some(detail);
        self
    }
}

/// Adapter error carrying a stable diagnostic object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AdapterError {
    pub diagnostic: Diagnostic,
}

impl AdapterError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            diagnostic: Diagnostic::error(code, message),
        }
    }

    pub fn code(&self) -> &str {
        &self.diagnostic.code
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.diagnostic.help = Some(help.into());
        self
    }

    pub fn with_target(mut self, target: impl Into<String>) -> Self {
        self.diagnostic.target = Some(target.into());
        self
    }

    pub fn with_detail(mut self, detail: serde_json::Value) -> Self {
        self.diagnostic.detail = Some(detail);
        self
    }

    pub fn into_diagnostic(self) -> Diagnostic {
        self.diagnostic
    }
}

impl From<Diagnostic> for AdapterError {
    fn from(diagnostic: Diagnostic) -> Self {
        Self { diagnostic }
    }
}

impl fmt::Display for AdapterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.diagnostic.code, self.diagnostic.message)
    }
}

impl std::error::Error for AdapterError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactLocator {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native: Option<BTreeMap<String, String>>,
}

impl ArtifactLocator {
    pub fn workspace_relative(path: impl Into<String>) -> Result<Self, AdapterError> {
        let path = validate_workspace_rel(&path.into(), "artifact path")?;
        Ok(Self { path, native: None })
    }

    pub fn with_native(mut self, native: BTreeMap<String, String>) -> Self {
        self.native = Some(native);
        self
    }

    pub fn validate(&self) -> Result<(), AdapterError> {
        validate_workspace_rel(&self.path, "artifact path").map(|_| ())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterArtifact {
    pub id: String,
    pub kind: String,
    pub locator: ArtifactLocator,
}

impl AdapterArtifact {
    pub fn new(
        id: impl Into<String>,
        kind: impl Into<String>,
        path: impl Into<String>,
    ) -> Result<Self, AdapterError> {
        let id = id.into();
        if id.trim().is_empty() {
            return Err(AdapterError::new(
                "POLYORCH_ADAPTER_ARTIFACT_LOCATOR_INVALID",
                "artifact id must not be empty",
            ));
        }
        Ok(Self {
            id,
            kind: kind.into(),
            locator: ArtifactLocator::workspace_relative(path)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeLocation {
    pub path: String,
    pub line: u32,
    pub column: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_column: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeDiagnostic {
    pub source: String,
    pub severity: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rendered: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<NativeLocation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env_keys: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdapterPlan {
    pub target: String,
    pub verb: Verb,
    pub commands: Vec<CommandSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub default_members: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<String>,
    #[serde(default)]
    pub requires_configure: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProbeReport {
    pub target: String,
    pub adapter: String,
    pub manifest: String,
    #[serde(default)]
    pub requires_configure: bool,
    pub selector: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_identity: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub default_members: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artifacts: Vec<AdapterArtifact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<Diagnostic>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_api_query: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphNode {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub verbs: Vec<Verb>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdapterGraph {
    pub target: String,
    pub nodes: Vec<GraphNode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artifacts: Vec<AdapterArtifact>,
    #[serde(default)]
    pub requires_configure: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunOutcome {
    pub target: String,
    pub verb: Verb,
    pub success: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stdout: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stderr: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub logs: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<Diagnostic>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub compiler_diagnostics: Vec<NativeDiagnostic>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artifacts: Vec<AdapterArtifact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<String>,
}

/// Raw-byte chunk callback shape for live adapter streaming.
pub type AdapterStreamCallback<'a> = dyn FnMut(Stream, &[u8]) + 'a;

/// Run one adapter command via the scheduler streaming runner. Adapters only
/// forward raw byte chunks; framing/redaction remain the caller's policy.
pub(crate) fn run_streaming_command(
    program: &Path,
    args: &[String],
    cwd: &Path,
    env: &BTreeMap<String, String>,
    ctx: &RunContext,
    on_chunk: &mut AdapterStreamCallback<'_>,
) -> Result<RunCommandOutcome, polyorch_core::diag::PolyError> {
    let spec = RunCommandSpec {
        program: program.to_string_lossy().into_owned(),
        args: args.to_vec(),
        cwd: cwd.to_path_buf(),
        env: env.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        clear_env: true,
        timeout: ctx.timeout,
        kill_grace: polyorch_core::scheduler::DEFAULT_KILL_GRACE,
        output_limit: polyorch_core::scheduler::DEFAULT_OUTPUT_LIMIT,
    };
    run_command_streaming(&spec, ctx.cancel.as_deref(), |stream, chunk| {
        on_chunk(stream, chunk)
    })
}

/// Synchronous adapter contract. `plan` and `probe_readonly` must not execute
/// configure or write to the workspace.
pub trait BuildAdapter {
    fn adapter(&self) -> &str;
    fn target(&self) -> &str;
    fn capability(&self) -> CapabilityCard;
    fn prerequisites(&self, verb: Verb) -> Vec<Verb> {
        self.capability()
            .prerequisites
            .get(&verb)
            .cloned()
            .unwrap_or_default()
    }
    fn probe_readonly(&self, ctx: &RunContext) -> Result<ProbeReport, AdapterError>;
    fn probe_configure(&self, ctx: &RunContext) -> Result<ProbeReport, AdapterError>;
    fn graph(&self, ctx: &RunContext) -> Result<AdapterGraph, AdapterError>;
    fn plan(&self, ctx: &RunContext, verb: Verb) -> Result<AdapterPlan, AdapterError>;
    fn run(&self, ctx: &RunContext, verb: Verb) -> Result<RunOutcome, AdapterError>;
    /// Streaming variant for external command adapters. The default delegates
    /// to `run` so legacy/custom adapters remain compatible.
    fn run_streaming(
        &self,
        ctx: &RunContext,
        verb: Verb,
        on_chunk: &mut AdapterStreamCallback<'_>,
    ) -> Result<RunOutcome, AdapterError> {
        let _ = on_chunk;
        self.run(ctx, verb)
    }
    fn artifacts(&self, ctx: &RunContext) -> Result<Vec<AdapterArtifact>, AdapterError>;
}

/// Validate and normalize a workspace-relative path (forward-slash form).
pub(crate) fn validate_workspace_rel(path: &str, field: &str) -> Result<String, AdapterError> {
    if path.is_empty() || path.contains('\0') {
        return Err(AdapterError::new(
            "POLYORCH_ADAPTER_ARTIFACT_LOCATOR_INVALID",
            format!("{field} must be a non-empty workspace-relative path"),
        ));
    }
    if path.starts_with('/') || path.starts_with('\\') || Path::new(path).is_absolute() {
        return Err(AdapterError::new(
            "POLYORCH_ADAPTER_ARTIFACT_LOCATOR_INVALID",
            format!("{field} `{path}` must be workspace-relative"),
        ));
    }
    let normalized = path.replace('\\', "/");
    let mut parts = Vec::new();
    for (index, part) in normalized.split('/').enumerate() {
        match part {
            "" | "." => {}
            ".." => {
                return Err(AdapterError::new(
                    "POLYORCH_ADAPTER_ARTIFACT_LOCATOR_INVALID",
                    format!("{field} `{path}` escapes the workspace"),
                ));
            }
            value if index == 0 && value.contains(':') => {
                return Err(AdapterError::new(
                    "POLYORCH_ADAPTER_ARTIFACT_LOCATOR_INVALID",
                    format!("{field} `{path}` must be workspace-relative"),
                ));
            }
            value => parts.push(value),
        }
    }
    if parts.is_empty() {
        return Ok(".".to_string());
    }
    Ok(parts.join("/"))
}

/// Resolve a workspace-relative path without touching the filesystem.
pub(crate) fn resolve_workspace_rel(
    workspace_root: &Path,
    path: &str,
    field: &str,
    code: &str,
) -> Result<PathBuf, AdapterError> {
    let normalized = validate_workspace_rel(path, field)
        .map_err(|err| AdapterError::new(code, err.diagnostic.message))?;
    let root = lexical_normalize(workspace_root);
    let resolved = lexical_normalize(&root.join(&normalized));
    if !resolved.starts_with(&root) {
        return Err(AdapterError::new(
            code,
            format!("{field} `{path}` escapes the workspace"),
        ));
    }
    Ok(resolved)
}

/// Lexically normalize `.` and `..` components without touching the filesystem.
pub(crate) fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Absolute lexical form of the workspace root.
pub(crate) fn absolute_workspace_root(workspace_root: &Path) -> PathBuf {
    let absolute = if workspace_root.is_absolute() {
        workspace_root.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(workspace_root)
    };
    lexical_normalize(&absolute)
}

/// Express an absolute path relative to the workspace using `/` separators.
pub(crate) fn workspace_relative_path(
    workspace_root: &Path,
    path: &Path,
    code: &str,
) -> Result<String, AdapterError> {
    let root = absolute_workspace_root(workspace_root);
    let normalized = if path.is_absolute() {
        lexical_normalize(path)
    } else {
        lexical_normalize(&root.join(path))
    };
    let relative = normalized.strip_prefix(&root).map_err(|_| {
        AdapterError::new(
            code,
            format!("path `{}` is outside the workspace", normalized.display()),
        )
    })?;
    let mut parts = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(value) => parts.push(value.to_string_lossy().into_owned()),
            Component::CurDir => {}
            _ => {
                return Err(AdapterError::new(
                    code,
                    format!("path `{}` escapes the workspace", normalized.display()),
                ));
            }
        }
    }
    if parts.is_empty() {
        Ok(".".to_string())
    } else {
        Ok(parts.join("/"))
    }
}

/// Child command environment: resolved provider delta plus only host path
/// location defaults (HOME/TMPDIR). Host PATH/CARGO_HOME/RUSTUP_HOME are never
/// injected; the `system` provider contributes them explicitly.
pub(crate) fn command_env(ctx: &RunContext) -> BTreeMap<String, String> {
    let mut env = ctx.env.clone();
    for key in ["HOME", "TMPDIR"] {
        if !env.contains_key(key) {
            if let Ok(value) = std::env::var(key) {
                env.insert(key.to_string(), value);
            }
        }
    }
    if let Some(out_dir) = &ctx.action_out_dir {
        env.insert("POLYORCH_ACTION_OUT_DIR".to_string(), out_dir.clone());
    }
    if let Some(prefix) = &ctx.install_prefix {
        env.insert("POLYORCH_INSTALL_PREFIX".to_string(), prefix.clone());
    }
    if let Some(destination) = &ctx.deploy_destination {
        env.insert(
            "POLYORCH_DEPLOY_DESTINATION".to_string(),
            destination.clone(),
        );
    }
    env
}

/// Resolve a program name against the clean child environment PATH (never the
/// parent process PATH). Explicit paths are returned unchanged.
pub(crate) fn resolve_program(
    program: &str,
    env: &BTreeMap<String, String>,
    cwd: &Path,
    failure_code: &str,
) -> Result<PathBuf, AdapterError> {
    if program.contains('/') {
        return Ok(PathBuf::from(program));
    }
    let path_var = env.get("PATH").ok_or_else(|| {
        AdapterError::new(
            failure_code,
            format!("cannot resolve `{program}`: PATH is not present in the command environment"),
        )
    })?;
    for dir in path_var.split(':') {
        if dir.is_empty() {
            continue;
        }
        let candidate = Path::new(dir).join(program);
        let candidate = if candidate.is_absolute() {
            candidate
        } else {
            lexical_normalize(&cwd.join(&candidate))
        };
        if is_executable_file(&candidate) {
            return Ok(candidate);
        }
    }
    Err(AdapterError::new(
        failure_code,
        format!("`{program}` was not found on PATH"),
    ))
}

fn is_executable_file(path: &Path) -> bool {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => {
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
        _ => false,
    }
}

pub(crate) fn mode_env_keys(env: &BTreeMap<String, String>) -> Vec<String> {
    env.keys().cloned().collect()
}

pub(crate) fn redact_secrets(text: &str, secrets: &BTreeMap<String, String>) -> String {
    let mut redacted = text.to_string();
    for (name, value) in secrets {
        if !value.is_empty() {
            redacted = redacted.replace(value, &format!("<redacted:{name}>"));
        }
    }
    redacted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_command_env_and_program_resolution() {
        let workspace =
            std::env::temp_dir().join(format!("polyorch-adapter-clean-env-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&workspace);
        std::fs::create_dir_all(&workspace).unwrap();
        let bin = workspace.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let tool = bin.join("clean-only-tool");
        std::fs::write(&tool, "#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let ctx = RunContext::new(&workspace, "linux-x64", Mode::Default)
            .with_env("PATH", bin.to_string_lossy().into_owned());
        let env = command_env(&ctx);
        assert!(env.contains_key("PATH"));
        assert!(!env.contains_key("CARGO_HOME"));
        assert!(!env.contains_key("RUSTUP_HOME"));
        let program = resolve_program("clean-only-tool", &env, &workspace, "TEST_CODE")
            .expect("resolved from clean PATH");
        assert_eq!(program, tool);
        assert!(resolve_program("host-only-tool", &env, &workspace, "TEST_CODE").is_err());
        let _ = std::fs::remove_dir_all(&workspace);
    }

    #[test]
    fn workspace_relative_paths_reject_escapes_and_absolute_paths() {
        assert_eq!(validate_workspace_rel("a/./b", "p").unwrap(), "a/b");
        assert_eq!(validate_workspace_rel(".", "p").unwrap(), ".");
        assert!(validate_workspace_rel("../x", "p").is_err());
        assert!(validate_workspace_rel("/abs", "p").is_err());
        assert!(validate_workspace_rel("C:/abs", "p").is_err());
        assert_eq!(
            ArtifactLocator::workspace_relative(".polyorch/build/x")
                .unwrap()
                .path,
            ".polyorch/build/x"
        );
    }

    #[test]
    fn artifacts_validate_workspace_relative_locators() {
        let ok = AdapterArtifact::new("lib", "library", ".polyorch/build/libengine.so").unwrap();
        assert_eq!(ok.locator.path, ".polyorch/build/libengine.so");
        assert!(AdapterArtifact::new("lib", "library", "../outside").is_err());
        assert!(AdapterArtifact::new("", "library", "inside").is_err());
    }

    #[test]
    fn secrets_are_redacted_from_logs() {
        let mut secrets = BTreeMap::new();
        secrets.insert("TOKEN".to_string(), "supersecret".to_string());
        assert_eq!(
            redact_secrets("value=supersecret!", &secrets),
            "value=<redacted:TOKEN>!"
        );
    }
}
