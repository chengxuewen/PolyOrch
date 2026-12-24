//! Conan DependencyProvider: native manifest/lock/profile remain authoritative.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::dependency::{
    dependency_prefix_rel, read_workspace_file, resolve_tool, run_native_tool, snapshot_unchanged,
    validate_dependency_binding_id, validate_dependency_manifest, DependencyProvider,
    ProviderExplanation, ResolvedDependencies,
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

#[derive(Debug, Clone)]
pub struct ConanProvider {
    binding_id: String,
    manifest: String,
    lockfile: String,
    profile: Option<String>,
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
            program: "conan".into(),
        })
    }

    pub fn with_program(mut self, program: impl Into<String>) -> Self {
        self.program = program.into();
        self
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

    fn prefix_rel(&self) -> String {
        dependency_prefix_rel(PROVIDER_ID, &self.binding_id)
    }

    fn toolchain_rel(&self) -> String {
        format!("{}/conan_toolchain.cmake", self.prefix_rel())
    }

    fn prefix_abs(&self, ctx: &RunContext) -> PathBuf {
        absolute_workspace_root(&ctx.workspace_root).join(self.prefix_rel())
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

    fn contributions(&self, state: &ConanState) -> Vec<ProviderContribution> {
        vec![
            ProviderContribution::Prefix {
                provider: PROVIDER_ID.into(),
                path: self.prefix_rel(),
            },
            ProviderContribution::ToolchainFile {
                provider: PROVIDER_ID.into(),
                path: self.toolchain_rel(),
            },
            ProviderContribution::LockIdentity {
                provider: PROVIDER_ID.into(),
                identity: self.identity_value(state),
            },
        ]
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
        let mut args = vec![
            "install".to_string(),
            self.manifest.clone(),
            "--lockfile".to_string(),
            self.lockfile.clone(),
            "--output-folder".to_string(),
            self.prefix_rel(),
        ];
        if let Some(profile) = &self.profile {
            args.push("--profile:host".to_string());
            args.push(profile.clone());
            args.push("--profile:build".to_string());
            args.push(profile.clone());
        }
        let output = run_native_tool(PROVIDER_ID, INSTALL_FAILED, &program, &args, ctx, &root)?;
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
            contributions: self.contributions(&state),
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
            contributions: self.contributions(&state),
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
            contributions: self.contributions(&state),
        })
    }

    fn materialize_locked(&self, ctx: &RunContext) -> Result<MaterializeOutcome, ProviderError> {
        self.materialize(ctx)
    }

    fn verify_locked(&self, ctx: &RunContext) -> Result<VerifyOutcome, ProviderError> {
        let state = self.load_state(ctx)?;
        let prefix = self.prefix_abs(ctx);
        let toolchain = absolute_workspace_root(&ctx.workspace_root).join(self.toolchain_rel());
        if !prefix.is_dir() || !toolchain.is_file() {
            let code = if ctx.mode == Mode::Frozen {
                "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"
            } else {
                VERIFY_FAILED
            };
            return Err(ProviderError::new(
                code,
                format!(
                    "Conan dependency output folder `{}` or toolchain file is missing",
                    self.prefix_rel()
                ),
            )
            .with_detail(json!({
                "provider": PROVIDER_ID,
                "prefix": self.prefix_rel(),
                "toolchain": self.toolchain_rel(),
            })));
        }
        Ok(VerifyOutcome {
            provider: PROVIDER_ID.into(),
            verified: true,
            locked: true,
            contributions: self.contributions(&state),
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

    fn explain(&self, ctx: &RunContext) -> Result<ProviderExplanation, ProviderError> {
        let state = self.load_state(ctx)?;
        Ok(ProviderExplanation {
            provider: PROVIDER_ID.into(),
            locked: true,
            manifest: self.manifest.clone(),
            lockfile: Some(self.lockfile.clone()),
            tools: Vec::new(),
            contributions: self.contributions(&state),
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

fn sibling(manifest: &str, sibling_name: &str) -> String {
    match manifest.rsplit_once('/') {
        Some((dir, _)) if !dir.is_empty() => format!("{dir}/{sibling_name}"),
        _ => sibling_name.to_string(),
    }
}

// Keep Path imported for callers that reason over host paths in diagnostics.
#[allow(dead_code)]
fn _path_marker(_: &Path) {}
