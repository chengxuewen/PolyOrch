//! Conda EnvironmentProvider: native environment manifest/lock remain authoritative.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use serde_json::json;

use crate::dependency::{
    provider_command_env, read_workspace_file, resolve_tool, run_native_tool, snapshot_unchanged,
};
use crate::{
    absolute_workspace_root, activation_allowed_key, activation_cache_digest,
    filter_activation_env, filter_activation_path, is_env_name, output_bounded,
    read_activation_cache, validate_workspace_rel, write_activation_cache, ActivationCacheKey,
    CapabilityCard, ContributionKind, EnvironmentProvider, Face, LockIdentity, MaterializeOutcome,
    Mode, ProviderContribution, ProviderError, ProviderMetadata, ProviderProbe,
    ResolvedEnvironment, ResolvedTool, RunContext, VerifyOutcome, BUILTIN_CONTRACT,
};
use polyorch_core::digest::digest_bytes;

const PROVIDER_ID: &str = "conda";
const MANIFEST_INVALID: &str = "POLYORCH_PROVIDER_CONDA_MANIFEST_INVALID";
const LOCK_INVALID: &str = "POLYORCH_PROVIDER_CONDA_LOCK_INVALID";
const INSTALL_FAILED: &str = "POLYORCH_PROVIDER_CONDA_INSTALL_FAILED";
const VERIFY_FAILED: &str = "POLYORCH_PROVIDER_CONDA_VERIFY_FAILED";

#[derive(Debug, Clone)]
pub struct CondaProvider {
    manifest: String,
    lockfile: Option<String>,
    environment: String,
    program: String,
}

#[derive(Debug, Clone)]
struct CondaState {
    manifest_path: String,
    manifest_bytes: Vec<u8>,
    manifest_digest: String,
    lockfile_path: Option<String>,
    lockfile_bytes: Option<Vec<u8>>,
    lockfile_digest: Option<String>,
}

impl CondaProvider {
    pub fn from_binding(
        manifest: Option<&str>,
        lockfile: Option<&str>,
        environment: Option<&str>,
    ) -> Result<Self, ProviderError> {
        let manifest = validate_workspace_rel(manifest.unwrap_or("environment.yml"), "manifest")?;
        let lockfile = match lockfile {
            Some(value) => Some(validate_workspace_rel(value, "lockfile")?),
            None => None,
        };
        let environment = environment.unwrap_or("default").to_string();
        if environment.is_empty()
            || environment == "."
            || environment == ".."
            || environment
                .chars()
                .any(|ch| ch.is_whitespace() || ch.is_control() || ch == '/' || ch == ':')
        {
            return Err(ProviderError::new(
                "POLYORCH_CONFIG_INVALID_VALUE",
                format!("invalid Conda environment name `{environment}`"),
            ));
        }
        Ok(Self {
            manifest,
            lockfile,
            environment,
            program: "conda".into(),
        })
    }

    pub fn with_program(mut self, program: impl Into<String>) -> Self {
        self.program = program.into();
        self
    }

    pub fn manifest_rel(&self) -> &str {
        &self.manifest
    }

    pub fn lockfile_rel(&self) -> Option<&str> {
        self.lockfile.as_deref()
    }

    pub fn environment_name(&self) -> &str {
        &self.environment
    }

    fn load_state(&self, ctx: &RunContext) -> Result<CondaState, ProviderError> {
        let root = absolute_workspace_root(&ctx.workspace_root);
        let (_path, text) = read_workspace_file(
            &root,
            &self.manifest,
            MANIFEST_INVALID,
            PROVIDER_ID,
            "manifest",
        )?;
        if text.trim().is_empty() {
            return Err(ProviderError::new(
                MANIFEST_INVALID,
                format!("Conda manifest `{}` must not be empty", self.manifest),
            ));
        }
        let mut has_name = false;
        let mut has_dependencies = false;
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("name:") {
                has_name = true;
            }
            if trimmed == "dependencies:" || trimmed.starts_with("dependencies:") {
                has_dependencies = true;
            }
        }
        if !has_name || !has_dependencies {
            return Err(ProviderError::new(
                MANIFEST_INVALID,
                format!(
                    "Conda manifest `{}` requires top-level `name:` and `dependencies:` keys",
                    self.manifest
                ),
            )
            .with_detail(json!({"provider": PROVIDER_ID, "manifest": self.manifest})));
        }
        let manifest_bytes = text.into_bytes();
        let (lockfile_bytes, lockfile_digest) = match &self.lockfile {
            Some(lockfile) => {
                let (_path, lock_text) =
                    read_workspace_file(&root, lockfile, LOCK_INVALID, PROVIDER_ID, "lockfile")?;
                if lock_text.trim().is_empty() {
                    return Err(ProviderError::new(
                        LOCK_INVALID,
                        format!("Conda lockfile `{lockfile}` must not be empty"),
                    ));
                }
                if !lock_text.lines().any(|line| {
                    let trimmed = line.trim();
                    trimmed.starts_with("version:") || trimmed.starts_with("metadata:")
                }) {
                    return Err(ProviderError::new(
                        LOCK_INVALID,
                        format!("Conda lockfile `{lockfile}` is missing lock metadata"),
                    ));
                }
                let bytes = lock_text.into_bytes();
                let digest = digest_bytes(&bytes);
                (Some(bytes), Some(digest))
            }
            None => (None, None),
        };
        Ok(CondaState {
            manifest_path: self.manifest.clone(),
            manifest_digest: digest_bytes(&manifest_bytes),
            manifest_bytes,
            lockfile_path: self.lockfile.clone(),
            lockfile_bytes,
            lockfile_digest,
        })
    }

    fn prefix_rel(&self) -> String {
        format!(".polyorch/envs/conda/{}", self.environment)
    }

    fn prefix_abs(&self, ctx: &RunContext) -> PathBuf {
        absolute_workspace_root(&ctx.workspace_root).join(self.prefix_rel())
    }

    fn identity_value(&self, state: &CondaState) -> serde_json::Value {
        json!({
            "provider": PROVIDER_ID,
            "manifest": self.manifest,
            "lockfile": self.lockfile,
            "environment": self.environment,
            "manifestDigest": state.manifest_digest,
            "lockfileDigest": state.lockfile_digest,
        })
    }

    fn contributions(&self, ctx: &RunContext, state: &CondaState) -> Vec<ProviderContribution> {
        self.contributions_with_activation(ctx, state, None)
    }

    fn contributions_with_activation(
        &self,
        ctx: &RunContext,
        state: &CondaState,
        activation: Option<&BTreeMap<String, String>>,
    ) -> Vec<ProviderContribution> {
        let prefix_rel = self.prefix_rel();
        let prefix_abs = self.prefix_abs(ctx);
        let prefix_bin = format!("{}/bin", prefix_abs.display());
        let mut env = BTreeMap::new();
        let mut extra_paths: Vec<String> = Vec::new();
        if let Some(vars) = activation {
            for (key, value) in vars {
                if key == "PATH" {
                    for entry in value.split(':').filter(|entry| !entry.is_empty()) {
                        if entry != prefix_bin && !extra_paths.iter().any(|item| item == entry) {
                            extra_paths.push(entry.to_string());
                        }
                    }
                } else if activation_allowed_key(key) {
                    env.insert(key.clone(), value.clone());
                }
            }
        }
        let mut path_value = prefix_bin;
        for entry in extra_paths {
            path_value.push(':');
            path_value.push_str(&entry);
        }
        env.insert("PATH".to_string(), path_value);
        env.insert(
            "CONDA_PREFIX".to_string(),
            prefix_abs.to_string_lossy().into_owned(),
        );
        env.insert("CONDA_DEFAULT_ENV".to_string(), self.environment.clone());
        vec![
            ProviderContribution::EnvDelta {
                provider: PROVIDER_ID.into(),
                env,
            },
            ProviderContribution::Prefix {
                provider: PROVIDER_ID.into(),
                path: prefix_rel,
            },
            ProviderContribution::LockIdentity {
                provider: PROVIDER_ID.into(),
                identity: self.identity_value(state),
            },
        ]
    }

    fn activation_key<'a>(
        &'a self,
        ctx: &'a RunContext,
        root: &'a std::path::Path,
        state: &'a CondaState,
    ) -> ActivationCacheKey<'a> {
        ActivationCacheKey {
            provider: PROVIDER_ID,
            manifest: &self.manifest,
            lockfile: self.lockfile.as_deref(),
            environment: &self.environment,
            manifest_digest: &state.manifest_digest,
            lock_digest: state.lockfile_digest.as_deref(),
            workspace_root: root,
            platform: &ctx.platform,
        }
    }

    fn capture_activation(
        &self,
        ctx: &RunContext,
        program: &std::path::Path,
    ) -> Result<BTreeMap<String, String>, ProviderError> {
        let root = absolute_workspace_root(&ctx.workspace_root);
        let prefix_abs = self.prefix_abs(ctx);
        let args = vec![
            "run".to_string(),
            "--prefix".to_string(),
            prefix_abs.to_string_lossy().into_owned(),
            "--no-capture-output".to_string(),
            "/usr/bin/env".to_string(),
            "-0".to_string(),
        ];
        let mut command = Command::new(program);
        command
            .args(&args)
            .current_dir(&root)
            .env_clear()
            .envs(provider_command_env(ctx));
        let output = output_bounded(&mut command, Duration::from_secs(30)).map_err(|error| {
            ProviderError::new(
                INSTALL_FAILED,
                format!("failed to capture conda activation environment: {error}"),
            )
            .with_detail(json!({"args": args}))
        })?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        if !output.status.success() {
            return Err(ProviderError::new(
                INSTALL_FAILED,
                format!(
                    "conda run activation capture failed for `{}`",
                    self.manifest
                ),
            )
            .with_detail(json!({
                "exit_code": output.status.code(),
                "args": args,
                "logs": format!("{stdout}{stderr}"),
            })));
        }
        let mut raw = BTreeMap::new();
        for segment in output.stdout.split(|byte| *byte == 0) {
            if segment.is_empty() {
                continue;
            }
            let text = std::str::from_utf8(segment).map_err(|_| {
                ProviderError::new(
                    INSTALL_FAILED,
                    "conda activation capture returned non-UTF-8 environment entry",
                )
            })?;
            let Some((name, value)) = text.split_once('=') else {
                continue;
            };
            if !is_env_name(name) {
                return Err(ProviderError::new(
                    INSTALL_FAILED,
                    format!("conda activation returned invalid environment variable name `{name}`"),
                ));
            }
            raw.insert(name.to_string(), value.to_string());
        }
        let mut filtered = filter_activation_env(&raw);
        let prefix_abs = self.prefix_abs(ctx);
        if let Some(raw_path) = raw.get("PATH") {
            let safe_path = filter_activation_path(raw_path, &prefix_abs);
            if !safe_path.is_empty() {
                filtered.insert("PATH".to_string(), safe_path.join(":"));
            }
        }
        Ok(filtered)
    }

    fn materialize(&self, ctx: &RunContext) -> Result<MaterializeOutcome, ProviderError> {
        if ctx.mode == Mode::Frozen {
            return Err(ProviderError::new(
                "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED",
                "Conda environment materialization is forbidden under --frozen",
            )
            .with_help("Materialize the locked Conda environment before using --frozen."));
        }
        let state = self.load_state(ctx)?;
        let program = resolve_tool(PROVIDER_ID, &self.program, ctx)?;
        let root = absolute_workspace_root(&ctx.workspace_root);
        let args = vec![
            "env".to_string(),
            "create".to_string(),
            "--file".to_string(),
            self.manifest.clone(),
            "--prefix".to_string(),
            self.prefix_rel(),
        ];
        let output = run_native_tool(PROVIDER_ID, INSTALL_FAILED, &program, &args, ctx, &root)?;
        snapshot_unchanged(
            &root,
            &state.manifest_path,
            &state.manifest_bytes,
            PROVIDER_ID,
        )?;
        if let (Some(path), Some(bytes)) = (&state.lockfile_path, &state.lockfile_bytes) {
            snapshot_unchanged(&root, path, bytes, PROVIDER_ID)?;
        }
        let activation = self.capture_activation(ctx, &program)?;
        if let (Some(path), Some(bytes)) = (&state.lockfile_path, &state.lockfile_bytes) {
            snapshot_unchanged(&root, path, bytes, PROVIDER_ID)?;
        }
        snapshot_unchanged(
            &root,
            &state.manifest_path,
            &state.manifest_bytes,
            PROVIDER_ID,
        )?;
        let key = self.activation_key(ctx, &root, &state);
        write_activation_cache(&root, &key, &activation, INSTALL_FAILED)?;
        let logs = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(MaterializeOutcome {
            provider: PROVIDER_ID.into(),
            success: true,
            exit_code: output.status.code(),
            logs,
            diagnostics: Vec::new(),
            contributions: self.contributions_with_activation(ctx, &state, Some(&activation)),
        })
    }
}

impl EnvironmentProvider for CondaProvider {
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
            contribution_kinds: vec![
                ContributionKind::EnvDelta,
                ContributionKind::Prefix,
                ContributionKind::LockIdentity,
            ],
            declares_outputs: false,
            network_required: true,
            protocol_contract: BUILTIN_CONTRACT.into(),
            owns_dependencies: false,
        }
    }

    fn probe_readonly(&self, ctx: &RunContext) -> Result<ProviderProbe, ProviderError> {
        let state = self.load_state(ctx)?;
        Ok(ProviderProbe {
            provider: PROVIDER_ID.into(),
            manifest: Some(self.manifest.clone()),
            lockfile: self.lockfile.clone(),
            environment: Some(self.environment.clone()),
            locked: true,
            contributions: self.contributions(ctx, &state),
            native_identity: Some(self.identity_value(&state)),
            diagnostics: Vec::new(),
        })
    }

    fn resolve(&self, ctx: &RunContext) -> Result<ResolvedEnvironment, ProviderError> {
        let state = self.load_state(ctx)?;
        let program = resolve_tool(PROVIDER_ID, &self.program, ctx)?;
        Ok(ResolvedEnvironment {
            provider: PROVIDER_ID.into(),
            locked: true,
            environment: Some(self.environment.clone()),
            tools: vec![ResolvedTool {
                name: self.program.clone(),
                path: Some(program.to_string_lossy().into_owned()),
                version: None,
            }],
            contributions: self.contributions(ctx, &state),
        })
    }

    fn lock_identity(&self, ctx: &RunContext) -> Result<LockIdentity, ProviderError> {
        let state = self.load_state(ctx)?;
        Ok(LockIdentity {
            provider: PROVIDER_ID.into(),
            identity: self.identity_value(&state),
            locked: true,
        })
    }

    fn materialize_locked(&self, ctx: &RunContext) -> Result<MaterializeOutcome, ProviderError> {
        self.materialize(ctx)
    }

    fn verify_locked(&self, ctx: &RunContext) -> Result<VerifyOutcome, ProviderError> {
        let state = self.load_state(ctx)?;
        let prefix = self.prefix_abs(ctx);
        if !prefix.is_dir() || !prefix.join("conda-meta").is_dir() {
            let code = if ctx.mode == Mode::Frozen {
                "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"
            } else {
                VERIFY_FAILED
            };
            return Err(ProviderError::new(
                code,
                format!(
                    "Conda environment prefix `{}` is not materialized",
                    self.prefix_rel()
                ),
            )
            .with_detail(json!({"provider": PROVIDER_ID, "prefix": self.prefix_rel()})));
        }
        let workspace = absolute_workspace_root(&ctx.workspace_root);
        let key = self.activation_key(ctx, &workspace, &state);
        let activation =
            read_activation_cache(&workspace, &self.prefix_abs(ctx), &key, VERIFY_FAILED)?;
        Ok(VerifyOutcome {
            provider: PROVIDER_ID.into(),
            verified: true,
            locked: true,
            contributions: self.contributions_with_activation(ctx, &state, activation.as_ref()),
            diagnostics: Vec::new(),
        })
    }

    fn state_roots(&self, _ctx: &RunContext) -> Vec<crate::state_roots::StateRootSpec> {
        use crate::state_roots::{StateRootRole, StateRootSpec};
        vec![StateRootSpec::new(StateRootRole::Prefix, self.prefix_rel())]
    }

    fn required_outputs(&self, _ctx: &RunContext) -> Vec<String> {
        vec![self.prefix_rel()]
    }

    fn completion_fingerprint(&self, ctx: &RunContext) -> Result<String, ProviderError> {
        let state = self.load_state(ctx)?;
        let payload = json!({
            "provider": PROVIDER_ID,
            "platform": ctx.platform,
            "identity": self.identity_value(&state),
            "manifestDigest": state.manifest_digest,
            "lockDigest": state.lockfile_digest,
        });
        Ok(digest_bytes(payload.to_string().as_bytes()))
    }

    fn activation_digest(&self, ctx: &RunContext) -> Option<String> {
        let state = self.load_state(ctx).ok()?;
        let workspace = absolute_workspace_root(&ctx.workspace_root);
        let key = self.activation_key(ctx, &workspace, &state);
        activation_cache_digest(&workspace, &key)
    }

    fn metadata(&self, ctx: &RunContext) -> Result<ProviderMetadata, ProviderError> {
        let state = self.load_state(ctx)?;
        let _ = state;
        Ok(ProviderMetadata {
            provider: PROVIDER_ID.into(),
            locked: true,
            manifest: Some(self.manifest.clone()),
            lockfile: self.lockfile.clone(),
            environment: Some(self.environment.clone()),
            tools: Vec::new(),
        })
    }
}
