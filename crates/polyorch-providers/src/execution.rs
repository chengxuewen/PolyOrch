//! Docker/Podman ExecutionProvider: digest-pinned image, explicit UID/network/mounts.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::dependency::{provider_command_env, resolve_tool, run_native_tool};
use crate::{
    absolute_workspace_root, validate_workspace_rel, CapabilityCard, ContainerSpec,
    ContributionKind, Face, Mode, ProviderContribution, ProviderError, ProviderProbe, RunContext,
    VerifyOutcome, BUILTIN_CONTRACT,
};

const IMAGE_INVALID: &str = "POLYORCH_PROVIDER_EXEC_IMAGE_INVALID";
const MOUNT_INVALID: &str = "POLYORCH_PROVIDER_EXEC_MOUNT_INVALID";
const UID_MISMATCH: &str = "POLYORCH_PROVIDER_EXEC_UID_MISMATCH";
const RUN_FAILED: &str = "POLYORCH_PROVIDER_EXEC_RUN_FAILED";
const VERIFY_FAILED: &str = "POLYORCH_PROVIDER_EXEC_VERIFY_FAILED";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecRequest {
    pub command: Vec<String>,
    #[serde(default = "default_cwd")]
    pub cwd_rel: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
}

fn default_cwd() -> String {
    ".".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecInvocation {
    pub program: PathBuf,
    pub args: Vec<String>,
}

pub trait ExecutionProvider {
    fn id(&self) -> &str;
    fn capability(&self) -> CapabilityCard;
    fn probe_readonly(&self, ctx: &RunContext) -> Result<ProviderProbe, ProviderError>;
    fn verify_locked(&self, ctx: &RunContext) -> Result<VerifyOutcome, ProviderError>;
    fn run_invocation(
        &self,
        ctx: &RunContext,
        request: &ExecRequest,
    ) -> Result<ExecInvocation, ProviderError>;
}

#[derive(Debug, Clone)]
pub struct ContainerProvider {
    provider: &'static str,
    program: String,
    image: String,
    digest: String,
    uid: u32,
    gid: u32,
    network: String,
    mounts: Vec<String>,
}

impl ContainerProvider {
    pub fn from_binding(
        provider: &str,
        image: Option<&str>,
        digest: Option<&str>,
        uid: Option<u32>,
        gid: Option<u32>,
        network: Option<&str>,
        mounts: &[String],
    ) -> Result<Self, ProviderError> {
        let provider = match provider {
            "docker" => "docker",
            "podman" => "podman",
            other => {
                return Err(ProviderError::new(
                    "POLYORCH_CONFIG_INVALID_VALUE",
                    format!("unsupported exec provider {other}"),
                ))
            }
        };
        let image = image.unwrap_or("").trim().to_string();
        if image.is_empty()
            || image
                .chars()
                .any(|ch| ch.is_whitespace() || ch.is_control())
        {
            return Err(ProviderError::new(
                IMAGE_INVALID,
                "container exec binding requires a non-empty image reference",
            ));
        }
        let digest = digest.unwrap_or("").trim().to_string();
        if !is_sha256_digest(&digest) {
            return Err(ProviderError::new(
                IMAGE_INVALID,
                "container exec binding requires a digest-pinned sha256:<64 hex> value",
            )
            .with_detail(json!({"provider": provider, "field": "digest"})));
        }
        let (uid, gid) = match (uid, gid) {
            (Some(uid), Some(gid)) => (uid, gid),
            _ => {
                return Err(ProviderError::new(
                    "POLYORCH_CONFIG_INVALID_VALUE",
                    "container exec binding requires explicit uid and gid",
                ))
            }
        };
        let network = network.unwrap_or("none").to_string();
        if !matches!(network.as_str(), "none" | "host" | "bridge") {
            return Err(ProviderError::new(
                IMAGE_INVALID,
                format!("unsupported container network `{network}`; use none|host|bridge"),
            ));
        }
        let mut normalized_mounts = Vec::new();
        for mount in mounts {
            let rel = validate_workspace_rel(mount, "mounts")?;
            if rel == "."
                || rel == ".git"
                || rel.starts_with(".git/")
                || rel == ".polyorch"
                || rel.starts_with(".polyorch/")
            {
                return Err(ProviderError::new(
                    MOUNT_INVALID,
                    format!("invalid container mount `{mount}`: workspace root and protected paths cannot be remounted"),
                )
                .with_detail(json!({"provider": provider, "mount": mount})));
            }
            if !normalized_mounts.contains(&rel) {
                normalized_mounts.push(rel);
            }
        }
        normalized_mounts.sort();
        Ok(Self {
            provider,
            program: provider.to_string(),
            image,
            digest,
            uid,
            gid,
            network,
            mounts: normalized_mounts,
        })
    }

    pub fn with_program(mut self, program: impl Into<String>) -> Self {
        self.program = program.into();
        self
    }

    pub fn image(&self) -> &str {
        &self.image
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }

    pub fn mounts(&self) -> &[String] {
        &self.mounts
    }

    pub fn network(&self) -> &str {
        &self.network
    }

    fn validate_owner(&self, ctx: &RunContext) -> Result<(), ProviderError> {
        let root = absolute_workspace_root(&ctx.workspace_root);
        match std::fs::metadata(&root) {
            Ok(meta) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    if meta.uid() != self.uid || meta.gid() != self.gid {
                        return Err(ProviderError::new(
                            UID_MISMATCH,
                            format!(
                                "container UID/GID {}:{} does not match workspace owner {}:{}",
                                self.uid,
                                self.gid,
                                meta.uid(),
                                meta.gid()
                            ),
                        )
                        .with_help(
                            "Set exec.<id>.uid/gid to the workspace owner or run as that owner.",
                        )
                        .with_detail(json!({
                            "provider": self.provider,
                            "configuredUid": self.uid,
                            "configuredGid": self.gid,
                            "workspaceUid": meta.uid(),
                            "workspaceGid": meta.gid(),
                        })));
                    }
                }
                #[cfg(not(unix))]
                let _ = meta;
                Ok(())
            }
            Err(error) => Err(ProviderError::new(
                RUN_FAILED,
                format!("cannot inspect workspace root for container UID check: {error}"),
            )),
        }
    }

    fn container_spec(&self) -> ContainerSpec {
        ContainerSpec {
            image: self.image.clone(),
            digest: Some(self.digest.clone()),
            network: Some(self.network.clone()),
            mounts: self.mounts.clone(),
            env: BTreeMap::new(),
        }
    }

    fn identity_value(&self) -> serde_json::Value {
        json!({
            "provider": self.provider,
            "image": self.image,
            "digest": self.digest,
            "uid": self.uid,
            "gid": self.gid,
            "network": self.network,
            "mounts": self.mounts,
        })
    }

    fn contributions(&self) -> Vec<ProviderContribution> {
        vec![
            ProviderContribution::ContainerSpec {
                provider: self.provider.into(),
                spec: self.container_spec(),
            },
            ProviderContribution::LockIdentity {
                provider: self.provider.into(),
                identity: self.identity_value(),
            },
        ]
    }

    fn check_frozen_network(&self, ctx: &RunContext) -> Result<(), ProviderError> {
        if ctx.mode == Mode::Frozen && self.network != "none" {
            return Err(ProviderError::new(
                "POLYORCH_FROZEN_NETWORK_FORBIDDEN",
                format!(
                    "container network `{}` is not allowed under --frozen",
                    self.network
                ),
            )
            .with_detail(json!({"provider": self.provider, "network": self.network})));
        }
        Ok(())
    }
}

impl ExecutionProvider for ContainerProvider {
    fn id(&self) -> &str {
        self.provider
    }

    fn capability(&self) -> CapabilityCard {
        CapabilityCard {
            face: Face::Execution,
            verbs: Vec::new(),
            readonly_probe: true,
            probe_requires_configure: false,
            supports_job_hint: false,
            supports_cancel: true,
            supports_events: false,
            contribution_kinds: vec![
                ContributionKind::ContainerSpec,
                ContributionKind::LockIdentity,
            ],
            declares_outputs: false,
            network_required: false,
            protocol_contract: BUILTIN_CONTRACT.into(),
            owns_dependencies: false,
        }
    }

    fn probe_readonly(&self, ctx: &RunContext) -> Result<ProviderProbe, ProviderError> {
        self.check_frozen_network(ctx)?;
        self.validate_owner(ctx)?;
        Ok(ProviderProbe {
            provider: self.provider.into(),
            manifest: None,
            lockfile: None,
            environment: None,
            locked: true,
            contributions: self.contributions(),
            native_identity: Some(self.identity_value()),
            diagnostics: Vec::new(),
        })
    }

    fn verify_locked(&self, ctx: &RunContext) -> Result<VerifyOutcome, ProviderError> {
        self.check_frozen_network(ctx)?;
        self.validate_owner(ctx)?;
        if ctx.mode == Mode::Frozen {
            let program = resolve_tool(self.provider, &self.program, ctx)?;
            let reference = format!("{}@{}", self.image, self.digest);
            let args = vec![
                "image".to_string(),
                "inspect".to_string(),
                reference.clone(),
            ];
            run_native_tool(
                self.provider,
                VERIFY_FAILED,
                &program,
                &args,
                ctx,
                &absolute_workspace_root(&ctx.workspace_root),
            )?;
        }
        Ok(VerifyOutcome {
            provider: self.provider.into(),
            verified: true,
            locked: true,
            contributions: self.contributions(),
            diagnostics: Vec::new(),
        })
    }

    fn run_invocation(
        &self,
        ctx: &RunContext,
        request: &ExecRequest,
    ) -> Result<ExecInvocation, ProviderError> {
        self.check_frozen_network(ctx)?;
        self.validate_owner(ctx)?;
        if request.command.is_empty() || request.command.iter().any(String::is_empty) {
            return Err(ProviderError::new(
                "POLYORCH_CONFIG_INVALID_VALUE",
                "container exec command must be a non-empty argument array",
            ));
        }
        let program = resolve_tool(self.provider, &self.program, ctx)?;
        let root = absolute_workspace_root(&ctx.workspace_root);
        let cwd_rel = validate_workspace_rel(&request.cwd_rel, "cwd")?;
        let cwd_abs = root.join(&cwd_rel);
        let user = format!("{}:{}", self.uid, self.gid);
        let root_mount = format!("{}:{}", root.display(), root.display());
        let mut args = vec![
            "run".to_string(),
            "--rm".to_string(),
            format!(
                "--pull={}",
                if ctx.mode == Mode::Frozen {
                    "never"
                } else {
                    "missing"
                }
            ),
            "--network".to_string(),
            self.network.clone(),
            "--user".to_string(),
            user,
            "-v".to_string(),
            root_mount,
            "-w".to_string(),
            cwd_abs.to_string_lossy().into_owned(),
        ];
        // Protected workspace metadata/state paths stay read-only inside containers.
        for protected in [".git", ".polyorch"] {
            let path = root.join(protected);
            if path.exists() {
                args.push("-v".to_string());
                args.push(format!("{}:{}:ro", path.display(), path.display()));
            }
        }
        for mount in &self.mounts {
            let path = root.join(mount);
            args.push("-v".to_string());
            args.push(format!("{}:{}:ro", path.display(), path.display()));
        }
        for key in request.env.keys() {
            if key == "PATH" || key.is_empty() || key.contains('=') || key.contains('\0') {
                continue;
            }
            args.push("-e".to_string());
            args.push(key.clone());
        }
        args.push("--".to_string());
        args.push(format!("{}@{}", self.image, self.digest));
        args.extend(request.command.iter().cloned());
        Ok(ExecInvocation { program, args })
    }
}

fn is_sha256_digest(value: &str) -> bool {
    match value.strip_prefix("sha256:") {
        Some(hex) => {
            hex.len() == 64
                && hex
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        }
        None => false,
    }
}

/// Merge container contributions into a provider composition.
pub fn merge_exec_contributions(
    contributions: &[ProviderContribution],
) -> Result<crate::MergedContributions, ProviderError> {
    crate::merge_contributions(contributions)
}

// Keep provider_command_env referenced for sibling helper parity.
#[allow(dead_code)]
fn _env_marker(ctx: &RunContext) -> BTreeMap<String, String> {
    provider_command_env(ctx)
}

#[allow(dead_code)]
fn _path_marker(_: &Path) {}
