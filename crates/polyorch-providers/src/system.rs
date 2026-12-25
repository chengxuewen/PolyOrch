//! Explicit system provider: host PATH discovery, non-hermetic, rejected under frozen.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::json;

use crate::{
    command_env, CapabilityCard, ContributionKind, EnvironmentProvider, Face, LockIdentity,
    MaterializeOutcome, Mode, ProviderContribution, ProviderError, ProviderMetadata, ProviderProbe,
    ResolvedEnvironment, ResolvedTool, RunContext, VerifyOutcome, BUILTIN_CONTRACT,
};

const PROVIDER_ID: &str = "system";
const FROZEN_CODE: &str = "POLYORCH_FROZEN_SYSTEM_SUBSTITUTION_REJECTED";
const MISSING_CODE: &str = "POLYORCH_TOOL_MISSING";

#[derive(Debug, Clone, Default)]
pub struct SystemProvider {
    tools: Vec<String>,
}

impl SystemProvider {
    /// Explicit tool list to discover on the host PATH. The provider is never
    /// selected implicitly and never substitutes for a locked provider.
    pub fn new(tools: impl IntoIterator<Item = impl Into<String>>) -> Self {
        let mut unique: Vec<String> = tools.into_iter().map(Into::into).collect();
        unique.sort();
        unique.dedup();
        Self { tools: unique }
    }

    pub fn tools(&self) -> &[String] {
        &self.tools
    }

    fn reject_frozen(&self, ctx: &RunContext) -> Result<(), ProviderError> {
        if ctx.mode == Mode::Frozen {
            return Err(ProviderError::new(
                FROZEN_CODE,
                "system provider is non-hermetic and cannot be verified under --frozen",
            )
            .with_detail(json!({
                "provider": PROVIDER_ID,
                "locked": false,
            })));
        }
        Ok(())
    }

    fn discover(
        &self,
        ctx: &RunContext,
    ) -> Result<(Vec<ResolvedTool>, Vec<ProviderContribution>), ProviderError> {
        let path_value = ctx
            .env
            .get("PATH")
            .cloned()
            .or_else(|| std::env::var("PATH").ok())
            .unwrap_or_default();
        let mut tools = Vec::new();
        for name in &self.tools {
            if name.is_empty() || name.contains('/') || name.contains('\0') {
                return Err(ProviderError::new(
                    "POLYORCH_CONFIG_INVALID_VALUE",
                    format!("invalid system tool name `{name}`"),
                ));
            }
            let path = find_on_path(name, &path_value).ok_or_else(|| {
                ProviderError::new(
                    MISSING_CODE,
                    format!("system tool `{name}` was not found on host PATH"),
                )
                .with_detail(json!({"tool": name}))
            })?;
            let version = probe_version(&path, ctx);
            tools.push(ResolvedTool {
                name: name.clone(),
                path: Some(path.to_string_lossy().into_owned()),
                version,
            });
        }
        let mut env = BTreeMap::new();
        if !path_value.is_empty() {
            env.insert("PATH".to_string(), path_value);
        }
        for key in [
            "CARGO_HOME",
            "RUSTUP_HOME",
            "VCPKG_ROOT",
            "VCPKG_DOWNLOADS",
            "VCPKG_DEFAULT_BINARY_CACHE",
            "CONAN_HOME",
        ] {
            if let Some(value) = ctx
                .env
                .get(key)
                .cloned()
                .or_else(|| std::env::var(key).ok())
            {
                env.insert(key.to_string(), value);
            }
        }
        let mut contributions = Vec::new();
        if !env.is_empty() {
            contributions.push(ProviderContribution::EnvDelta {
                provider: PROVIDER_ID.into(),
                env,
            });
        }
        Ok((tools, contributions))
    }

    fn lock_identity_value(&self) -> serde_json::Value {
        json!({
            "provider": PROVIDER_ID,
            "locked": false,
            "hermetic": false,
            "tools": self.tools,
        })
    }
}

impl EnvironmentProvider for SystemProvider {
    fn id(&self) -> &str {
        PROVIDER_ID
    }

    fn capability(&self) -> CapabilityCard {
        CapabilityCard {
            face: Face::Environment,
            verbs: Vec::new(),
            readonly_probe: true,
            probe_requires_configure: false,
            supports_job_hint: false,
            supports_cancel: false,
            supports_events: false,
            contribution_kinds: vec![ContributionKind::EnvDelta],
            declares_outputs: false,
            network_required: false,
            protocol_contract: BUILTIN_CONTRACT.into(),
            owns_dependencies: false,
        }
    }

    fn probe_readonly(&self, ctx: &RunContext) -> Result<ProviderProbe, ProviderError> {
        self.reject_frozen(ctx)?;
        let (_tools, contributions) = self.discover(ctx)?;
        let native_identity = self.lock_identity_value();
        Ok(ProviderProbe {
            provider: PROVIDER_ID.into(),
            manifest: None,
            lockfile: None,
            environment: None,
            locked: false,
            contributions,
            native_identity: Some(native_identity),
            diagnostics: Vec::new(),
        })
    }

    fn resolve(&self, ctx: &RunContext) -> Result<ResolvedEnvironment, ProviderError> {
        self.reject_frozen(ctx)?;
        let (tools, contributions) = self.discover(ctx)?;
        Ok(ResolvedEnvironment {
            provider: PROVIDER_ID.into(),
            locked: false,
            environment: None,
            tools,
            contributions,
        })
    }

    fn lock_identity(&self, ctx: &RunContext) -> Result<LockIdentity, ProviderError> {
        self.reject_frozen(ctx)?;
        Ok(LockIdentity {
            provider: PROVIDER_ID.into(),
            identity: self.lock_identity_value(),
            locked: false,
        })
    }

    fn materialize_locked(&self, ctx: &RunContext) -> Result<MaterializeOutcome, ProviderError> {
        self.reject_frozen(ctx)?;
        let (_tools, contributions) = self.discover(ctx)?;
        Ok(MaterializeOutcome {
            provider: PROVIDER_ID.into(),
            success: true,
            exit_code: Some(0),
            logs: "system provider requires no materialization".into(),
            diagnostics: Vec::new(),
            contributions,
        })
    }

    fn verify_locked(&self, ctx: &RunContext) -> Result<VerifyOutcome, ProviderError> {
        self.reject_frozen(ctx)?;
        let (_tools, contributions) = self.discover(ctx)?;
        Ok(VerifyOutcome {
            provider: PROVIDER_ID.into(),
            verified: true,
            locked: false,
            contributions,
            diagnostics: Vec::new(),
        })
    }

    fn metadata(&self, ctx: &RunContext) -> Result<ProviderMetadata, ProviderError> {
        self.reject_frozen(ctx)?;
        let (tools, _contributions) = self.discover(ctx)?;
        Ok(ProviderMetadata {
            provider: PROVIDER_ID.into(),
            locked: false,
            manifest: None,
            lockfile: None,
            environment: None,
            tools,
        })
    }
}

fn find_on_path(name: &str, path_value: &str) -> Option<PathBuf> {
    for dir in path_value.split(':') {
        if dir.is_empty() {
            continue;
        }
        let dir = Path::new(dir);
        let dir = if dir.is_absolute() {
            dir.to_path_buf()
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(dir)
        };
        let candidate = dir.join(name);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(_) => return false,
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn probe_version(path: &Path, ctx: &RunContext) -> Option<String> {
    let mut command = Command::new(path);
    command.arg("--version").env_clear().envs(command_env(ctx));
    let output = crate::output_with_retry(&mut command).ok()?;
    if !output.status.success() {
        return None;
    }
    let text = if !output.stdout.is_empty() {
        String::from_utf8_lossy(&output.stdout).into_owned()
    } else {
        String::from_utf8_lossy(&output.stderr).into_owned()
    };
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_string)
}
