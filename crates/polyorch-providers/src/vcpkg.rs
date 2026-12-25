//! vcpkg DependencyProvider: manifest/baseline remain authoritative; no second lock.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::dependency::{
    current_tool_identity, dependency_cache_rel, dependency_fingerprint, dependency_prefix_rel,
    dependency_state_matches, effective_toolchain_id, read_workspace_file, resolve_tool,
    run_native_tool, snapshot_unchanged, validate_dependency_binding_id,
    validate_dependency_manifest, validate_optional_triplet, write_dependency_state,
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
const ROOT_MISSING: &str = "POLYORCH_PROVIDER_VCPKG_ROOT_MISSING";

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

    fn prefix_rel(&self, ctx: &RunContext) -> String {
        dependency_prefix_rel(PROVIDER_ID, &self.binding_id, effective_toolchain_id(ctx))
    }

    fn prefix_abs(&self, ctx: &RunContext) -> PathBuf {
        absolute_workspace_root(&ctx.workspace_root).join(self.prefix_rel(ctx))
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

    fn cache_root(&self, ctx: &RunContext) -> PathBuf {
        absolute_workspace_root(&ctx.workspace_root).join(dependency_cache_rel(
            PROVIDER_ID,
            &self.binding_id,
            effective_toolchain_id(ctx),
        ))
    }

    fn state_details(&self, ctx: &RunContext, state: &VcpkgState) -> Value {
        json!({
            "manifest": self.manifest,
            "manifestDigest": state.manifest_digest,
            "triplet": self.effective_triplet(ctx),
            "configTriplet": self.triplet,
            "builtinBaseline": state.builtin_baseline,
            "tool": current_tool_identity(PROVIDER_ID, &self.program, ctx),
            "envFingerprint": ctx.env_fingerprint,
        })
    }

    fn state_fingerprint(&self, ctx: &RunContext, state: &VcpkgState) -> String {
        dependency_fingerprint(
            PROVIDER_ID,
            &self.binding_id,
            effective_toolchain_id(ctx),
            self.state_details(ctx, state),
        )
    }

    fn vcpkg_env(&self, ctx: &RunContext, root: Option<&Path>) -> BTreeMap<String, String> {
        let mut env = BTreeMap::new();
        if let Some(root) = root {
            env.insert(
                "VCPKG_ROOT".to_string(),
                root.to_string_lossy().into_owned(),
            );
        } else if let Some(explicit) = ctx.env.get("VCPKG_ROOT").filter(|v| !v.is_empty()) {
            env.insert("VCPKG_ROOT".to_string(), explicit.clone());
        }
        let cache_root = self.cache_root(ctx);
        let system_source = matches!(ctx.tool_source, Some(crate::ToolSource::System));
        for (key, default) in [
            ("VCPKG_DOWNLOADS", cache_root.join("downloads")),
            (
                "VCPKG_DEFAULT_BINARY_CACHE",
                cache_root.join("binary-cache"),
            ),
        ] {
            if !system_source {
                if let Some(value) = ctx.env.get(key).filter(|v| !v.is_empty()) {
                    env.insert(key.to_string(), value.clone());
                    continue;
                }
            }
            env.insert(key.to_string(), default.to_string_lossy().into_owned());
        }
        env.insert(
            "VCPKG_INSTALLED_DIR".to_string(),
            self.prefix_abs(ctx).to_string_lossy().into_owned(),
        );
        env
    }

    fn contributions(
        &self,
        ctx: &RunContext,
        state: &VcpkgState,
        root: Option<&Path>,
    ) -> Vec<ProviderContribution> {
        let prefix_rel = self.prefix_rel(ctx);
        let installed_prefix_rel = format!("{prefix_rel}/{}", self.effective_triplet(ctx));
        vec![
            ProviderContribution::EnvDelta {
                provider: PROVIDER_ID.into(),
                env: self.vcpkg_env(ctx, root),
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
        let vcpkg_root = resolve_vcpkg_root(ctx, &program)?;
        let root = absolute_workspace_root(&ctx.workspace_root);
        let prefix = self.prefix_abs(ctx);
        let manifest_root = state
            .manifest
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| root.clone());
        let cache_root = self.cache_root(ctx);
        let buildtrees = cache_root.join("buildtrees");
        let packages = cache_root.join("packages");
        fs::create_dir_all(&prefix).map_err(|error| {
            ProviderError::new(
                INSTALL_FAILED,
                format!(
                    "cannot create vcpkg install root `{}`: {error}",
                    prefix.display()
                ),
            )
        })?;
        let mut run_ctx = ctx.clone();
        if matches!(ctx.tool_source, Some(crate::ToolSource::System)) {
            for key in [
                "VCPKG_DOWNLOADS",
                "VCPKG_DEFAULT_BINARY_CACHE",
                "VCPKG_BINARY_SOURCES",
                "VCPKG_ASSET_SOURCES",
                "X_VCPKG_ASSET_SOURCES",
                "VCPKG_BINARY_SOURCES_SECRET",
            ] {
                run_ctx.env.remove(key);
            }
        }
        for (key, value) in self.vcpkg_env(ctx, Some(&vcpkg_root)) {
            run_ctx.env.insert(key, value);
        }
        for key in ["VCPKG_DOWNLOADS", "VCPKG_DEFAULT_BINARY_CACHE"] {
            if let Some(value) = run_ctx.env.get(key) {
                fs::create_dir_all(value).map_err(|error| {
                    ProviderError::new(
                        INSTALL_FAILED,
                        format!("cannot create vcpkg cache directory `{value}`: {error}"),
                    )
                })?;
            }
        }
        for dir in [&buildtrees, &packages] {
            fs::create_dir_all(dir).map_err(|error| {
                ProviderError::new(
                    INSTALL_FAILED,
                    format!(
                        "cannot create vcpkg scratch directory `{}`: {error}",
                        dir.display()
                    ),
                )
            })?;
        }
        let mut args = vec!["install".to_string()];
        args.push(format!("--triplet={}", self.effective_triplet(ctx)));
        args.push(format!("--x-manifest-root={}", manifest_root.display()));
        args.push(format!("--x-install-root={}", prefix.display()));
        args.push(format!("--x-buildtrees-root={}", buildtrees.display()));
        args.push(format!("--x-packages-root={}", packages.display()));
        let output = run_native_tool(
            PROVIDER_ID,
            INSTALL_FAILED,
            &program,
            &args,
            &run_ctx,
            &root,
        )?;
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
        let fingerprint = self.state_fingerprint(ctx, &state);
        write_dependency_state(
            &root,
            &ctx.platform,
            PROVIDER_ID,
            &self.binding_id,
            effective_toolchain_id(ctx),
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
            contributions: self.contributions(ctx, &state, Some(&vcpkg_root)),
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
            contributions: self.contributions(ctx, &state, None),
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
            contributions: self.contributions(ctx, &state, None),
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
                    self.prefix_rel(ctx)
                ),
            )
            .with_detail(json!({"provider": PROVIDER_ID, "prefix": self.prefix_rel(ctx)})));
        }
        let program = resolve_tool(PROVIDER_ID, &self.program, ctx)?;
        let root_dir = resolve_vcpkg_root(ctx, &program)?;
        let workspace = absolute_workspace_root(&ctx.workspace_root);
        let fingerprint = self.state_fingerprint(ctx, &state);
        if !dependency_state_matches(
            &workspace,
            PROVIDER_ID,
            &self.binding_id,
            effective_toolchain_id(ctx),
            &fingerprint,
        ) {
            let code = if ctx.mode == Mode::Frozen {
                "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"
            } else {
                VERIFY_FAILED
            };
            return Err(ProviderError::new(
                code,
                format!(
                    "vcpkg dependency state for `{}` is missing or changed",
                    self.binding_id
                ),
            )
            .with_help("Run default materialization before --frozen.")
            .with_detail(json!({
                "provider": PROVIDER_ID,
                "id": self.binding_id,
                "toolchain": effective_toolchain_id(ctx),
            })));
        }
        let root = root_dir;
        Ok(VerifyOutcome {
            provider: PROVIDER_ID.into(),
            verified: true,
            locked: true,
            contributions: self.contributions(ctx, &state, Some(&root)),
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
        vec![
            StateRootSpec::new(StateRootRole::Prefix, self.prefix_rel(ctx)),
            StateRootSpec::new(
                StateRootRole::Cache,
                dependency_cache_rel(PROVIDER_ID, &self.binding_id, effective_toolchain_id(ctx)),
            ),
        ]
    }

    fn required_outputs(&self, ctx: &RunContext) -> Vec<String> {
        let prefix = self.prefix_rel(ctx);
        vec![
            format!("{prefix}/vcpkg/status"),
            format!("{prefix}/{}", self.effective_triplet(ctx)),
        ]
    }

    fn completion_fingerprint(&self, ctx: &RunContext) -> Result<String, ProviderError> {
        let state = self.load_state(ctx)?;
        Ok(self.state_fingerprint(ctx, &state))
    }

    fn explain(&self, ctx: &RunContext) -> Result<ProviderExplanation, ProviderError> {
        let state = self.load_state(ctx)?;
        Ok(ProviderExplanation {
            provider: PROVIDER_ID.into(),
            locked: true,
            manifest: self.manifest.clone(),
            lockfile: None,
            tools: Vec::new(),
            contributions: self.contributions(ctx, &state, None),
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

/// Resolve the vcpkg root from explicit env, executable ancestors, or env prefix share/vcpkg.
pub fn resolve_vcpkg_root(ctx: &RunContext, program: &Path) -> Result<PathBuf, ProviderError> {
    let workspace = absolute_workspace_root(&ctx.workspace_root);
    let managed = matches!(ctx.tool_source, Some(crate::ToolSource::Managed { .. }));
    let mut checked = Vec::new();
    if !managed {
        if let Some(explicit) = ctx.env.get("VCPKG_ROOT").filter(|v| !v.is_empty()) {
            let candidate = PathBuf::from(explicit);
            let candidate = if candidate.is_absolute() {
                candidate
            } else {
                workspace.join(candidate)
            };
            checked.push(candidate.to_string_lossy().into_owned());
            if candidate.is_dir() && candidate.join(".vcpkg-root").is_file() {
                return Ok(candidate);
            }
            return Err(vcpkg_root_missing(ctx, program, &checked));
        }
    }
    let mut current = program.parent();
    while let Some(dir) = current {
        if dir.join(".vcpkg-root").is_file() {
            return Ok(dir.to_path_buf());
        }
        current = dir.parent();
    }
    let mut prefixes: Vec<PathBuf> = Vec::new();
    if let Some(parent) = program.parent() {
        if parent.file_name().and_then(|name| name.to_str()) == Some("bin") {
            if let Some(prefix) = parent.parent() {
                prefixes.push(prefix.to_path_buf());
            }
        }
    }
    if let Some(path) = ctx.env.get("PATH") {
        for entry in path.split(':') {
            let candidate = Path::new(entry);
            if candidate.file_name().and_then(|name| name.to_str()) == Some("bin") {
                if let Some(prefix) = candidate.parent() {
                    if !prefixes.iter().any(|existing| existing == prefix) {
                        prefixes.push(prefix.to_path_buf());
                    }
                }
            }
        }
    }
    for prefix in prefixes {
        let candidate = prefix.join("share").join("vcpkg");
        checked.push(candidate.to_string_lossy().into_owned());
        if candidate.is_dir() && candidate.join(".vcpkg-root").is_file() {
            return Ok(candidate);
        }
    }
    Err(vcpkg_root_missing(ctx, program, &checked))
}

fn vcpkg_root_missing(ctx: &RunContext, program: &Path, checked: &[String]) -> ProviderError {
    let toolchain = match &ctx.tool_source {
        Some(crate::ToolSource::Toolchain { binding }) => Some(binding.clone()),
        _ => None,
    };
    ProviderError::new(
        ROOT_MISSING,
        format!(
            "vcpkg root with `.vcpkg-root` marker was not found for `{}`",
            program.display()
        ),
    )
    .with_help(
        "Set VCPKG_ROOT in the selected toolchain env to a vcpkg root containing `.vcpkg-root`, place vcpkg in `<env-prefix>/bin` with `<env-prefix>/share/vcpkg`, or install the managed vcpkg bundle.",
    )
    .with_detail(json!({
        "provider": PROVIDER_ID,
        "program": program.to_string_lossy(),
        "toolchain": toolchain,
        "checked": checked,
    }))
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
