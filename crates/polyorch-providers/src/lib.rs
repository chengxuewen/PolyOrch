//! Built-in environment providers (Pixi and explicit system) plus the typed
//! provider contribution protocol.
// Rich diagnostic objects are returned by value across the public contract.
#![allow(clippy::result_large_err)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::json;

pub mod conan;
pub mod conda;
pub mod dependency;
pub mod execution;
pub mod pixi;
pub mod system;
pub mod vcpkg;

pub use conan::ConanProvider;
pub use conda::CondaProvider;
pub use dependency::{DependencyProvider, ProviderExplanation, ResolvedDependencies};
pub use execution::{ContainerProvider, ExecInvocation, ExecRequest, ExecutionProvider};
pub use pixi::{PixiConfig, PixiProvider};
pub use system::SystemProvider;
pub use vcpkg::VcpkgProvider;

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
    Build,
    Test,
    Pack,
    Clean,
    Run,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolSource {
    System,
    Toolchain { binding: String },
    Managed { path: PathBuf, version: String },
}

type ProviderLogFn = dyn Fn(&str, &str) + Send + Sync;

#[derive(Clone)]
pub struct ProviderLogSink(Arc<ProviderLogFn>);

impl fmt::Debug for ProviderLogSink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ProviderLogSink(..)")
    }
}

impl ProviderLogSink {
    pub fn new(f: impl Fn(&str, &str) + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }

    pub fn emit(&self, stream: &str, text: &str) {
        (self.0)(stream, text);
    }
}

#[derive(Debug, Clone)]
pub struct RunContext {
    pub mode: Mode,
    pub platform: String,
    pub workspace_root: PathBuf,
    pub state_dir: PathBuf,
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
    pub tool_source: Option<ToolSource>,
    pub toolchain_id: Option<String>,
    pub env_fingerprint: Option<String>,
    pub log_sink: Option<ProviderLogSink>,
}

impl PartialEq for RunContext {
    fn eq(&self, other: &Self) -> bool {
        self.mode == other.mode
            && self.platform == other.platform
            && self.workspace_root == other.workspace_root
            && self.state_dir == other.state_dir
            && self.cwd == other.cwd
            && self.env == other.env
            && self.tool_source == other.tool_source
            && self.toolchain_id == other.toolchain_id
            && self.env_fingerprint == other.env_fingerprint
    }
}

impl Eq for RunContext {}

impl RunContext {
    pub fn new(
        workspace_root: impl Into<PathBuf>,
        platform: impl Into<String>,
        mode: Mode,
    ) -> Self {
        let workspace_root = workspace_root.into();
        let state_dir = workspace_root.join(".polyorch");
        let cwd = workspace_root.clone();
        Self {
            mode,
            platform: platform.into(),
            workspace_root,
            state_dir,
            cwd,
            env: BTreeMap::new(),
            tool_source: None,
            toolchain_id: None,
            env_fingerprint: None,
            log_sink: None,
        }
    }

    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }

    pub fn with_tool_source(mut self, source: ToolSource) -> Self {
        self.tool_source = Some(source);
        self
    }

    pub fn with_toolchain_id(mut self, id: impl Into<String>) -> Self {
        self.toolchain_id = Some(id.into());
        self
    }

    pub fn with_env_fingerprint(mut self, fingerprint: impl Into<String>) -> Self {
        self.env_fingerprint = Some(fingerprint.into());
        self
    }

    pub fn with_log_sink(mut self, sink: ProviderLogSink) -> Self {
        self.log_sink = Some(sink);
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

    pub fn with_detail(mut self, detail: serde_json::Value) -> Self {
        self.detail = Some(detail);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProviderError {
    pub diagnostic: Diagnostic,
}

impl ProviderError {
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

    pub fn with_detail(mut self, detail: serde_json::Value) -> Self {
        self.diagnostic.detail = Some(detail);
        self
    }

    pub fn into_diagnostic(self) -> Diagnostic {
        self.diagnostic
    }
}

impl From<Diagnostic> for ProviderError {
    fn from(diagnostic: Diagnostic) -> Self {
        Self { diagnostic }
    }
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.diagnostic.code, self.diagnostic.message)
    }
}

impl std::error::Error for ProviderError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerSpec {
    pub image: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mounts: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProviderContribution {
    EnvDelta {
        provider: String,
        env: BTreeMap<String, String>,
    },
    ToolchainFile {
        provider: String,
        path: String,
    },
    Prefix {
        provider: String,
        path: String,
    },
    LockIdentity {
        provider: String,
        identity: serde_json::Value,
    },
    ContainerSpec {
        provider: String,
        spec: ContainerSpec,
    },
}

impl ProviderContribution {
    pub fn provider(&self) -> &str {
        match self {
            ProviderContribution::EnvDelta { provider, .. }
            | ProviderContribution::ToolchainFile { provider, .. }
            | ProviderContribution::Prefix { provider, .. }
            | ProviderContribution::LockIdentity { provider, .. }
            | ProviderContribution::ContainerSpec { provider, .. } => provider,
        }
    }

    pub fn validate(&self) -> Result<(), ProviderError> {
        let valid = match self {
            ProviderContribution::EnvDelta { provider, env } => {
                !provider.is_empty()
                    && env
                        .iter()
                        .all(|(key, value)| is_env_name(key) && !value.contains('\0'))
            }
            ProviderContribution::ToolchainFile { provider, path } => {
                !provider.is_empty() && !path.is_empty() && !path.contains('\0')
            }
            ProviderContribution::Prefix { provider, path } => {
                !provider.is_empty() && !path.is_empty() && !path.contains('\0')
            }
            ProviderContribution::LockIdentity { provider, .. } => !provider.is_empty(),
            ProviderContribution::ContainerSpec { provider, spec } => {
                !provider.is_empty() && !spec.image.is_empty() && !spec.image.contains('\0')
            }
        };
        if !valid {
            return Err(ProviderError::new(
                "POLYORCH_PROVIDER_CONTRIBUTION_CONFLICT",
                "provider contribution is invalid or empty",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct MergedContributions {
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub toolchain_files: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prefixes: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub lock_identities: BTreeMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub container_specs: BTreeMap<String, ContainerSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contributors: Vec<String>,
}

/// Merge provider contributions deterministically. Conflicting values for the
/// same key fail with `POLYORCH_PROVIDER_CONTRIBUTION_CONFLICT`; nothing is
/// silently overwritten.
pub fn merge_contributions(
    contributions: &[ProviderContribution],
) -> Result<MergedContributions, ProviderError> {
    let mut merged = MergedContributions::default();
    let mut env_origin: BTreeMap<String, String> = BTreeMap::new();
    let mut toolchain_origin: Option<(String, String)> = None;
    let mut prefixes = BTreeSet::new();
    let mut contributors = BTreeSet::new();
    for contribution in contributions {
        contribution.validate()?;
        contributors.insert(contribution.provider().to_string());
        match contribution {
            ProviderContribution::EnvDelta { provider, env } => {
                for (key, value) in env {
                    if let Some(existing) = merged.env.get(key) {
                        if existing != value {
                            return Err(conflict(
                                "env_delta",
                                key,
                                existing,
                                value,
                                env_origin.get(key).map(String::as_str).unwrap_or(provider),
                                provider,
                            ));
                        }
                    } else {
                        merged.env.insert(key.clone(), value.clone());
                        env_origin.insert(key.clone(), provider.clone());
                    }
                }
            }
            ProviderContribution::ToolchainFile { provider, path } => {
                if let Some((existing, existing_provider)) = &toolchain_origin {
                    if existing != path {
                        return Err(conflict(
                            "toolchain_file",
                            "toolchain_file",
                            existing,
                            path,
                            existing_provider,
                            provider,
                        ));
                    }
                } else {
                    toolchain_origin = Some((path.clone(), provider.clone()));
                    merged.toolchain_files.push(path.clone());
                }
            }
            ProviderContribution::Prefix { path, .. } => {
                if prefixes.insert(path.clone()) {
                    merged.prefixes.push(path.clone());
                }
            }
            ProviderContribution::LockIdentity { provider, identity } => {
                if let Some(existing) = merged.lock_identities.get(provider) {
                    if existing != identity {
                        return Err(conflict(
                            "lock_identity",
                            provider,
                            &existing.to_string(),
                            &identity.to_string(),
                            provider,
                            provider,
                        ));
                    }
                } else {
                    merged
                        .lock_identities
                        .insert(provider.clone(), identity.clone());
                }
            }
            ProviderContribution::ContainerSpec { provider, spec } => {
                if let Some(existing) = merged.container_specs.get(provider) {
                    if existing != spec {
                        return Err(conflict(
                            "container_spec",
                            provider,
                            &format!("{existing:?}"),
                            &format!("{spec:?}"),
                            provider,
                            provider,
                        ));
                    }
                } else {
                    merged
                        .container_specs
                        .insert(provider.clone(), spec.clone());
                }
            }
        }
    }
    merged.prefixes.sort();
    merged.contributors = contributors.into_iter().collect();
    Ok(merged)
}

fn conflict(
    kind: &str,
    key: &str,
    existing: &str,
    incoming: &str,
    existing_provider: &str,
    incoming_provider: &str,
) -> ProviderError {
    ProviderError::new(
        "POLYORCH_PROVIDER_CONTRIBUTION_CONFLICT",
        format!(
            "conflicting provider contribution for {kind} `{key}`: `{existing_provider}`={existing} vs `{incoming_provider}`={incoming}"
        ),
    )
    .with_detail(json!({
        "kind": kind,
        "key": key,
        "existing": existing,
        "existing_provider": existing_provider,
        "incoming": incoming,
        "incoming_provider": incoming_provider,
    }))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderProbe {
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lockfile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contributions: Vec<ProviderContribution>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_identity: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedTool {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedEnvironment {
    pub provider: String,
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ResolvedTool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contributions: Vec<ProviderContribution>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LockIdentity {
    pub provider: String,
    pub identity: serde_json::Value,
    pub locked: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterializeOutcome {
    pub provider: String,
    pub success: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub logs: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<Diagnostic>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contributions: Vec<ProviderContribution>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerifyOutcome {
    pub provider: String,
    pub verified: bool,
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contributions: Vec<ProviderContribution>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderMetadata {
    pub provider: String,
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lockfile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ResolvedTool>,
}

pub trait EnvironmentProvider {
    fn id(&self) -> &str;
    fn capability(&self) -> CapabilityCard;
    fn probe_readonly(&self, ctx: &RunContext) -> Result<ProviderProbe, ProviderError>;
    fn resolve(&self, ctx: &RunContext) -> Result<ResolvedEnvironment, ProviderError>;
    fn lock_identity(&self, ctx: &RunContext) -> Result<LockIdentity, ProviderError>;
    fn materialize_locked(&self, ctx: &RunContext) -> Result<MaterializeOutcome, ProviderError>;
    fn verify_locked(&self, ctx: &RunContext) -> Result<VerifyOutcome, ProviderError>;
    fn metadata(&self, ctx: &RunContext) -> Result<ProviderMetadata, ProviderError>;
}

pub(crate) fn validate_workspace_rel(path: &str, field: &str) -> Result<String, ProviderError> {
    if path.is_empty() || path.contains('\0') {
        return Err(ProviderError::new(
            "POLYORCH_CONFIG_INVALID_PATH",
            format!("{field} must be a non-empty workspace-relative path"),
        ));
    }
    if path.starts_with('/') || path.starts_with('\\') || Path::new(path).is_absolute() {
        return Err(ProviderError::new(
            "POLYORCH_CONFIG_INVALID_PATH",
            format!("{field} `{path}` must be workspace-relative"),
        ));
    }
    let normalized = path.replace('\\', "/");
    let mut parts = Vec::new();
    for (index, part) in normalized.split('/').enumerate() {
        match part {
            "" | "." => {}
            ".." => {
                return Err(ProviderError::new(
                    "POLYORCH_CONFIG_INVALID_PATH",
                    format!("{field} `{path}` escapes the workspace"),
                ));
            }
            value if index == 0 && value.contains(':') => {
                return Err(ProviderError::new(
                    "POLYORCH_CONFIG_INVALID_PATH",
                    format!("{field} `{path}` must be workspace-relative"),
                ));
            }
            value => parts.push(value),
        }
    }
    if parts.is_empty() {
        Ok(".".to_string())
    } else {
        Ok(parts.join("/"))
    }
}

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

pub(crate) fn resolve_workspace_rel(
    workspace_root: &Path,
    path: &str,
    field: &str,
) -> Result<PathBuf, ProviderError> {
    let normalized = validate_workspace_rel(path, field)?;
    let root = absolute_workspace_root(workspace_root);
    Ok(lexical_normalize(&root.join(normalized)))
}

/// Spawn a command, retrying brief `ETXTBSY` races when a freshly written
/// executable script is still being closed by a concurrent process.
pub(crate) fn output_with_retry(
    command: &mut std::process::Command,
) -> std::io::Result<std::process::Output> {
    let mut attempt = 0;
    loop {
        match command.output() {
            Err(error) if error.raw_os_error() == Some(26) && attempt < 5 => {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(10 * attempt));
            }
            other => return other,
        }
    }
}

pub(crate) fn output_streamed_with_retry(
    command: &mut Command,
    ctx: &RunContext,
) -> std::io::Result<Output> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut attempt = 0;
    let mut child = loop {
        match command.spawn() {
            Err(error) if error.raw_os_error() == Some(26) && attempt < 5 => {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(10 * attempt));
            }
            other => break other?,
        }
    };
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| std::io::Error::other("streamed stdout pipe missing"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| std::io::Error::other("streamed stderr pipe missing"))?;
    let sink_out = ctx.log_sink.clone();
    let sink_err = ctx.log_sink.clone();
    let out_handle = std::thread::spawn(move || read_stream_lines(stdout, "stdout", sink_out));
    let err_handle = std::thread::spawn(move || read_stream_lines(stderr, "stderr", sink_err));
    let status = child.wait()?;
    let stdout = out_handle.join().unwrap_or_default();
    let stderr = err_handle.join().unwrap_or_default();
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

fn read_stream_lines<R: std::io::Read>(
    reader: R,
    stream: &'static str,
    sink: Option<ProviderLogSink>,
) -> Vec<u8> {
    let mut reader = BufReader::new(reader);
    let mut out = Vec::new();
    loop {
        let mut line = Vec::new();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) => break,
            Ok(_) => {
                out.extend_from_slice(&line);
                if let Some(sink) = &sink {
                    sink.emit(stream, &String::from_utf8_lossy(&line));
                }
            }
            Err(_) => break,
        }
    }
    out
}

pub(crate) fn command_env(ctx: &RunContext) -> BTreeMap<String, String> {
    let mut env = ctx.env.clone();
    for key in ["PATH", "HOME", "TMPDIR", "CARGO_HOME", "RUSTUP_HOME"] {
        if !env.contains_key(key) {
            if let Ok(value) = std::env::var(key) {
                env.insert(key.to_string(), value);
            }
        }
    }
    env
}

pub(crate) fn is_env_name(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first == '_' || first.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
}

/// Bounded command execution with ETXTBSY retry; kills the child process group on timeout.
pub(crate) fn output_bounded(
    command: &mut std::process::Command,
    timeout: Duration,
) -> Result<Output, std::io::Error> {
    use std::io::Read;
    use std::sync::mpsc;
    use std::thread::JoinHandle;

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut attempt = 0;
    let mut child = loop {
        match command.spawn() {
            Err(error) if error.raw_os_error() == Some(26) && attempt < 5 => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(10 * attempt));
            }
            other => break other?,
        }
    };
    let pid = child.id();
    let mut stdout_pipe = child.stdout.take().expect("piped stdout");
    let mut stderr_pipe = child.stderr.take().expect("piped stderr");
    let (out_tx, out_rx) = mpsc::channel();
    let (err_tx, err_rx) = mpsc::channel();
    let out_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout_pipe.read_to_end(&mut buf);
        let _ = out_tx.send(buf);
    });
    let err_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr_pipe.read_to_end(&mut buf);
        let _ = err_tx.send(buf);
    });
    let kill_group = || {
        #[cfg(unix)]
        unsafe {
            libc::kill(-(pid as libc::pid_t), libc::SIGKILL);
        }
        #[cfg(not(unix))]
        let _ = pid;
    };
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                kill_group();
                break Some(status);
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    kill_group();
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => {
                kill_group();
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        }
    };
    fn drain(
        rx: mpsc::Receiver<Vec<u8>>,
        handle: JoinHandle<()>,
        wait: Duration,
    ) -> Option<Vec<u8>> {
        match rx.recv_timeout(wait) {
            Ok(buf) => {
                let _ = handle.join();
                Some(buf)
            }
            Err(_) => {
                drop(handle);
                None
            }
        }
    }
    let drain_wait = Duration::from_millis(500);
    let stdout = drain(out_rx, out_handle, drain_wait);
    let stderr = drain(err_rx, err_handle, drain_wait);
    match status {
        Some(status) => match (stdout, stderr) {
            (Some(stdout), Some(stderr)) => Ok(Output {
                status,
                stdout,
                stderr,
            }),
            _ => Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "command descendants kept output pipes open",
            )),
        },
        None => Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "command timed out",
        )),
    }
}

/// Safe activation environment keys propagated from pixi/conda into the clean
/// target/task environment. PATH is always the provider prefix/bin.
pub(crate) fn activation_allowed_key(key: &str) -> bool {
    matches!(
        key,
        "PIXI_ENVIRONMENT_NAME"
            | "CC"
            | "CXX"
            | "AR"
            | "AS"
            | "LD"
            | "NM"
            | "OBJCOPY"
            | "OBJDUMP"
            | "RANLIB"
            | "STRIP"
            | "CFLAGS"
            | "CXXFLAGS"
            | "CPPFLAGS"
            | "LDFLAGS"
            | "CMAKE_ARGS"
            | "CMAKE_PREFIX_PATH"
            | "PKG_CONFIG_PATH"
            | "SDKROOT"
            | "VCPKG_ROOT"
            | "VCPKG_DOWNLOADS"
            | "VCPKG_DEFAULT_BINARY_CACHE"
            | "CONAN_HOME"
    ) || key.starts_with("CONDA_")
        || key.starts_with("DOTNET_")
        || (key.starts_with("CARGO_TARGET_") && key.ends_with("_LINKER"))
}

/// Keep only activation PATH entries located inside the provider prefix.
/// Host PATH entries are always dropped; the provider prefix/bin is added by
/// the contribution builder first.
pub(crate) fn filter_activation_path(raw_path: &str, prefix_abs: &Path) -> Vec<String> {
    let prefix = lexical_normalize(prefix_abs);
    let mut out = Vec::new();
    for entry in raw_path.split(':') {
        if entry.is_empty() {
            continue;
        }
        let candidate = Path::new(entry);
        if !candidate.is_absolute() {
            continue;
        }
        let normalized = lexical_normalize(candidate);
        if !normalized.starts_with(&prefix) {
            continue;
        }
        let text = normalized.to_string_lossy().into_owned();
        if !out.contains(&text) {
            out.push(text);
        }
    }
    out
}

pub(crate) fn filter_activation_env(raw: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    raw.iter()
        .filter(|(key, _)| activation_allowed_key(key))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

pub(crate) struct ActivationCacheKey<'a> {
    pub provider: &'a str,
    pub manifest: &'a str,
    pub lockfile: Option<&'a str>,
    pub environment: &'a str,
    pub manifest_digest: &'a str,
    pub lock_digest: Option<&'a str>,
}

pub(crate) fn activation_cache_path(root: &Path, key: &ActivationCacheKey<'_>) -> PathBuf {
    let joined = format!(
        "{}\n{}\n{}\n{}\n{}\n{}\n",
        key.provider,
        key.manifest,
        key.lockfile.unwrap_or(""),
        key.environment,
        key.manifest_digest,
        key.lock_digest.unwrap_or(""),
    );
    let digest = polyorch_core::digest::digest_bytes(joined.as_bytes());
    let hex: String = digest
        .strip_prefix("sha256:")
        .unwrap_or(&digest)
        .chars()
        .filter(|ch| ch.is_ascii_hexdigit())
        .collect();
    root.join(".polyorch")
        .join("env-activation")
        .join(format!("{}-{hex}.json", key.provider))
}

pub(crate) fn write_activation_cache(
    root: &Path,
    key: &ActivationCacheKey<'_>,
    vars: &BTreeMap<String, String>,
    err_code: &str,
) -> Result<(), ProviderError> {
    let path = activation_cache_path(root, key);
    let dir = path.parent().expect("cache path has parent");
    fs::create_dir_all(dir).map_err(|error| {
        ProviderError::new(
            err_code,
            format!("cannot create activation cache directory: {error}"),
        )
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|error| {
            ProviderError::new(
                err_code,
                format!("cannot restrict activation cache directory: {error}"),
            )
        })?;
    }
    let value = json!({
        "schemaVersion": 1,
        "provider": key.provider,
        "manifest": key.manifest,
        "lockfile": key.lockfile,
        "environment": key.environment,
        "manifestDigest": key.manifest_digest,
        "lockDigest": key.lock_digest,
        "environmentVariables": vars,
    });
    let data = serde_json::to_vec_pretty(&value).map_err(|error| {
        ProviderError::new(
            err_code,
            format!("cannot serialize activation cache: {error}"),
        )
    })?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("activation.json");
    let temp = dir.join(format!(".{file_name}.tmp.{}", std::process::id()));
    let _ = fs::remove_file(&temp);
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&temp).map_err(|error| {
        ProviderError::new(
            err_code,
            format!("cannot create activation cache file: {error}"),
        )
    })?;
    let write_result = file.write_all(&data).and_then(|()| file.sync_all());
    drop(file);
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp);
        return Err(ProviderError::new(
            err_code,
            format!("cannot write activation cache file: {error}"),
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&temp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&temp, &path).map_err(|error| {
        let _ = fs::remove_file(&temp);
        ProviderError::new(
            err_code,
            format!("cannot install activation cache file: {error}"),
        )
    })?;
    Ok(())
}

pub(crate) fn read_activation_cache(
    root: &Path,
    prefix_abs: &Path,
    key: &ActivationCacheKey<'_>,
    err_code: &str,
) -> Result<Option<BTreeMap<String, String>>, ProviderError> {
    let path = activation_cache_path(root, key);
    let data = match fs::read(&path) {
        Ok(data) => data,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(ProviderError::new(
                err_code,
                format!("cannot read activation cache: {error}"),
            )
            .with_help("Re-materialize the environment in default/`--locked` mode."))
        }
    };
    let corrupted = |message: &str| {
        ProviderError::new(err_code, format!("activation cache is invalid: {message}"))
            .with_help("Re-materialize the environment in default/`--locked` mode.")
    };
    let value: serde_json::Value =
        serde_json::from_slice(&data).map_err(|error| corrupted(&error.to_string()))?;
    if value
        .get("schemaVersion")
        .and_then(serde_json::Value::as_u64)
        != Some(1)
    {
        return Err(corrupted("unsupported schemaVersion"));
    }
    let string_field = |name: &str| value.get(name).and_then(serde_json::Value::as_str);
    if string_field("provider") != Some(key.provider)
        || string_field("manifest") != Some(key.manifest)
        || string_field("environment") != Some(key.environment)
        || string_field("manifestDigest") != Some(key.manifest_digest)
    {
        return Err(corrupted(
            "cache identity does not match manifest/lock digest",
        ));
    }
    let lockfile_value = value.get("lockfile").and_then(serde_json::Value::as_str);
    if lockfile_value != key.lockfile {
        return Err(corrupted("cache lockfile does not match"));
    }
    let lock_digest_value = value.get("lockDigest").and_then(serde_json::Value::as_str);
    if lock_digest_value != key.lock_digest {
        return Err(corrupted("cache lock digest does not match"));
    }
    let vars = value
        .get("environmentVariables")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| corrupted("missing environmentVariables object"))?;
    let mut out = BTreeMap::new();
    for (name, value) in vars {
        if !is_env_name(name) {
            return Err(corrupted("invalid environment variable name"));
        }
        let text = value
            .as_str()
            .ok_or_else(|| corrupted("environment variable value is not a string"))?;
        if text.contains('\0') {
            return Err(corrupted("environment variable value contains NUL"));
        }
        if name == "PATH" {
            let prefix = lexical_normalize(prefix_abs);
            for entry in text.split(':').filter(|entry| !entry.is_empty()) {
                let candidate = Path::new(entry);
                if !candidate.is_absolute() || !lexical_normalize(candidate).starts_with(&prefix) {
                    return Err(corrupted(
                        "cached PATH entry is outside the provider prefix",
                    ));
                }
            }
        } else if !activation_allowed_key(name) {
            return Err(corrupted(
                "cached environment variable is not an activation-safe key",
            ));
        }
        out.insert(name.clone(), text.to_string());
    }
    Ok(Some(out))
}

/// Read-only doctor helper: return activation PATH directories inside the provider prefix
/// from the matching materialization cache, or empty when absent/corrupt (fall back to bin).
pub fn activation_path_dirs(
    workspace_root: &Path,
    provider: &str,
    manifest: &str,
    lockfile: Option<&str>,
    environment: &str,
) -> Vec<String> {
    let root = absolute_workspace_root(workspace_root);
    let (prefix_rel, err_code) = match provider {
        "pixi" => (
            format!(".pixi/envs/{environment}"),
            "POLYORCH_PROVIDER_PIXI_VERIFY_FAILED",
        ),
        "conda" => (
            format!(".polyorch/envs/conda/{environment}"),
            "POLYORCH_PROVIDER_CONDA_VERIFY_FAILED",
        ),
        _ => return Vec::new(),
    };
    let prefix_abs = root.join(prefix_rel);
    let Ok(manifest_bytes) = fs::read(root.join(manifest)) else {
        return Vec::new();
    };
    let manifest_digest = polyorch_core::digest::digest_bytes(&manifest_bytes);
    let lock_digest = match lockfile {
        Some(rel) => match fs::read(root.join(rel)) {
            Ok(bytes) => Some(polyorch_core::digest::digest_bytes(&bytes)),
            Err(_) => return Vec::new(),
        },
        None => None,
    };
    let key = ActivationCacheKey {
        provider,
        manifest,
        lockfile,
        environment,
        manifest_digest: &manifest_digest,
        lock_digest: lock_digest.as_deref(),
    };
    match read_activation_cache(&root, &prefix_abs, &key, err_code) {
        Ok(Some(vars)) => vars
            .get("PATH")
            .map(|raw| filter_activation_path(raw, &prefix_abs))
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_bounded_kills_process_group_and_does_not_hang_on_descendants() {
        let mut command = std::process::Command::new("/bin/sh");
        command.args(["-c", "sleep 30 & sleep 30"]);
        let started = Instant::now();
        let error =
            output_bounded(&mut command, Duration::from_millis(150)).expect_err("timeout expected");
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn workspace_relative_paths_are_confined() {
        assert_eq!(
            validate_workspace_rel("pixi.toml", "manifest").unwrap(),
            "pixi.toml"
        );
        assert_eq!(
            validate_workspace_rel("./env/pixi.toml", "manifest").unwrap(),
            "env/pixi.toml"
        );
        assert!(validate_workspace_rel("../pixi.toml", "manifest").is_err());
        assert!(validate_workspace_rel("/etc/pixi.toml", "manifest").is_err());
    }
}
