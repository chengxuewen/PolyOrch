//! vcpkg DependencyProvider: manifest/baseline remain authoritative; no second lock.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::dependency::{
    dependency_prefix_rel, read_workspace_file, resolve_tool, run_native_tool, snapshot_unchanged,
    validate_dependency_binding_id, validate_dependency_manifest, validate_optional_triplet,
    DependencyProvider, ProviderExplanation, ResolvedDependencies,
};
use crate::{
    absolute_workspace_root, merge_contributions, CapabilityCard, ContributionKind, Face,
    LockIdentity, MaterializeOutcome, Mode, ProviderContribution, ProviderError, ProviderProbe,
    ResolvedTool, RunContext, VerifyOutcome, BUILTIN_CONTRACT,
};
use polyorch_core::digest::digest_bytes;

const PROVIDER_ID: &str = "vcpkg";
const MANIFEST_INVALID: &str = "POLYORCH_PROVIDER_VCPKG_MANIFEST_INVALID";
const INSTALL_FAILED: &str = "POLYORCH_PROVIDER_VCPKG_INSTALL_FAILED";
const VERIFY_FAILED: &str = "POLYORCH_PROVIDER_VCPKG_VERIFY_FAILED";

#[derive(Debug, Clone)]
pub struct VcpkgProvider {
    binding_id: String,
    manifest: String,
    triplet: Option<String>,
    program: String,
}

#[derive(Debug, Clone)]
struct VcpkgState {
    manifest: PathBuf,
    manifest_path: String,
    manifest_bytes: Vec<u8>,
    manifest_digest: String,
    name: String,
    builtin_baseline: Option<String>,
    dependencies: usize,
}

impl VcpkgProvider {
    pub fn from_binding(
        binding_id: &str,
        manifest: Option<&str>,
        lockfile: Option<&str>,
        profile: Option<&str>,
        triplet: Option<&str>,
    ) -> Result<Self, ProviderError> {
        validate_dependency_binding_id(PROVIDER_ID, binding_id)?;
        if lockfile.is_some() {
            return Err(ProviderError::new(
                "POLYORCH_CONFIG_INVALID_VALUE",
                "vcpkg uses manifest builtin-baseline; deps.lockfile is not supported",
            ));
        }
        if profile.is_some() {
            return Err(ProviderError::new(
                "POLYORCH_CONFIG_INVALID_VALUE",
                "vcpkg does not use Conan profiles; deps.profile is not supported",
            ));
        }
        validate_optional_triplet(PROVIDER_ID, triplet)?;
        let manifest = validate_dependency_manifest(manifest, "vcpkg.json")?;
        Ok(Self {
            binding_id: binding_id.to_string(),
            manifest,
            triplet: triplet.map(str::to_string),
            program: "vcpkg".into(),
        })
    }

    pub fn with_program(mut self, program: impl Into<String>) -> Self {
        self.program = program.into();
        self
    }

    pub fn manifest_rel(&self) -> &str {
        &self.manifest
    }

    pub fn triplet(&self) -> Option<&str> {
        self.triplet.as_deref()
    }

    fn load_state(&self, ctx: &RunContext) -> Result<VcpkgState, ProviderError> {
        let root = absolute_workspace_root(&ctx.workspace_root);
        let (manifest_path_abs, text) = read_workspace_file(
            &root,
            &self.manifest,
            MANIFEST_INVALID,
            PROVIDER_ID,
            "manifest",
        )?;
        let manifest_bytes = text.as_bytes().to_vec();
        let value: Value = serde_json::from_str(&text).map_err(|error| {
            ProviderError::new(
                MANIFEST_INVALID,
                format!(
                    "vcpkg manifest `{}` is not valid JSON: {error}",
                    self.manifest
                ),
            )
            .with_detail(json!({"provider": PROVIDER_ID, "manifest": self.manifest}))
        })?;
        let obj = value.as_object().ok_or_else(|| {
            ProviderError::new(MANIFEST_INVALID, "vcpkg manifest must be a JSON object")
        })?;
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                ProviderError::new(
                    MANIFEST_INVALID,
                    "vcpkg manifest requires a non-empty string `name`",
                )
            })?
            .to_string();
        let builtin_baseline = match obj.get("builtin-baseline") {
            Some(Value::String(value)) if !value.trim().is_empty() => Some(value.clone()),
            Some(Value::String(_)) => {
                return Err(ProviderError::new(
                    MANIFEST_INVALID,
                    "vcpkg manifest `builtin-baseline` must not be empty",
                ))
            }
            Some(_) => {
                return Err(ProviderError::new(
                    MANIFEST_INVALID,
                    "vcpkg manifest `builtin-baseline` must be a string",
                ))
            }
            None => None,
        };
        let dependencies = match obj.get("dependencies") {
            None => 0,
            Some(Value::Array(items)) => items.len(),
            Some(_) => {
                return Err(ProviderError::new(
                    MANIFEST_INVALID,
                    "vcpkg manifest `dependencies` must be an array",
                ))
            }
        };
        let manifest_digest = digest_bytes(&manifest_bytes);
        Ok(VcpkgState {
            manifest: manifest_path_abs,
            manifest_path: self.manifest.clone(),
            manifest_bytes,
            manifest_digest,
            name,
            builtin_baseline,
            dependencies,
        })
    }

    fn prefix_rel(&self) -> String {
        dependency_prefix_rel(PROVIDER_ID, &self.binding_id)
    }

    fn prefix_abs(&self, ctx: &RunContext) -> PathBuf {
        absolute_workspace_root(&ctx.workspace_root).join(self.prefix_rel())
    }

    fn effective_triplet(&self, ctx: &RunContext) -> String {
        self.triplet
            .clone()
            .unwrap_or_else(|| default_triplet_for_platform(&ctx.platform).to_string())
    }

    fn identity_value(&self, state: &VcpkgState) -> Value {
        json!({
            "provider": PROVIDER_ID,
            "manifest": self.manifest,
            "triplet": self.triplet,
            "manifestDigest": state.manifest_digest,
            "builtinBaseline": state.builtin_baseline,
        })
    }

    fn contributions(&self, ctx: &RunContext, state: &VcpkgState) -> Vec<ProviderContribution> {
        let prefix_rel = self.prefix_rel();
        let installed_prefix_rel = format!("{prefix_rel}/{}", self.effective_triplet(ctx));
        let prefix_abs = self.prefix_abs(ctx);
        let mut env = std::collections::BTreeMap::new();
        env.insert(
            "VCPKG_INSTALLED_DIR".to_string(),
            prefix_abs.to_string_lossy().into_owned(),
        );
        vec![
            ProviderContribution::EnvDelta {
                provider: PROVIDER_ID.into(),
                env,
            },
            ProviderContribution::Prefix {
                provider: PROVIDER_ID.into(),
                path: installed_prefix_rel,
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
                "vcpkg dependency materialization is forbidden under --frozen",
            )
            .with_help("Materialize dependencies in default/`--locked` mode before `--frozen`."));
        }
        let state = self.load_state(ctx)?;
        let program = resolve_tool(PROVIDER_ID, &self.program, ctx)?;
        let root = absolute_workspace_root(&ctx.workspace_root);
        let prefix = self.prefix_abs(ctx);
        let manifest_root = state
            .manifest
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| root.clone());
        fs::create_dir_all(&prefix).map_err(|error| {
            ProviderError::new(
                INSTALL_FAILED,
                format!(
                    "cannot create vcpkg install root `{}`: {error}",
                    prefix.display()
                ),
            )
        })?;
        let mut args = vec!["install".to_string()];
        args.push(format!("--triplet={}", self.effective_triplet(ctx)));
        args.push(format!("--x-manifest-root={}", manifest_root.display()));
        args.push(format!("--x-install-root={}", prefix.display()));
        let output = run_native_tool(PROVIDER_ID, INSTALL_FAILED, &program, &args, ctx, &root)?;
        snapshot_unchanged(
            &root,
            &state.manifest_path,
            &state.manifest_bytes,
            PROVIDER_ID,
        )?;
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
            contributions: self.contributions(ctx, &state),
        })
    }
}

impl DependencyProvider for VcpkgProvider {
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
            lockfile: None,
            environment: self.triplet.clone(),
            locked: true,
            contributions: self.contributions(ctx, &state),
            native_identity: Some(json!({
                "provider": PROVIDER_ID,
                "manifest": self.manifest,
                "triplet": self.triplet,
                "manifestDigest": state.manifest_digest,
                "name": state.name,
                "builtinBaseline": state.builtin_baseline,
                "dependencyCount": state.dependencies,
            })),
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
            lockfile: None,
            tools: vec![tool],
            contributions: self.contributions(ctx, &state),
        })
    }

    fn materialize_locked(&self, ctx: &RunContext) -> Result<MaterializeOutcome, ProviderError> {
        self.materialize(ctx)
    }

    fn verify_locked(&self, ctx: &RunContext) -> Result<VerifyOutcome, ProviderError> {
        let state = self.load_state(ctx)?;
        let prefix = self.prefix_abs(ctx);
        if !prefix.is_dir() {
            let code = if ctx.mode == Mode::Frozen {
                "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"
            } else {
                VERIFY_FAILED
            };
            return Err(ProviderError::new(
                code,
                format!(
                    "vcpkg dependency prefix `{}` is not materialized",
                    self.prefix_rel()
                ),
            )
            .with_detail(json!({"provider": PROVIDER_ID, "prefix": self.prefix_rel()})));
        }
        Ok(VerifyOutcome {
            provider: PROVIDER_ID.into(),
            verified: true,
            locked: true,
            contributions: self.contributions(ctx, &state),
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
            lockfile: None,
            tools: Vec::new(),
            contributions: self.contributions(ctx, &state),
            native_identity: Some(json!({
                "provider": PROVIDER_ID,
                "manifest": self.manifest,
                "triplet": self.triplet,
                "manifestDigest": state.manifest_digest,
                "name": state.name,
                "builtinBaseline": state.builtin_baseline,
                "dependencyCount": state.dependencies,
            })),
        })
    }
}

fn default_triplet_for_platform(platform: &str) -> &'static str {
    match platform {
        "linux-x64" => "x64-linux",
        "linux-arm64" => "arm64-linux",
        "macos-x64" => "x64-osx",
        "macos-arm64" => "arm64-osx",
        "windows-x64" => "x64-windows",
        "android-arm64" => "arm64-android",
        "ios-arm64" => "arm64-ios",
        _ => "x64-linux",
    }
}

/// Merge contributions from a vcpkg + environment provider composition.
pub fn merge_vcpkg_contributions(
    contributions: &[ProviderContribution],
) -> Result<crate::MergedContributions, ProviderError> {
    merge_contributions(contributions)
}
