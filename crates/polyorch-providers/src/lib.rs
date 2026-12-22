//! Built-in environment providers (Pixi and explicit system) plus the typed
//! provider contribution protocol.
// Rich diagnostic objects are returned by value across the public contract.
#![allow(clippy::result_large_err)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Component, Path, PathBuf};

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
pub struct RunContext {
    pub mode: Mode,
    pub platform: String,
    pub workspace_root: PathBuf,
    pub state_dir: PathBuf,
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
}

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
        }
    }

    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(key.into(), value.into());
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

fn is_env_name(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first == '_' || first.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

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
