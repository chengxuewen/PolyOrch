//! Conan DependencyProvider: native manifest/lock/profile remain authoritative.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::dependency::{
    current_tool_identity, dependency_fingerprint, dependency_prefix_rel, dependency_state_matches,
    effective_toolchain_id, load_local_state, read_workspace_file, resolve_tool, run_native_tool,
    snapshot_unchanged, update_local_state, validate_dependency_binding_id,
    validate_dependency_manifest, write_dependency_state, DependencyProvider, ProviderExplanation,
    ResolvedDependencies,
};
use crate::{
    absolute_workspace_root, merge_contributions, CapabilityCard, ContributionKind, Face,
    LockIdentity, MaterializeOutcome, Mode, ProviderContribution, ProviderError, ProviderProbe,
    ResolvedTool, RunContext, VerifyOutcome, BUILTIN_CONTRACT,
};
use polyorch_core::digest::digest_bytes;

const PROVIDER_ID: &str = "conan";
const MANIFEST_INVALID: &str = "POLYORCH_PROVIDER_CONAN_MANIFEST_INVALID";
const LOCK_INVALID: &str = "POLYORCH_PROVIDER_CONAN_LOCK_INVALID";
const INSTALL_FAILED: &str = "POLYORCH_PROVIDER_CONAN_INSTALL_FAILED";
const VERIFY_FAILED: &str = "POLYORCH_PROVIDER_CONAN_VERIFY_FAILED";
const HOME_INVALID: &str = "POLYORCH_PROVIDER_CONAN_HOME_INVALID";

#[derive(Debug, Clone)]
pub struct ConanProvider {
    binding_id: String,
    manifest: String,
    lockfile: String,
    profile: Option<String>,
    conan_home: Option<String>,
    program: String,
}

#[derive(Debug, Clone)]
struct ConanState {
    manifest_path: String,
    manifest_bytes: Vec<u8>,
    manifest_digest: String,
    lockfile_path: String,
    lockfile_bytes: Vec<u8>,
    lockfile_digest: String,
    lock_version: String,
    profile_path: Option<String>,
    profile_bytes: Option<Vec<u8>>,
    profile_digest: Option<String>,
}

impl ConanProvider {
    pub fn from_binding(
        binding_id: &str,
        manifest: Option<&str>,
        lockfile: Option<&str>,
        profile: Option<&str>,
        triplet: Option<&str>,
    ) -> Result<Self, ProviderError> {
        validate_dependency_binding_id(PROVIDER_ID, binding_id)?;
        if triplet.is_some() {
            return Err(ProviderError::new(
                "POLYORCH_CONFIG_INVALID_VALUE",
                "Conan uses profiles; deps.triplet is not supported",
            ));
        }
        let manifest = validate_dependency_manifest(manifest, "conanfile.py")?;
        let lockfile = match lockfile {
            Some(value) => crate::validate_workspace_rel(value, "lockfile")?,
            None => sibling(&manifest, "conan.lock"),
        };
        let profile = match profile {
            Some(value) => Some(crate::validate_workspace_rel(value, "profile")?),
            None => None,
        };
        Ok(Self {
            binding_id: binding_id.to_string(),
            manifest,
            lockfile,
            profile,
            conan_home: None,
            program: "conan".into(),
        })
    }

    pub fn with_program(mut self, program: impl Into<String>) -> Self {
        self.program = program.into();
        self
    }

    pub fn with_conan_home(mut self, home: &str) -> Result<Self, ProviderError> {
        let validated = crate::validate_workspace_rel(home, "deps.conan_home")
            .map_err(|error| ProviderError::new(HOME_INVALID, error.diagnostic.message))?;
        self.conan_home = Some(validated);
        Ok(self)
    }

    pub fn manifest_rel(&self) -> &str {
        &self.manifest
    }

    pub fn lockfile_rel(&self) -> &str {
        &self.lockfile
    }

    pub fn profile_rel(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    fn load_state(&self, ctx: &RunContext) -> Result<ConanState, ProviderError> {
        let root = absolute_workspace_root(&ctx.workspace_root);
        let (_manifest_path, manifest_text) = read_workspace_file(
            &root,
            &self.manifest,
            MANIFEST_INVALID,
            PROVIDER_ID,
            "manifest",
        )?;
        if manifest_text.trim().is_empty() {
            return Err(ProviderError::new(
                MANIFEST_INVALID,
                format!("Conan manifest `{}` must not be empty", self.manifest),
            ));
        }
        let (_lock_path, lock_text) =
            read_workspace_file(&root, &self.lockfile, LOCK_INVALID, PROVIDER_ID, "lockfile")?;
        let lock_value: Value = serde_json::from_str(&lock_text).map_err(|error| {
            ProviderError::new(
                LOCK_INVALID,
                format!(
                    "Conan lockfile `{}` is not valid JSON: {error}",
                    self.lockfile
                ),
            )
            .with_detail(json!({"provider": PROVIDER_ID, "lockfile": self.lockfile}))
        })?;
        let lock_obj = lock_value.as_object().ok_or_else(|| {
            ProviderError::new(LOCK_INVALID, "Conan lockfile must be a JSON object")
        })?;
        let lock_version = match lock_obj.get("version") {
            Some(Value::String(value)) if !value.trim().is_empty() => value.clone(),
            Some(Value::Number(value)) => value.to_string(),
            Some(_) => {
                return Err(ProviderError::new(
                    LOCK_INVALID,
                    "Conan lockfile `version` must be a non-empty string or number",
                ))
            }
            None => {
                return Err(ProviderError::new(
                    LOCK_INVALID,
                    "Conan lockfile requires a `version` field",
                ))
            }
        };
        if let Some(requires) = lock_obj.get("requires") {
            if !requires.is_array() {
                return Err(ProviderError::new(
                    LOCK_INVALID,
                    "Conan lockfile `requires` must be an array",
                ));
            }
        }
        let manifest_bytes = manifest_text.into_bytes();
        let lockfile_bytes = lock_text.into_bytes();
        let (profile_bytes, profile_digest) = match &self.profile {
            Some(profile) => {
                let (_path, text) =
                    read_workspace_file(&root, profile, MANIFEST_INVALID, PROVIDER_ID, "profile")?;
                if text.trim().is_empty() {
                    return Err(ProviderError::new(
                        MANIFEST_INVALID,
                        format!("Conan profile `{profile}` must not be empty"),
                    ));
                }
                let bytes = text.into_bytes();
                let digest = digest_bytes(&bytes);
                (Some(bytes), Some(digest))
            }
            None => (None, None),
        };
        Ok(ConanState {
            manifest_path: self.manifest.clone(),
            manifest_digest: digest_bytes(&manifest_bytes),
            manifest_bytes,
            lockfile_path: self.lockfile.clone(),
            lockfile_digest: digest_bytes(&lockfile_bytes),
            lockfile_bytes,
            lock_version,
            profile_path: self.profile.clone(),
            profile_bytes,
            profile_digest,
        })
    }

    fn prefix_rel(&self, ctx: &RunContext) -> String {
        dependency_prefix_rel(PROVIDER_ID, &self.binding_id, effective_toolchain_id(ctx))
    }

    fn toolchain_rel(&self, ctx: &RunContext) -> String {
        format!("{}/conan_toolchain.cmake", self.prefix_rel(ctx))
    }

    fn prefix_abs(&self, ctx: &RunContext) -> PathBuf {
        absolute_workspace_root(&ctx.workspace_root).join(self.prefix_rel(ctx))
    }

    fn resolve_conan_home(&self, ctx: &RunContext) -> Result<PathBuf, ProviderError> {
        let root = absolute_workspace_root(&ctx.workspace_root);
        let toolchain = effective_toolchain_id(ctx);
        let home = if let Some(home) = &self.conan_home {
            root.join(home).join(toolchain)
        } else {
            root.join(".polyorch/conan-home")
                .join(&self.binding_id)
                .join(toolchain)
        };
        if let Ok(meta) = fs::symlink_metadata(&home) {
            if meta.file_type().is_symlink() {
                return Err(ProviderError::new(
                    HOME_INVALID,
                    format!("Conan home must not be a symlink: {}", home.display()),
                )
                .with_detail(json!({"provider": PROVIDER_ID, "conanHome": home})));
            }
        }
        Ok(home)
    }

    fn state_details(&self, ctx: &RunContext, state: &ConanState) -> Value {
        json!({
            "manifest": self.manifest,
            "lockfile": self.lockfile,
            "profile": self.profile,
            "manifestDigest": state.manifest_digest,
            "lockfileDigest": state.lockfile_digest,
            "lockVersion": state.lock_version,
            "profileDigest": state.profile_digest,
            "tool": current_tool_identity(PROVIDER_ID, &self.program, ctx),
            "envFingerprint": ctx.env_fingerprint,
        })
    }

    fn state_fingerprint(&self, ctx: &RunContext, state: &ConanState) -> String {
        dependency_fingerprint(
            PROVIDER_ID,
            &self.binding_id,
            effective_toolchain_id(ctx),
            self.state_details(ctx, state),
        )
    }

    fn generated_profile_path(&self, home: &Path) -> PathBuf {
        home.join("profiles").join("default")
    }

    fn identity_value(&self, state: &ConanState) -> Value {
        json!({
            "provider": PROVIDER_ID,
            "manifest": self.manifest,
            "lockfile": self.lockfile,
            "profile": self.profile,
            "manifestDigest": state.manifest_digest,
            "lockfileDigest": state.lockfile_digest,
            "lockVersion": state.lock_version,
            "profileDigest": state.profile_digest,
        })
    }

    fn contributions(
        &self,
        ctx: &RunContext,
        state: &ConanState,
    ) -> Result<Vec<ProviderContribution>, ProviderError> {
        let home = self.resolve_conan_home(ctx)?;
        let mut env = std::collections::BTreeMap::new();
        env.insert(
            "CONAN_HOME".to_string(),
            home.to_string_lossy().into_owned(),
        );
        Ok(vec![
            ProviderContribution::EnvDelta {
                provider: PROVIDER_ID.into(),
                env,
            },
            ProviderContribution::Prefix {
                provider: PROVIDER_ID.into(),
                path: self.prefix_rel(ctx),
            },
            ProviderContribution::ToolchainFile {
                provider: PROVIDER_ID.into(),
                path: self.toolchain_rel(ctx),
            },
            ProviderContribution::LockIdentity {
                provider: PROVIDER_ID.into(),
                identity: self.identity_value(state),
            },
        ])
    }

    fn tool(&self, ctx: &RunContext) -> Result<ResolvedTool, ProviderError> {
        let path = resolve_tool(PROVIDER_ID, &self.program, ctx)?;
        Ok(ResolvedTool {
            name: self.program.clone(),
            path: Some(path.to_string_lossy().into_owned()),
            version: None,
        })
    }

    fn materialize(&self, ctx: &RunContext) -> Result<MaterializeOutcome, ProviderError> {
        if ctx.mode == Mode::Frozen {
            return Err(ProviderError::new(
                "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED",
                "Conan dependency materialization is forbidden under --frozen",
            )
            .with_help("Materialize dependencies in default/`--locked` mode before `--frozen`."));
        }
        let state = self.load_state(ctx)?;
        let program = resolve_tool(PROVIDER_ID, &self.program, ctx)?;
        let root = absolute_workspace_root(&ctx.workspace_root);
        let home = self.resolve_conan_home(ctx)?;
        if let Ok(meta) = fs::symlink_metadata(&home) {
            if meta.file_type().is_symlink() {
                return Err(ProviderError::new(
                    HOME_INVALID,
                    format!("Conan home must not be a symlink: {}", home.display()),
                )
                .with_detail(json!({"provider": PROVIDER_ID, "conanHome": home})));
            }
        }
        polyorch_core::provenance::ensure_private_dir(&home).map_err(|error| {
            ProviderError::new(
                HOME_INVALID,
                format!(
                    "cannot create Conan home `{}`: {}",
                    home.display(),
                    error.diagnostic.message
                ),
            )
            .with_detail(json!({"provider": PROVIDER_ID, "conanHome": home}))
        })?;
        let prefix = self.prefix_abs(ctx);
        fs::create_dir_all(&prefix).map_err(|error| {
            ProviderError::new(
                INSTALL_FAILED,
                format!(
                    "cannot create Conan output folder `{}`: {error}",
                    prefix.display()
                ),
            )
        })?;
        let mut run_ctx = ctx.clone();
        run_ctx.env.insert(
            "CONAN_HOME".to_string(),
            home.to_string_lossy().into_owned(),
        );
        let mut logs = String::new();
        let toolchain = effective_toolchain_id(ctx);
        if self.profile.is_none() {
            let profile_path = self.generated_profile_path(&home);
            match ctx.mode {
                Mode::Default => {
                    if !generated_profile_valid(
                        &root,
                        &self.binding_id,
                        toolchain,
                        &home,
                        &profile_path,
                    ) {
                        let args = vec![
                            "profile".to_string(),
                            "detect".to_string(),
                            "--force".to_string(),
                        ];
                        let detect = run_native_tool(
                            PROVIDER_ID,
                            INSTALL_FAILED,
                            &program,
                            &args,
                            &run_ctx,
                            &root,
                        )?;
                        logs.push_str(&String::from_utf8_lossy(&detect.stdout));
                        logs.push_str(&String::from_utf8_lossy(&detect.stderr));
                        snapshot_unchanged(
                            &root,
                            &state.manifest_path,
                            &state.manifest_bytes,
                            PROVIDER_ID,
                        )?;
                        snapshot_unchanged(
                            &root,
                            &state.lockfile_path,
                            &state.lockfile_bytes,
                            PROVIDER_ID,
                        )?;
                        if !profile_path.is_file() {
                            return Err(ProviderError::new(
                                INSTALL_FAILED,
                                format!(
                                    "Conan profile detect did not create `{}`",
                                    profile_path.display()
                                ),
                            ));
                        }
                        let digest = profile_digest(&profile_path)?;
                        write_generated_profile_record(
                            &root,
                            &ctx.platform,
                            &self.binding_id,
                            toolchain,
                            &home,
                            &profile_path,
                            &digest,
                        )?;
                    }
                }
                Mode::Locked => {
                    if !generated_profile_valid(
                        &root,
                        &self.binding_id,
                        toolchain,
                        &home,
                        &profile_path,
                    ) {
                        return Err(verify_failure(
                            ctx.mode,
                            "generated Conan profile is missing or changed; run default materialization",
                        )
                        .with_detail(json!({
                            "provider": PROVIDER_ID,
                            "conanHome": home,
                            "profile": "profiles/default",
                        })));
                    }
                }
                Mode::Frozen => unreachable!("frozen rejected above"),
            }
        }
        let mut args = vec![
            "install".to_string(),
            self.manifest.clone(),
            "--lockfile".to_string(),
            self.lockfile.clone(),
            "--output-folder".to_string(),
            self.prefix_rel(ctx),
        ];
        if let Some(profile) = &self.profile {
            args.push("--profile:host".to_string());
            args.push(profile.clone());
            args.push("--profile:build".to_string());
            args.push(profile.clone());
        }
        let output = run_native_tool(
            PROVIDER_ID,
            INSTALL_FAILED,
            &program,
            &args,
            &run_ctx,
            &root,
        )?;
        logs.push_str(&String::from_utf8_lossy(&output.stdout));
        logs.push_str(&String::from_utf8_lossy(&output.stderr));
        snapshot_unchanged(
            &root,
            &state.manifest_path,
            &state.manifest_bytes,
            PROVIDER_ID,
        )?;
        snapshot_unchanged(
            &root,
            &state.lockfile_path,
            &state.lockfile_bytes,
            PROVIDER_ID,
        )?;
        if let (Some(profile), Some(bytes)) = (&state.profile_path, &state.profile_bytes) {
            snapshot_unchanged(&root, profile, bytes, PROVIDER_ID)?;
        }
        let fingerprint = self.state_fingerprint(ctx, &state);
        write_dependency_state(
            &root,
            &ctx.platform,
            PROVIDER_ID,
            &self.binding_id,
            toolchain,
            &fingerprint,
            self.state_details(ctx, &state),
            INSTALL_FAILED,
        )?;
        Ok(MaterializeOutcome {
            provider: PROVIDER_ID.into(),
            success: true,
            exit_code: output.status.code(),
            logs,
            diagnostics: Vec::new(),
            contributions: self.contributions(ctx, &state)?,
        })
    }
}

impl DependencyProvider for ConanProvider {
    fn id(&self) -> &str {
        PROVIDER_ID
    }

    fn capability(&self) -> CapabilityCard {
        CapabilityCard {
            face: Face::Dependency,
            verbs: Vec::new(),
            readonly_probe: true,
            probe_requires_configure: false,
            supports_job_hint: false,
            supports_cancel: false,
            supports_events: false,
            contribution_kinds: vec![
                ContributionKind::EnvDelta,
                ContributionKind::Prefix,
                ContributionKind::ToolchainFile,
                ContributionKind::LockIdentity,
            ],
            declares_outputs: false,
            network_required: true,
            protocol_contract: BUILTIN_CONTRACT.into(),
            owns_dependencies: true,
        }
    }

    fn probe_readonly(&self, ctx: &RunContext) -> Result<ProviderProbe, ProviderError> {
        let state = self.load_state(ctx)?;
        Ok(ProviderProbe {
            provider: PROVIDER_ID.into(),
            manifest: Some(self.manifest.clone()),
            lockfile: Some(self.lockfile.clone()),
            environment: self.profile.clone(),
            locked: true,
            contributions: self.contributions(ctx, &state)?,
            native_identity: Some(self.identity_value(&state)),
            diagnostics: Vec::new(),
        })
    }

    fn resolve(&self, ctx: &RunContext) -> Result<ResolvedDependencies, ProviderError> {
        let state = self.load_state(ctx)?;
        let tool = self.tool(ctx)?;
        Ok(ResolvedDependencies {
            provider: PROVIDER_ID.into(),
            locked: true,
            manifest: self.manifest.clone(),
            lockfile: Some(self.lockfile.clone()),
            tools: vec![tool],
            contributions: self.contributions(ctx, &state)?,
        })
    }

    fn materialize_locked(&self, ctx: &RunContext) -> Result<MaterializeOutcome, ProviderError> {
        self.materialize(ctx)
    }

    fn verify_locked(&self, ctx: &RunContext) -> Result<VerifyOutcome, ProviderError> {
        let state = self.load_state(ctx)?;
        let root = absolute_workspace_root(&ctx.workspace_root);
        let toolchain_id = effective_toolchain_id(ctx);
        let home = self.resolve_conan_home(ctx)?;
        if !home.is_dir() {
            return Err(verify_failure(
                ctx.mode,
                format!("Conan home `{}` is missing", home.display()),
            )
            .with_detail(json!({"provider": PROVIDER_ID, "conanHome": home})));
        }
        let _ = resolve_tool(PROVIDER_ID, &self.program, ctx)?;
        if self.profile.is_none() {
            let profile_path = self.generated_profile_path(&home);
            if !generated_profile_valid(&root, &self.binding_id, toolchain_id, &home, &profile_path)
            {
                return Err(verify_failure(
                    ctx.mode,
                    "generated Conan profile is missing or changed",
                )
                .with_detail(json!({
                    "provider": PROVIDER_ID,
                    "conanHome": home,
                    "profile": "profiles/default",
                    "toolchain": toolchain_id,
                })));
            }
        }
        let prefix = self.prefix_abs(ctx);
        let toolchain = root.join(self.toolchain_rel(ctx));
        if !prefix.is_dir() || !toolchain.is_file() {
            return Err(verify_failure(
                ctx.mode,
                format!(
                    "Conan dependency output folder `{}` or toolchain file is missing",
                    self.prefix_rel(ctx)
                ),
            )
            .with_detail(json!({
                "provider": PROVIDER_ID,
                "prefix": self.prefix_rel(ctx),
                "toolchain": self.toolchain_rel(ctx),
            })));
        }
        let fingerprint = self.state_fingerprint(ctx, &state);
        if !dependency_state_matches(
            &root,
            PROVIDER_ID,
            &self.binding_id,
            toolchain_id,
            &fingerprint,
        ) {
            return Err(verify_failure(
                ctx.mode,
                format!(
                    "Conan dependency state for `{}` is missing or changed",
                    self.binding_id
                ),
            )
            .with_detail(json!({
                "provider": PROVIDER_ID,
                "id": self.binding_id,
                "toolchain": toolchain_id,
            })));
        }
        Ok(VerifyOutcome {
            provider: PROVIDER_ID.into(),
            verified: true,
            locked: true,
            contributions: self.contributions(ctx, &state)?,
            diagnostics: Vec::new(),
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

    fn state_roots(&self, ctx: &RunContext) -> Vec<crate::state_roots::StateRootSpec> {
        use crate::state_roots::{StateRootRole, StateRootSpec};
        let toolchain = effective_toolchain_id(ctx);
        let home = if let Some(base) = &self.conan_home {
            format!("{base}/{toolchain}")
        } else {
            format!(".polyorch/conan-home/{}/{toolchain}", self.binding_id)
        };
        vec![
            StateRootSpec::new(StateRootRole::Prefix, self.prefix_rel(ctx)),
            StateRootSpec::new(StateRootRole::Home, home),
        ]
    }

    fn required_outputs(&self, ctx: &RunContext) -> Vec<String> {
        vec![self.toolchain_rel(ctx)]
    }

    fn completion_fingerprint(&self, ctx: &RunContext) -> Result<String, ProviderError> {
        let state = self.load_state(ctx)?;
        Ok(self.state_fingerprint(ctx, &state))
    }

    fn preflight_rebuild(&self, ctx: &RunContext) -> Result<(), ProviderError> {
        if self.profile.is_none() && ctx.mode == Mode::Locked {
            let root = absolute_workspace_root(&ctx.workspace_root);
            let toolchain_id = effective_toolchain_id(ctx);
            let home = self.resolve_conan_home(ctx)?;
            let profile_path = self.generated_profile_path(&home);
            if !generated_profile_valid(&root, &self.binding_id, toolchain_id, &home, &profile_path)
            {
                return Err(verify_failure(
                    ctx.mode,
                    "generated Conan profile is missing or changed; run default materialization",
                )
                .with_detail(json!({
                    "provider": PROVIDER_ID,
                    "conanHome": home,
                    "profile": "profiles/default",
                    "toolchain": toolchain_id,
                })));
            }
        }
        Ok(())
    }

    fn after_state_backup(
        &self,
        ctx: &RunContext,
        workspace_root: &Path,
        backup_roots: &[(crate::state_roots::StateRootRole, String)],
    ) -> Result<(), ProviderError> {
        if self.profile.is_some() {
            return Ok(());
        }
        let Some((_, backup_home)) = backup_roots
            .iter()
            .find(|(role, _)| *role == crate::state_roots::StateRootRole::Home)
        else {
            return Ok(());
        };
        let old_profile = format!("{backup_home}/profiles/default");
        let Ok(bytes) =
            polyorch_core::state_fs::read_private_file(workspace_root, &old_profile, 1024 * 1024)
        else {
            return Ok(());
        };
        let toolchain = effective_toolchain_id(ctx);
        let home_rel = if let Some(base) = &self.conan_home {
            format!("{base}/{toolchain}")
        } else {
            format!(".polyorch/conan-home/{}/{toolchain}", self.binding_id)
        };
        let live_profile = format!("{home_rel}/profiles/default");
        polyorch_core::state_fs::write_private_file(workspace_root, &live_profile, &bytes)
            .map_err(|error| ProviderError::new(HOME_INVALID, error.diagnostic.message))
    }

    fn explain(&self, ctx: &RunContext) -> Result<ProviderExplanation, ProviderError> {
        let state = self.load_state(ctx)?;
        Ok(ProviderExplanation {
            provider: PROVIDER_ID.into(),
            locked: true,
            manifest: self.manifest.clone(),
            lockfile: Some(self.lockfile.clone()),
            tools: Vec::new(),
            contributions: self.contributions(ctx, &state)?,
            native_identity: Some(self.identity_value(&state)),
        })
    }
}

/// Merge contributions from a Conan + environment provider composition.
pub fn merge_conan_contributions(
    contributions: &[ProviderContribution],
) -> Result<crate::MergedContributions, ProviderError> {
    merge_contributions(contributions)
}

fn verify_failure(mode: Mode, message: impl Into<String>) -> ProviderError {
    let code = if mode.is_frozen() {
        "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"
    } else {
        VERIFY_FAILED
    };
    ProviderError::new(code, message)
}

fn profile_digest(path: &Path) -> Result<String, ProviderError> {
    let bytes = fs::read(path).map_err(|error| {
        ProviderError::new(
            INSTALL_FAILED,
            format!("cannot read Conan profile `{}`: {error}", path.display()),
        )
    })?;
    Ok(digest_bytes(&bytes))
}

fn generated_profile_valid(
    root: &Path,
    binding_id: &str,
    toolchain_id: &str,
    home: &Path,
    profile_path: &Path,
) -> bool {
    let Some(record) = load_generated_profile_record(root, binding_id, toolchain_id) else {
        return false;
    };
    let home_text = home.to_string_lossy();
    if record.get("home").and_then(Value::as_str) != Some(home_text.as_ref()) {
        return false;
    }
    let Some(recorded) = record.get("profileDigest").and_then(Value::as_str) else {
        return false;
    };
    if !profile_path.is_file() {
        return false;
    }
    profile_digest(profile_path)
        .map(|digest| digest == recorded)
        .unwrap_or(false)
}

fn load_generated_profile_record(
    root: &Path,
    binding_id: &str,
    toolchain_id: &str,
) -> Option<Value> {
    let value = load_local_state(root)?;
    value
        .get("conanProfiles")?
        .as_array()?
        .iter()
        .find(|record| {
            record.get("id").and_then(Value::as_str) == Some(binding_id)
                && record.get("toolchain").and_then(Value::as_str) == Some(toolchain_id)
        })
        .cloned()
}

#[allow(clippy::too_many_arguments)]
fn sibling(manifest: &str, sibling_name: &str) -> String {
    match manifest.rsplit_once('/') {
        Some((dir, _)) if !dir.is_empty() => format!("{dir}/{sibling_name}"),
        _ => sibling_name.to_string(),
    }
}

fn write_generated_profile_record(
    root: &Path,
    platform: &str,
    binding_id: &str,
    toolchain_id: &str,
    home: &Path,
    profile_path: &Path,
    digest: &str,
) -> Result<(), ProviderError> {
    let profile_rel = profile_path
        .strip_prefix(home)
        .map(|rel| rel.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "profiles/default".to_string());
    update_local_state(root, platform, INSTALL_FAILED, |map| {
        let mut profiles = map
            .get("conanProfiles")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        profiles.retain(|record| {
            !(record.get("id").and_then(Value::as_str) == Some(binding_id)
                && record.get("toolchain").and_then(Value::as_str) == Some(toolchain_id))
        });
        profiles.push(json!({
            "id": binding_id,
            "toolchain": toolchain_id,
            "provider": PROVIDER_ID,
            "home": home.to_string_lossy(),
            "profile": profile_rel,
            "profileDigest": digest,
            "generated": true,
        }));
        map.insert("conanProfiles".into(), Value::Array(profiles));
    })
}

// Keep Path imported for callers that reason over host paths in diagnostics.
#[allow(dead_code)]
fn _path_marker(_: &Path) {}
