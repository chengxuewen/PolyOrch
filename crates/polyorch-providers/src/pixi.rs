//! Pixi environment provider: native manifest/lockfile remain authoritative.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::process::Command;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{
    absolute_workspace_root, activation_allowed_key as activation_allowed_key_local,
    activation_cache_digest, activation_cache_rel, command_env, filter_activation_env,
    filter_activation_path, is_env_name, output_bounded, read_activation_cache,
    resolve_workspace_rel, validate_workspace_rel, write_activation_cache, ActivationCacheKey,
    CapabilityCard, ContributionKind, EnvironmentProvider, Face, LockIdentity, MaterializeOutcome,
    MergedContributions, ProviderContribution, ProviderError, ProviderMetadata, ProviderProbe,
    ResolvedEnvironment, ResolvedTool, RunContext, VerifyOutcome, BUILTIN_CONTRACT,
};
use polyorch_core::digest::digest_bytes;
use std::time::Duration;

const PROVIDER_ID: &str = "pixi";

/// Return the bundled sibling `pixi` executable when present next to the
/// current PolyOrch executable; release archives ship it beside `polyorch`.
pub fn bundled_pixi_sibling() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let sibling = exe.parent()?.join("pixi");
    if is_executable(&sibling) {
        Some(sibling)
    } else {
        None
    }
}

/// Runtime resolution: bundled sibling wins deterministically, else host PATH
/// lookup of `pixi` (development tree).
pub fn resolve_pixi_program() -> String {
    if let Some(sibling) = bundled_pixi_sibling() {
        return sibling.to_string_lossy().into_owned();
    }
    PROVIDER_ID.to_string()
}

fn is_executable(path: &std::path::Path) -> bool {
    match fs::metadata(path) {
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
const MANIFEST_CODE: &str = "POLYORCH_PROVIDER_PIXI_MANIFEST_INVALID";
const LOCK_CODE: &str = "POLYORCH_PROVIDER_PIXI_LOCK_INVALID";
const INSTALL_CODE: &str = "POLYORCH_PROVIDER_PIXI_INSTALL_FAILED";
const VERIFY_CODE: &str = "POLYORCH_PROVIDER_PIXI_VERIFY_FAILED";
const FROZEN_NOT_MATERIALIZED: &str = "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixiConfig {
    #[serde(default = "default_manifest")]
    pub manifest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lockfile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
}

fn default_manifest() -> String {
    "pixi.toml".to_string()
}

impl Default for PixiConfig {
    fn default() -> Self {
        Self {
            manifest: default_manifest(),
            lockfile: None,
            environment: None,
        }
    }
}

impl PixiConfig {
    pub fn new(manifest: impl Into<String>) -> Self {
        Self {
            manifest: manifest.into(),
            lockfile: None,
            environment: None,
        }
    }

    pub fn with_lockfile(mut self, lockfile: impl Into<String>) -> Self {
        self.lockfile = Some(lockfile.into());
        self
    }

    pub fn with_environment(mut self, environment: impl Into<String>) -> Self {
        self.environment = Some(environment.into());
        self
    }
}

#[derive(Debug, Clone)]
pub struct PixiProvider {
    config: PixiConfig,
    manifest: String,
    lockfile: String,
    environment: String,
    program: String,
}

impl PixiProvider {
    pub fn new(config: PixiConfig) -> Result<Self, ProviderError> {
        Self::from_binding(
            Some(&config.manifest),
            config.lockfile.as_deref(),
            config.environment.as_deref(),
        )
    }

    pub fn from_binding(
        manifest: Option<&str>,
        lockfile: Option<&str>,
        environment: Option<&str>,
    ) -> Result<Self, ProviderError> {
        let manifest = validate_workspace_rel(manifest.unwrap_or("pixi.toml"), "manifest")?;
        let lockfile = match lockfile {
            Some(value) => validate_workspace_rel(value, "lockfile")?,
            None => sibling_lockfile(&manifest),
        };
        let environment = environment.unwrap_or("default").to_string();
        if environment.is_empty()
            || environment
                .chars()
                .any(|ch| ch.is_whitespace() || ch.is_control())
        {
            return Err(ProviderError::new(
                "POLYORCH_CONFIG_INVALID_VALUE",
                format!("invalid Pixi environment name `{environment}`"),
            ));
        }
        Ok(Self {
            config: PixiConfig {
                manifest: manifest.clone(),
                lockfile: Some(lockfile.clone()),
                environment: Some(environment.clone()),
            },
            manifest,
            lockfile,
            environment,
            program: "pixi".into(),
        })
    }

    pub fn with_program(mut self, program: impl Into<String>) -> Self {
        self.program = program.into();
        self
    }

    pub fn config(&self) -> &PixiConfig {
        &self.config
    }

    pub fn manifest_rel(&self) -> &str {
        &self.manifest
    }

    pub fn lockfile_rel(&self) -> &str {
        &self.lockfile
    }

    pub fn environment_name(&self) -> &str {
        &self.environment
    }

    fn load_state(
        &self,
        ctx: &RunContext,
    ) -> Result<(ParsedPixiManifest, ParsedPixiLock), ProviderError> {
        let workspace_root = absolute_workspace_root(&ctx.workspace_root);
        let manifest_path = resolve_workspace_rel(&workspace_root, &self.manifest, "manifest")?;
        let manifest_text = fs::read_to_string(&manifest_path).map_err(|error| {
            ProviderError::new(
                MANIFEST_CODE,
                format!("cannot read Pixi manifest `{}`: {error}", self.manifest),
            )
        })?;
        let manifest = parse_pixi_toml(&manifest_text, &self.manifest)?;
        manifest.validate(&self.environment, &ctx.platform)?;
        let lock_path = resolve_workspace_rel(&workspace_root, &self.lockfile, "lockfile")?;
        let lock_text = fs::read_to_string(&lock_path).map_err(|error| {
            ProviderError::new(
                LOCK_CODE,
                format!("cannot read Pixi lockfile `{}`: {error}", self.lockfile),
            )
        })?;
        let lock = parse_pixi_lock(&lock_text, &self.lockfile)?;
        lock.validate(&self.environment)?;
        Ok((manifest, lock))
    }

    fn prefix_rel(&self) -> String {
        format!(".pixi/envs/{}", self.environment)
    }

    fn prefix_abs(&self, ctx: &RunContext) -> std::path::PathBuf {
        absolute_workspace_root(&ctx.workspace_root).join(self.prefix_rel())
    }

    fn contributions(
        &self,
        ctx: &RunContext,
        manifest: &ParsedPixiManifest,
        lock: &ParsedPixiLock,
    ) -> Vec<ProviderContribution> {
        self.contributions_with_activation(ctx, manifest, lock, None)
    }

    fn contributions_with_activation(
        &self,
        ctx: &RunContext,
        manifest: &ParsedPixiManifest,
        lock: &ParsedPixiLock,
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
                } else if activation_allowed_key_local(key) {
                    env.insert(key.clone(), value.clone());
                }
            }
        }
        env.insert(
            "PIXI_ENVIRONMENT_NAME".to_string(),
            self.environment.clone(),
        );
        let mut path_value = prefix_bin;
        for entry in extra_paths {
            path_value.push(':');
            path_value.push_str(&entry);
        }
        env.insert("PATH".to_string(), path_value);
        let identity = self.identity_value(manifest, lock);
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
                identity,
            },
        ]
    }

    fn raw_state(&self, ctx: &RunContext) -> Result<(Vec<u8>, Vec<u8>), ProviderError> {
        let root = absolute_workspace_root(&ctx.workspace_root);
        let manifest_path = resolve_workspace_rel(&root, &self.manifest, "manifest")?;
        let manifest = fs::read(&manifest_path).map_err(|error| {
            ProviderError::new(
                MANIFEST_CODE,
                format!("cannot read Pixi manifest `{}`: {error}", self.manifest),
            )
        })?;
        let lock_path = resolve_workspace_rel(&root, &self.lockfile, "lockfile")?;
        let lock = fs::read(&lock_path).map_err(|error| {
            ProviderError::new(
                LOCK_CODE,
                format!("cannot read Pixi lockfile `{}`: {error}", self.lockfile),
            )
        })?;
        Ok((manifest, lock))
    }

    fn activation_key<'a>(
        &'a self,
        ctx: &'a RunContext,
        root: &'a std::path::Path,
        manifest_digest: &'a str,
        lock_digest: &'a str,
    ) -> ActivationCacheKey<'a> {
        ActivationCacheKey {
            provider: PROVIDER_ID,
            manifest: &self.manifest,
            lockfile: Some(&self.lockfile),
            environment: &self.environment,
            manifest_digest,
            lock_digest: Some(lock_digest),
            workspace_root: root,
            platform: &ctx.platform,
        }
    }

    fn check_state_unchanged(
        &self,
        ctx: &RunContext,
        manifest_before: &[u8],
        lock_before: &[u8],
    ) -> Result<(), ProviderError> {
        let (manifest_after, lock_after) = self.raw_state(ctx)?;
        if manifest_after != manifest_before || lock_after != lock_before {
            let root = absolute_workspace_root(&ctx.workspace_root);
            let manifest_path = resolve_workspace_rel(&root, &self.manifest, "manifest")?;
            let lock_path = resolve_workspace_rel(&root, &self.lockfile, "lockfile")?;
            let _ = fs::write(&manifest_path, manifest_before);
            let _ = fs::write(&lock_path, lock_before);
            return Err(ProviderError::new(
                LOCK_CODE,
                format!(
                    "Pixi manifest or lockfile changed during materialization for `{}`",
                    self.manifest
                ),
            )
            .with_help(
                "Restore the committed pixi.toml/pixi.lock and materialize with --locked.",
            ));
        }
        Ok(())
    }

    fn capture_activation(
        &self,
        ctx: &RunContext,
    ) -> Result<BTreeMap<String, String>, ProviderError> {
        let cwd = absolute_workspace_root(&ctx.workspace_root);
        let args = vec![
            "shell-hook".to_string(),
            "--locked".to_string(),
            "--manifest-path".to_string(),
            self.manifest.clone(),
            "--environment".to_string(),
            self.environment.clone(),
            "--json".to_string(),
        ];
        let mut command = Command::new(&self.program);
        command
            .args(&args)
            .current_dir(&cwd)
            .env_clear()
            .envs(command_env(ctx));
        let output = output_bounded(&mut command, Duration::from_secs(30)).map_err(|error| {
            ProviderError::new(
                INSTALL_CODE,
                format!("failed to execute pixi shell-hook: {error}"),
            )
            .with_detail(json!({"args": args}))
        })?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        if !output.status.success() {
            return Err(ProviderError::new(
                INSTALL_CODE,
                format!("pixi shell-hook --locked failed for `{}`", self.manifest),
            )
            .with_detail(json!({
                "exit_code": output.status.code(),
                "args": args,
                "logs": combine(&stdout, &stderr),
            })));
        }
        let value: Value = serde_json::from_slice(&output.stdout).map_err(|error| {
            ProviderError::new(
                INSTALL_CODE,
                format!("pixi shell-hook returned invalid JSON: {error}"),
            )
            .with_detail(json!({"args": args, "logs": combine(&stdout, &stderr)}))
        })?;
        let obj = value.as_object().ok_or_else(|| {
            ProviderError::new(INSTALL_CODE, "pixi shell-hook output must be a JSON object")
        })?;
        let env_obj = obj
            .get("environment_variables")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                ProviderError::new(
                    INSTALL_CODE,
                    "pixi shell-hook output is missing environment_variables object",
                )
            })?;
        let scripts = obj
            .get("activation_scripts")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                ProviderError::new(
                    INSTALL_CODE,
                    "pixi shell-hook output is missing activation_scripts array",
                )
            })?;
        if scripts
            .iter()
            .any(|script| !(script.is_string() || script.is_object()))
        {
            return Err(ProviderError::new(
                INSTALL_CODE,
                "pixi shell-hook activation_scripts entries must be strings or objects",
            ));
        }
        let mut raw = BTreeMap::new();
        for (name, value) in env_obj {
            if !is_env_name(name) {
                return Err(ProviderError::new(
                    INSTALL_CODE,
                    format!("pixi shell-hook returned invalid environment variable name `{name}`"),
                ));
            }
            let text = value.as_str().ok_or_else(|| {
                ProviderError::new(
                    INSTALL_CODE,
                    format!("pixi shell-hook environment variable `{name}` is not a string"),
                )
            })?;
            if text.contains('\0') {
                return Err(ProviderError::new(
                    INSTALL_CODE,
                    format!("pixi shell-hook environment variable `{name}` contains NUL"),
                ));
            }
            raw.insert(name.clone(), text.to_string());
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

    fn identity_value(&self, manifest: &ParsedPixiManifest, lock: &ParsedPixiLock) -> Value {
        json!({
            "provider": PROVIDER_ID,
            "manifest": self.manifest,
            "lockfile": self.lockfile,
            "environment": self.environment,
            "lock_version": lock.version,
            "lock_environments": lock.environments.iter().collect::<Vec<_>>(),
            "manifest_name": manifest.name,
            "manifest_channels": manifest.channels,
            "manifest_platforms": manifest.platforms,
            "manifest_environments": manifest.environments.iter().collect::<Vec<_>>(),
        })
    }

    fn run_install(&self, ctx: &RunContext) -> Result<MaterializeOutcome, ProviderError> {
        let (manifest, lock) = self.load_state(ctx)?;
        let (manifest_before, lock_before) = self.raw_state(ctx)?;
        let manifest_digest = digest_bytes(&manifest_before);
        let lock_digest = digest_bytes(&lock_before);
        let cwd = absolute_workspace_root(&ctx.workspace_root);
        let args = vec![
            "install".to_string(),
            "--locked".to_string(),
            "--manifest-path".to_string(),
            self.manifest.clone(),
            "--environment".to_string(),
            self.environment.clone(),
        ];
        let mut command = Command::new(&self.program);
        command
            .args(&args)
            .current_dir(&cwd)
            .env_clear()
            .envs(command_env(ctx));
        let output = crate::output_streamed_with_retry(&mut command, ctx).map_err(|error| {
            ProviderError::new(
                INSTALL_CODE,
                format!("failed to execute `{}`: {error}", self.program),
            )
            .with_detail(json!({"args": args}))
        })?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        let logs = combine(&stdout, &stderr);
        if !output.status.success() {
            return Err(ProviderError::new(
                INSTALL_CODE,
                format!("pixi install --locked failed for `{}`", self.manifest),
            )
            .with_detail(json!({
                "exit_code": output.status.code(),
                "args": args,
                "logs": logs,
            })));
        }
        self.check_state_unchanged(ctx, &manifest_before, &lock_before)?;
        let activation = self.capture_activation(ctx)?;
        self.check_state_unchanged(ctx, &manifest_before, &lock_before)?;
        let key = self.activation_key(ctx, &cwd, &manifest_digest, &lock_digest);
        write_activation_cache(&cwd, &key, &activation, INSTALL_CODE)?;
        let contributions =
            self.contributions_with_activation(ctx, &manifest, &lock, Some(&activation));
        Ok(MaterializeOutcome {
            provider: PROVIDER_ID.into(),
            success: true,
            exit_code: output.status.code(),
            logs,
            diagnostics: Vec::new(),
            contributions,
        })
    }
}

impl EnvironmentProvider for PixiProvider {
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
        let (manifest, lock) = self.load_state(ctx)?;
        let contributions = self.contributions(ctx, &manifest, &lock);
        let identity = self.identity_value(&manifest, &lock);
        Ok(ProviderProbe {
            provider: PROVIDER_ID.into(),
            manifest: Some(self.manifest.clone()),
            lockfile: Some(self.lockfile.clone()),
            environment: Some(self.environment.clone()),
            locked: true,
            contributions,
            native_identity: Some(identity),
            diagnostics: Vec::new(),
        })
    }

    fn resolve(&self, ctx: &RunContext) -> Result<ResolvedEnvironment, ProviderError> {
        let (manifest, lock) = self.load_state(ctx)?;
        Ok(ResolvedEnvironment {
            provider: PROVIDER_ID.into(),
            locked: true,
            environment: Some(self.environment.clone()),
            tools: Vec::new(),
            contributions: self.contributions(ctx, &manifest, &lock),
        })
    }

    fn lock_identity(&self, ctx: &RunContext) -> Result<LockIdentity, ProviderError> {
        let (manifest, lock) = self.load_state(ctx)?;
        Ok(LockIdentity {
            provider: PROVIDER_ID.into(),
            identity: self.identity_value(&manifest, &lock),
            locked: true,
        })
    }

    fn materialize_locked(&self, ctx: &RunContext) -> Result<MaterializeOutcome, ProviderError> {
        if ctx.mode.is_frozen() {
            return Err(ProviderError::new(
                FROZEN_NOT_MATERIALIZED,
                "Pixi environment materialization is forbidden under --frozen",
            )
            .with_help(
                "Materialize the locked environment in default/`--locked` mode before using `--frozen`.",
            ));
        }
        self.run_install(ctx)
    }

    fn verify_locked(&self, ctx: &RunContext) -> Result<VerifyOutcome, ProviderError> {
        let (manifest, lock) = self.load_state(ctx)?;
        let prefix = self.prefix_abs(ctx);
        if !prefix.is_dir() {
            let (code, message) = if ctx.mode.is_frozen() {
                (
                    FROZEN_NOT_MATERIALIZED,
                    "Pixi locked environment is not materialized under --frozen",
                )
            } else {
                (VERIFY_CODE, "Pixi locked environment prefix is not present")
            };
            return Err(ProviderError::new(code, message).with_detail(json!({
                "provider": PROVIDER_ID,
                "environment": self.environment,
                "prefix": self.prefix_rel(),
            })));
        }
        let (manifest_bytes, lock_bytes) = self.raw_state(ctx)?;
        let manifest_digest = digest_bytes(&manifest_bytes);
        let lock_digest = digest_bytes(&lock_bytes);
        let workspace = absolute_workspace_root(&ctx.workspace_root);
        let key = self.activation_key(ctx, &workspace, &manifest_digest, &lock_digest);
        let activation =
            read_activation_cache(&workspace, &self.prefix_abs(ctx), &key, VERIFY_CODE)?;
        Ok(VerifyOutcome {
            provider: PROVIDER_ID.into(),
            verified: true,
            locked: true,
            contributions: self.contributions_with_activation(
                ctx,
                &manifest,
                &lock,
                activation.as_ref(),
            ),
            diagnostics: Vec::new(),
        })
    }

    fn state_roots(&self, _ctx: &RunContext) -> Vec<crate::state_roots::StateRootSpec> {
        use crate::state_roots::{StateRootRole, StateRootSpec};
        vec![StateRootSpec::new(StateRootRole::Prefix, self.prefix_rel())]
    }

    fn required_outputs(&self, ctx: &RunContext) -> Vec<String> {
        let prefix = self.prefix_rel();
        let workspace = absolute_workspace_root(&ctx.workspace_root);
        let Ok((manifest, lock)) = self.raw_state(ctx) else {
            return vec![prefix];
        };
        let manifest_digest = digest_bytes(&manifest);
        let lock_digest = digest_bytes(&lock);
        let key = self.activation_key(ctx, &workspace, &manifest_digest, &lock_digest);
        vec![prefix, activation_cache_rel(&key)]
    }

    fn completion_fingerprint(&self, ctx: &RunContext) -> Result<String, ProviderError> {
        let identity = self.lock_identity(ctx)?;
        let (manifest, lock) = self.raw_state(ctx)?;
        let payload = json!({
            "provider": PROVIDER_ID,
            "platform": ctx.platform,
            "identity": identity.identity,
            "manifestDigest": digest_bytes(&manifest),
            "lockDigest": digest_bytes(&lock),
        });
        Ok(digest_bytes(payload.to_string().as_bytes()))
    }

    fn activation_digest(&self, ctx: &RunContext) -> Option<String> {
        let (manifest_bytes, lock_bytes) = self.raw_state(ctx).ok()?;
        let manifest_digest = digest_bytes(&manifest_bytes);
        let lock_digest = digest_bytes(&lock_bytes);
        let workspace = absolute_workspace_root(&ctx.workspace_root);
        let key = self.activation_key(ctx, &workspace, &manifest_digest, &lock_digest);
        activation_cache_digest(&workspace, &key)
    }

    fn metadata(&self, ctx: &RunContext) -> Result<ProviderMetadata, ProviderError> {
        let (manifest, _lock) = self.load_state(ctx)?;
        let _ = manifest;
        Ok(ProviderMetadata {
            provider: PROVIDER_ID.into(),
            locked: true,
            manifest: Some(self.manifest.clone()),
            lockfile: Some(self.lockfile.clone()),
            environment: Some(self.environment.clone()),
            tools: Vec::<ResolvedTool>::new(),
        })
    }
}

/// Convenience merge used by provider composition tests and callers.
pub fn merge_pixi_contributions(
    contributions: &[ProviderContribution],
) -> Result<MergedContributions, ProviderError> {
    crate::merge_contributions(contributions)
}

fn sibling_lockfile(manifest: &str) -> String {
    match manifest.rsplit_once('/') {
        Some((dir, _)) if !dir.is_empty() => format!("{dir}/pixi.lock"),
        _ => "pixi.lock".to_string(),
    }
}

fn combine(stdout: &str, stderr: &str) -> String {
    if stdout.is_empty() {
        return stderr.to_string();
    }
    if stderr.is_empty() {
        return stdout.to_string();
    }
    format!("{stdout}\n{stderr}")
}

#[derive(Debug, Clone, PartialEq)]
struct ParsedPixiManifest {
    name: String,
    channels: Vec<String>,
    platforms: Vec<String>,
    environments: BTreeSet<String>,
}

impl ParsedPixiManifest {
    fn validate(&self, environment: &str, platform: &str) -> Result<(), ProviderError> {
        if self.name.trim().is_empty() {
            return Err(ProviderError::new(
                MANIFEST_CODE,
                "Pixi manifest workspace.name must not be empty",
            ));
        }
        if self.channels.is_empty() {
            return Err(ProviderError::new(
                MANIFEST_CODE,
                "Pixi manifest workspace.channels must be a non-empty array of strings",
            ));
        }
        if self.platforms.is_empty() {
            return Err(ProviderError::new(
                MANIFEST_CODE,
                "Pixi manifest workspace.platforms must be a non-empty array of strings",
            ));
        }
        if environment != "default" && !self.environments.contains(environment) {
            return Err(ProviderError::new(
                MANIFEST_CODE,
                format!(
                    "Pixi environment `{environment}` is not declared in the manifest `[environments]` table"
                ),
            ));
        }
        if let Some(pixi_platform) = canonical_to_pixi_platform(platform) {
            if !self.platforms.iter().any(|value| value == pixi_platform) {
                return Err(ProviderError::new(
                    MANIFEST_CODE,
                    format!(
                        "Pixi manifest does not declare platform `{pixi_platform}` for canonical platform `{platform}`"
                    ),
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
struct ParsedPixiLock {
    version: u64,
    environments: BTreeSet<String>,
}

impl ParsedPixiLock {
    fn validate(&self, environment: &str) -> Result<(), ProviderError> {
        if self.version == 0 {
            return Err(ProviderError::new(
                LOCK_CODE,
                "Pixi lockfile version must be positive",
            ));
        }
        if !self.environments.contains(environment) {
            return Err(ProviderError::new(
                LOCK_CODE,
                format!("Pixi lockfile does not contain environment `{environment}`"),
            ));
        }
        Ok(())
    }
}

fn canonical_to_pixi_platform(platform: &str) -> Option<&'static str> {
    match platform {
        "linux-x64" => Some("linux-64"),
        "linux-arm64" => Some("linux-aarch64"),
        "macos-x64" => Some("osx-64"),
        "macos-arm64" => Some("osx-arm64"),
        "windows-x64" => Some("win-64"),
        _ => None,
    }
}

fn parse_pixi_toml(text: &str, path: &str) -> Result<ParsedPixiManifest, ProviderError> {
    let logical = logical_lines(text, path)?;
    let mut section = String::new();
    let mut seen = BTreeSet::new();
    let mut name: Option<String> = None;
    let mut channels: Vec<String> = Vec::new();
    let mut platforms: Vec<String> = Vec::new();
    let mut environments = BTreeSet::new();
    let mut workspace_seen = false;
    for line in logical {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("[[") {
            if !trimmed.ends_with("]]") || trimmed.len() < 5 {
                return Err(manifest_error(path, "malformed array-of-tables header"));
            }
            let inner = trimmed[2..trimmed.len() - 2].trim();
            validate_header(inner, path)?;
            section = inner.to_string();
            continue;
        }
        if trimmed.starts_with('[') {
            if !trimmed.ends_with(']') || trimmed.len() < 3 {
                return Err(manifest_error(path, "malformed table header"));
            }
            let inner = trimmed[1..trimmed.len() - 1].trim();
            validate_header(inner, path)?;
            if inner == "workspace" {
                workspace_seen = true;
            }
            section = inner.to_string();
            continue;
        }
        let eq = find_assignment(&line).ok_or_else(|| {
            manifest_error(path, &format!("expected `key = value`, found `{trimmed}`"))
        })?;
        let key = unquote_key(line[..eq].trim())?;
        let raw_value = line[eq + 1..].trim();
        if key.is_empty() {
            return Err(manifest_error(path, "empty key"));
        }
        if !seen.insert(format!("{section}\u{0}{key}")) {
            return Err(manifest_error(
                path,
                &format!("duplicate key `{key}` in `{section}`"),
            ));
        }
        let value = parse_lite_value(raw_value)
            .map_err(|message| manifest_error(path, &format!("`{key}`: {message}")))?;
        match section.as_str() {
            "workspace" => match key.as_str() {
                "name" => match value {
                    LiteValue::String(value) => name = Some(value),
                    _ => return Err(manifest_error(path, "workspace.name must be a string")),
                },
                "channels" => channels = string_array(value, path, "workspace.channels")?,
                "platforms" => platforms = string_array(value, path, "workspace.platforms")?,
                _ => {}
            },
            "environments" => {
                environments.insert(key);
            }
            _ => {}
        }
    }
    if !workspace_seen {
        return Err(manifest_error(path, "missing [workspace] table"));
    }
    let name = name.ok_or_else(|| manifest_error(path, "missing workspace.name"))?;
    Ok(ParsedPixiManifest {
        name,
        channels,
        platforms,
        environments,
    })
}

fn string_array(value: LiteValue, path: &str, field: &str) -> Result<Vec<String>, ProviderError> {
    match value {
        LiteValue::Array(items) => {
            let mut out = Vec::new();
            for item in items {
                match item {
                    LiteValue::String(text) => out.push(text),
                    _ => {
                        return Err(manifest_error(
                            path,
                            &format!("{field} must contain only strings"),
                        ))
                    }
                }
            }
            Ok(out)
        }
        _ => Err(manifest_error(
            path,
            &format!("{field} must be an array of strings"),
        )),
    }
}

fn manifest_error(path: &str, message: &str) -> ProviderError {
    ProviderError::new(MANIFEST_CODE, format!("Pixi manifest `{path}`: {message}"))
}

fn lock_error(path: &str, message: &str) -> ProviderError {
    ProviderError::new(LOCK_CODE, format!("Pixi lockfile `{path}`: {message}"))
}

fn validate_header(header: &str, path: &str) -> Result<(), ProviderError> {
    if header.is_empty()
        || header
            .chars()
            .any(|ch| ch.is_control() || ch == '[' || ch == ']' || ch == '=')
    {
        return Err(manifest_error(path, "invalid table header"));
    }
    Ok(())
}

fn unquote_key(raw: &str) -> Result<String, ProviderError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(String::new());
    }
    if (raw.starts_with('"') && raw.ends_with('"'))
        || (raw.starts_with('\'') && raw.ends_with('\''))
    {
        if raw.len() < 2 {
            return Err(ProviderError::new(MANIFEST_CODE, "invalid quoted key"));
        }
        if raw.starts_with('"') {
            return match parse_lite_value(raw)
                .map_err(|message| ProviderError::new(MANIFEST_CODE, message))?
            {
                LiteValue::String(value) => Ok(value),
                _ => Err(ProviderError::new(MANIFEST_CODE, "invalid quoted key")),
            };
        }
        return Ok(raw[1..raw.len() - 1].to_string());
    }
    if raw
        .chars()
        .any(|ch| !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'))
    {
        return Err(ProviderError::new(
            MANIFEST_CODE,
            format!("invalid bare key `{raw}`"),
        ));
    }
    Ok(raw.to_string())
}

fn find_assignment(line: &str) -> Option<usize> {
    let mut in_double = false;
    let mut in_single = false;
    let mut escape = false;
    for (index, ch) in line.char_indices() {
        if escape {
            escape = false;
            continue;
        }
        if in_double && ch == '\\' {
            escape = true;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
        } else if ch == '\'' && !in_double {
            in_single = !in_single;
        } else if ch == '=' && !in_double && !in_single {
            return Some(index);
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq)]
enum LiteValue {
    String(String),
    Array(Vec<LiteValue>),
    Other(String),
}

fn parse_lite_value(raw: &str) -> Result<LiteValue, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("empty value".into());
    }
    if raw.starts_with('"') {
        return parse_double_quoted(raw).map(LiteValue::String);
    }
    if let Some(stripped) = raw.strip_prefix('\'') {
        let end = stripped.find('\'').ok_or("unterminated literal string")?;
        if end + 1 != stripped.len() {
            return Err("trailing characters after literal string".into());
        }
        return Ok(LiteValue::String(stripped[..end].to_string()));
    }
    if raw.starts_with('[') {
        let inner = strip_outer(raw, '[', ']')?;
        let mut items = Vec::new();
        for part in split_top_level(inner, ',')? {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            items.push(parse_lite_value(part)?);
        }
        return Ok(LiteValue::Array(items));
    }
    if raw.starts_with('{') {
        let inner = strip_outer(raw, '{', '}')?;
        for part in split_top_level(inner, ',')? {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let eq = find_assignment(part).ok_or("expected `key = value` in inline table")?;
            let key = part[..eq].trim();
            if key.is_empty() {
                return Err("empty key in inline table".into());
            }
            parse_lite_value(part[eq + 1..].trim())?;
        }
        return Ok(LiteValue::Other(raw.to_string()));
    }
    if raw.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return Err(format!("invalid bare value `{raw}`"));
    }
    Ok(LiteValue::Other(raw.to_string()))
}

fn parse_double_quoted(raw: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = raw[1..].chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                if chars.next().is_some() {
                    return Err("trailing characters after string".into());
                }
                return Ok(out);
            }
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => return Err(format!("unsupported escape `\\{other}`")),
                None => return Err("unterminated escape".into()),
            },
            other => out.push(other),
        }
    }
    Err("unterminated string".into())
}

fn strip_outer(raw: &str, open: char, close: char) -> Result<&str, String> {
    if !raw.starts_with(open) || !raw.ends_with(close) || raw.len() < 2 {
        return Err(format!("expected `{open}...{close}`"));
    }
    let inner = &raw[1..raw.len() - 1];
    if has_unbalanced(inner) {
        return Err("unbalanced delimiters".into());
    }
    Ok(inner)
}

fn split_top_level(raw: &str, separator: char) -> Result<Vec<String>, String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    let mut in_double = false;
    let mut in_single = false;
    let mut escape = false;
    for ch in raw.chars() {
        if escape {
            current.push(ch);
            escape = false;
            continue;
        }
        if in_double && ch == '\\' {
            current.push(ch);
            escape = true;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            current.push(ch);
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            current.push(ch);
            continue;
        }
        if !in_double && !in_single {
            if ch == '[' || ch == '{' {
                depth += 1;
            } else if ch == ']' || ch == '}' {
                if depth == 0 {
                    return Err("unbalanced delimiters".into());
                }
                depth -= 1;
            } else if ch == separator && depth == 0 {
                parts.push(current);
                current = String::new();
                continue;
            }
        }
        current.push(ch);
    }
    if in_double || in_single || depth != 0 {
        return Err("unbalanced value".into());
    }
    parts.push(current);
    Ok(parts)
}

fn logical_lines(text: &str, path: &str) -> Result<Vec<String>, ProviderError> {
    let mut out = Vec::new();
    let mut current = String::new();
    for raw in text.lines() {
        let stripped = strip_comment(raw);
        let trimmed = stripped.trim();
        if trimmed.is_empty() && current.is_empty() {
            continue;
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(trimmed);
        if balanced(&current).map_err(|message| manifest_error(path, &message))? {
            out.push(std::mem::take(&mut current));
        }
    }
    if !current.trim().is_empty() {
        if balanced(&current).map_err(|message| manifest_error(path, &message))? {
            out.push(current);
        } else {
            return Err(manifest_error(path, "unterminated value"));
        }
    }
    Ok(out)
}

fn strip_comment(line: &str) -> String {
    let mut out = String::new();
    let mut in_double = false;
    let mut in_single = false;
    let mut escape = false;
    for ch in line.chars() {
        if escape {
            out.push(ch);
            escape = false;
            continue;
        }
        if in_double && ch == '\\' {
            out.push(ch);
            escape = true;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            out.push(ch);
        } else if ch == '\'' && !in_double {
            in_single = !in_single;
            out.push(ch);
        } else if ch == '#' && !in_double && !in_single {
            break;
        } else {
            out.push(ch);
        }
    }
    out
}

fn balanced(raw: &str) -> Result<bool, String> {
    let mut depth = 0i32;
    let mut in_double = false;
    let mut in_single = false;
    let mut escape = false;
    for ch in raw.chars() {
        if escape {
            escape = false;
            continue;
        }
        if in_double && ch == '\\' {
            escape = true;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
        } else if ch == '\'' && !in_double {
            in_single = !in_single;
        } else if !in_double && !in_single {
            if ch == '[' || ch == '{' {
                depth += 1;
            } else if ch == ']' || ch == '}' {
                depth -= 1;
                if depth < 0 {
                    return Err("unbalanced delimiters".into());
                }
            }
        }
    }
    Ok(!in_double && !in_single && depth == 0)
}

fn has_unbalanced(raw: &str) -> bool {
    matches!(balanced(raw), Ok(false) | Err(_))
}

fn parse_pixi_lock(text: &str, path: &str) -> Result<ParsedPixiLock, ProviderError> {
    let mut version: Option<u64> = None;
    let mut environments = BTreeSet::new();
    let mut packages_seen = false;
    let mut in_environments = false;
    let mut environment_indent: Option<usize> = None;
    for raw in text.lines() {
        let without_comment = raw.split('#').next().unwrap_or("");
        if without_comment.trim().is_empty() {
            continue;
        }
        let indent = without_comment.len() - without_comment.trim_start().len();
        let line = without_comment.trim();
        if indent == 0 {
            in_environments = false;
            environment_indent = None;
            if let Some(rest) = line.strip_prefix("version:") {
                if version.is_some() {
                    return Err(lock_error(path, "duplicate version key"));
                }
                let parsed = rest
                    .trim()
                    .parse::<u64>()
                    .map_err(|_| lock_error(path, "version must be an unsigned integer"))?;
                version = Some(parsed);
            } else if line == "environments:" {
                in_environments = true;
            } else if line.starts_with("environments:") {
                return Err(lock_error(path, "environments must be a block mapping"));
            } else if line.starts_with("packages:") {
                packages_seen = true;
            }
        } else if in_environments && !line.starts_with('-') {
            match environment_indent {
                None => {
                    if !line.ends_with(':') {
                        return Err(lock_error(path, "expected environment mapping entry"));
                    }
                    let name = line[..line.len() - 1]
                        .trim()
                        .trim_matches('"')
                        .trim_matches('\'')
                        .to_string();
                    if name.is_empty() {
                        return Err(lock_error(path, "empty environment name"));
                    }
                    if !environments.insert(name) {
                        return Err(lock_error(path, "duplicate environment name"));
                    }
                    environment_indent = Some(indent);
                }
                Some(expected) if indent == expected => {
                    if !line.ends_with(':') {
                        return Err(lock_error(path, "expected environment mapping entry"));
                    }
                    let name = line[..line.len() - 1]
                        .trim()
                        .trim_matches('"')
                        .trim_matches('\'')
                        .to_string();
                    if name.is_empty() {
                        return Err(lock_error(path, "empty environment name"));
                    }
                    if !environments.insert(name) {
                        return Err(lock_error(path, "duplicate environment name"));
                    }
                }
                Some(_) => {}
            }
        }
    }
    let version = version.ok_or_else(|| lock_error(path, "missing version key"))?;
    if !packages_seen {
        return Err(lock_error(path, "missing packages key"));
    }
    if environments.is_empty() {
        return Err(lock_error(path, "missing environments mapping"));
    }
    Ok(ParsedPixiLock {
        version,
        environments,
    })
}
