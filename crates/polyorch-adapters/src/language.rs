//! Phase 2b language adapters: Python (PEP 517/uv), Node/pnpm, dotnet/NuGet,
//! Gradle/Android, Flutter/Dart, SwiftPM and Colcon/ROS 2.
//!
//! Native manifests and lockfiles remain authoritative. Probes are static and
//! read-only; native commands run with a clean environment, mode flags, bounded
//! capture and process-tree cancellation through the core scheduler.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use polyorch_core::digest::digest_bytes;
use polyorch_core::scheduler::{run_command_streaming, RunCommandSpec};

use crate::{
    absolute_workspace_root, command_env, mode_env_keys, redact_secrets, resolve_program,
    resolve_workspace_rel, validate_workspace_rel, workspace_relative_path, AdapterArtifact,
    AdapterError, AdapterGraph, AdapterPlan, AdapterStreamCallback, BuildAdapter, CapabilityCard,
    CommandSpec, ContributionKind, Diagnostic, Face, GraphNode, ProbeReport, RunContext,
    RunOutcome, Verb, BUILTIN_CONTRACT,
};

const PROBE_CODE: &str = "POLYORCH_ADAPTER_NATIVE_PROBE_FAILED";
const RUN_CODE: &str = "POLYORCH_ADAPTER_NATIVE_RUN_FAILED";
const LOCK_CODE: &str = "POLYORCH_ADAPTER_NATIVE_LOCK_INVALID";
const CAPABILITY_CODE: &str = "POLYORCH_ADAPTER_CAPABILITY_UNAVAILABLE";
const SELECTOR_CODE: &str = "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID";
const LOCATOR_CODE: &str = "POLYORCH_ADAPTER_ARTIFACT_LOCATOR_INVALID";
const PACK_DEST_NONEMPTY_CODE: &str = "POLYORCH_ADAPTER_PACK_DEST_NONEMPTY";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageKind {
    Python,
    Node,
    Dotnet,
    Gradle,
    Flutter,
    Swiftpm,
    Colcon,
}

impl LanguageKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Python => "python",
            Self::Node => "node",
            Self::Dotnet => "dotnet",
            Self::Gradle => "gradle",
            Self::Flutter => "flutter",
            Self::Swiftpm => "swiftpm",
            Self::Colcon => "colcon",
        }
    }

    fn default_program(self) -> &'static str {
        match self {
            Self::Python => "uv",
            Self::Node => "pnpm",
            Self::Dotnet => "dotnet",
            Self::Gradle => "gradle",
            Self::Flutter => "flutter",
            Self::Swiftpm => "swift",
            Self::Colcon => "colcon",
        }
    }

    fn lock_names(self) -> &'static [&'static str] {
        match self {
            Self::Python => &["uv.lock"],
            Self::Node => &["pnpm-lock.yaml"],
            Self::Dotnet => &["packages.lock.json"],
            Self::Gradle => &["gradle.lockfile"],
            Self::Flutter => &["pubspec.lock"],
            Self::Swiftpm => &["Package.resolved"],
            Self::Colcon => &[],
        }
    }

    pub fn verbs(self) -> Vec<Verb> {
        match self {
            Self::Python | Self::Node => {
                vec![Verb::Build, Verb::Test, Verb::Pack, Verb::Clean, Verb::Run]
            }
            Self::Gradle => vec![Verb::Build, Verb::Test, Verb::Pack, Verb::Clean],
            Self::Dotnet => vec![Verb::Build, Verb::Test, Verb::Pack, Verb::Clean, Verb::Run],
            Self::Flutter | Self::Swiftpm => {
                vec![Verb::Build, Verb::Test, Verb::Clean, Verb::Run]
            }
            Self::Colcon => vec![Verb::Build, Verb::Test, Verb::Clean],
        }
    }

    fn owns_dependencies(self) -> bool {
        !matches!(self, Self::Colcon)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LanguageSelector {
    #[serde(default)]
    pub package: Option<String>,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub native_target: Option<String>,
    #[serde(default)]
    pub package_manager: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LanguageAdapter {
    kind: LanguageKind,
    target: String,
    manifest: String,
    selector: LanguageSelector,
    program_override: Option<String>,
    last_artifacts: Arc<Mutex<Vec<AdapterArtifact>>>,
}

impl LanguageAdapter {
    pub fn new(
        kind: LanguageKind,
        target: impl Into<String>,
        manifest: impl Into<String>,
        selector: LanguageSelector,
    ) -> Result<Self, AdapterError> {
        let manifest = validate_workspace_rel(&manifest.into(), "manifest").map_err(|error| {
            AdapterError::new("POLYORCH_CONFIG_INVALID_PATH", error.diagnostic.message)
        })?;
        if manifest == "." {
            return Err(AdapterError::new(
                "POLYORCH_CONFIG_INVALID_PATH",
                "manifest must name a native project file",
            ));
        }
        validate_selectors(kind, &selector)?;
        Ok(Self {
            kind,
            target: target.into(),
            manifest,
            selector,
            program_override: None,
            last_artifacts: Arc::new(Mutex::new(Vec::new())),
        })
    }

    pub fn python(
        target: impl Into<String>,
        manifest: impl Into<String>,
        selector: LanguageSelector,
    ) -> Result<Self, AdapterError> {
        Self::new(LanguageKind::Python, target, manifest, selector)
    }

    pub fn node(
        target: impl Into<String>,
        manifest: impl Into<String>,
        selector: LanguageSelector,
    ) -> Result<Self, AdapterError> {
        Self::new(LanguageKind::Node, target, manifest, selector)
    }

    pub fn dotnet(
        target: impl Into<String>,
        manifest: impl Into<String>,
        selector: LanguageSelector,
    ) -> Result<Self, AdapterError> {
        Self::new(LanguageKind::Dotnet, target, manifest, selector)
    }

    pub fn gradle(
        target: impl Into<String>,
        manifest: impl Into<String>,
        selector: LanguageSelector,
    ) -> Result<Self, AdapterError> {
        Self::new(LanguageKind::Gradle, target, manifest, selector)
    }

    pub fn flutter(
        target: impl Into<String>,
        manifest: impl Into<String>,
        selector: LanguageSelector,
    ) -> Result<Self, AdapterError> {
        Self::new(LanguageKind::Flutter, target, manifest, selector)
    }

    pub fn swiftpm(
        target: impl Into<String>,
        manifest: impl Into<String>,
        selector: LanguageSelector,
    ) -> Result<Self, AdapterError> {
        Self::new(LanguageKind::Swiftpm, target, manifest, selector)
    }

    pub fn colcon(
        target: impl Into<String>,
        manifest: impl Into<String>,
        selector: LanguageSelector,
    ) -> Result<Self, AdapterError> {
        Self::new(LanguageKind::Colcon, target, manifest, selector)
    }

    pub fn with_program(mut self, program: impl Into<String>) -> Self {
        self.program_override = Some(program.into());
        self
    }

    fn node_manager(&self) -> &str {
        self.selector.package_manager.as_deref().unwrap_or("pnpm")
    }

    fn lock_names(&self) -> &'static [&'static str] {
        if self.kind == LanguageKind::Node {
            match self.node_manager() {
                "npm" => &["npm-shrinkwrap.json", "package-lock.json"],
                "yarn" => &["yarn.lock"],
                _ => &["pnpm-lock.yaml"],
            }
        } else {
            self.kind.lock_names()
        }
    }

    fn lock_candidates(&self) -> Vec<String> {
        let names = self.lock_names();
        let mut out = Vec::new();
        let mut dir = manifest_dir(&self.manifest);
        loop {
            for name in names {
                let rel = if dir == "." {
                    (*name).to_string()
                } else {
                    format!("{dir}/{name}")
                };
                if !out.contains(&rel) {
                    out.push(rel);
                }
            }
            if dir == "." {
                break;
            }
            dir = parent_dir_rel(&dir);
        }
        out
    }

    fn program(&self, ctx: &RunContext, cwd_rel: &str) -> String {
        if let Some(program) = &self.program_override {
            return program.clone();
        }
        if self.kind == LanguageKind::Node {
            return self.node_manager().to_string();
        }
        if self.kind == LanguageKind::Gradle {
            let root = absolute_workspace_root(&ctx.workspace_root);
            let wrapper = root.join(cwd_rel).join("gradlew");
            if wrapper.is_file() {
                return "./gradlew".into();
            }
        }
        self.kind.default_program().into()
    }

    fn validate_pack_destination(&self, ctx: &RunContext) -> Result<(), AdapterError> {
        let Some(out) = ctx.action_out_dir.as_deref() else {
            return Ok(());
        };
        let workspace_root = absolute_workspace_root(&ctx.workspace_root);
        let normalized = validate_workspace_rel(out, "out_dir")
            .map_err(|err| AdapterError::new(PACK_DEST_NONEMPTY_CODE, err.diagnostic.message))?;
        if normalized == "." {
            return Err(AdapterError::new(
                PACK_DEST_NONEMPTY_CODE,
                "pack destination must not be the workspace root",
            )
            .with_target(self.target.clone()));
        }
        polyorch_core::state_fs::check_no_symlink(&workspace_root, &normalized)
            .map_err(|err| AdapterError::new(PACK_DEST_NONEMPTY_CODE, err.diagnostic.message))?;
        let abs = workspace_root.join(&normalized);
        match fs::symlink_metadata(&abs) {
            Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => Err(AdapterError::new(
                PACK_DEST_NONEMPTY_CODE,
                format!("pack destination `{normalized}` is not a regular directory"),
            )
            .with_target(self.target.clone())),
            Ok(_) => {
                let nonempty = fs::read_dir(&abs)
                    .map(|mut entries| entries.next().is_some())
                    .unwrap_or(false);
                if nonempty {
                    Err(AdapterError::new(
                        PACK_DEST_NONEMPTY_CODE,
                        format!("pack destination `{normalized}` already exists and is not empty"),
                    )
                    .with_target(self.target.clone()))
                } else {
                    Ok(())
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(AdapterError::new(
                PACK_DEST_NONEMPTY_CODE,
                format!("cannot inspect pack destination `{normalized}`: {error}"),
            )
            .with_target(self.target.clone())),
        }
    }

    fn build_root_rel(&self, ctx: &RunContext) -> Result<String, AdapterError> {
        let workspace_root = absolute_workspace_root(&ctx.workspace_root);
        let build_root = if ctx.build_root.is_absolute() {
            ctx.build_root.clone()
        } else {
            workspace_root.join(&ctx.build_root)
        };
        let base = build_root
            .join(&self.target)
            .join(&ctx.platform)
            .join(self.kind.id());
        workspace_relative_path(&workspace_root, &base, LOCATOR_CODE)
    }

    fn artifact_dir_rel(
        &self,
        ctx: &RunContext,
        parsed: &ParsedManifest,
    ) -> Result<String, AdapterError> {
        let build_root = self.build_root_rel(ctx)?;
        match self.kind {
            LanguageKind::Python => Ok(format!("{build_root}/dist")),
            LanguageKind::Flutter => {
                let target = self.selector.native_target.as_deref().unwrap_or("web");
                if matches!(target, "web" | "aar") {
                    Ok(format!("{build_root}/{target}"))
                } else {
                    let dir = manifest_dir(&self.manifest);
                    Ok(if dir == "." {
                        "build".into()
                    } else {
                        format!("{dir}/build")
                    })
                }
            }
            LanguageKind::Dotnet => Ok(build_root),
            LanguageKind::Node
            | LanguageKind::Gradle
            | LanguageKind::Swiftpm
            | LanguageKind::Colcon => {
                let _ = parsed;
                Ok(build_root)
            }
        }
    }

    fn inspect(
        &self,
        ctx: &RunContext,
        check_lock: bool,
    ) -> Result<(ParsedManifest, Value), AdapterError> {
        let workspace_root = absolute_workspace_root(&ctx.workspace_root);
        let manifest_abs = resolve_workspace_rel(
            &workspace_root,
            &self.manifest,
            "manifest",
            "POLYORCH_CONFIG_INVALID_PATH",
        )?;
        let text = fs::read_to_string(&manifest_abs).map_err(|error| {
            AdapterError::new(
                PROBE_CODE,
                format!("cannot read manifest `{}`: {error}", self.manifest),
            )
            .with_target(self.target.clone())
            .with_help("Create the native manifest or update targets.<id>.manifest.")
        })?;
        let mut parsed = parse_manifest(
            self.kind,
            &workspace_root,
            &self.manifest,
            &text,
            &self.selector,
        )?;
        let lock_names = self.lock_names();
        let lock_candidates = self.lock_candidates();
        let lock = find_native_lock(&workspace_root, &lock_candidates);
        if let Some((rel, lock_text)) = lock {
            let manager = if self.kind == LanguageKind::Node {
                Some(self.node_manager())
            } else {
                None
            };
            let lock_file = rel.rsplit('/').next().unwrap_or(&rel);
            validate_native_lock(self.kind, manager, lock_file, &lock_text, &parsed).map_err(
                |reason| {
                    AdapterError::new(
                        LOCK_CODE,
                        format!(
                            "native lock `{rel}` does not identify `{}`: {reason}",
                            parsed.name
                        ),
                    )
                    .with_target(self.target.clone())
                },
            )?;
            if self.kind == LanguageKind::Node && self.node_manager() == "yarn" {
                parsed.node_lock_format = Some(if yarn_lock_is_berry(&lock_text) {
                    "berry".to_string()
                } else {
                    "classic".to_string()
                });
            }
            let digest = digest_bytes(lock_text.as_bytes());
            parsed.lock_rel = Some(rel);
            parsed.lock_digest = Some(digest);
        } else if check_lock && ctx.mode.is_locked() && !lock_names.is_empty() {
            return Err(AdapterError::new(
                LOCK_CODE,
                format!(
                    "native lockfile ({}) is missing for `{}`",
                    lock_names.join("/"),
                    self.manifest
                ),
            )
            .with_target(self.target.clone())
            .with_help("Generate and commit the native lockfile before using --locked/--frozen."));
        }
        let identity = json!({
            "adapter": self.kind.id(),
            "manifest": self.manifest,
            "name": parsed.name,
            "version": parsed.version,
            "members": parsed.members,
            "targets": parsed.targets,
            "scripts": parsed.scripts,
            "native_lock": parsed.lock_rel,
            "native_lock_digest": parsed.lock_digest,
            "selector": selector_json(&self.selector),
        });
        Ok((parsed, identity))
    }

    fn action(
        &self,
        ctx: &RunContext,
        parsed: &ParsedManifest,
        verb: Verb,
    ) -> Result<PlanAction, AdapterError> {
        if !self.kind.verbs().contains(&verb) {
            return Err(AdapterError::new(
                CAPABILITY_CODE,
                format!(
                    "adapter `{}` does not support verb `{}`",
                    self.kind.id(),
                    verb_name(verb)
                ),
            )
            .with_target(self.target.clone()));
        }
        if verb == Verb::Pack && ctx.action_out_dir.is_some() {
            self.validate_pack_destination(ctx)?;
        }
        let cwd_rel = manifest_dir(&self.manifest);
        let build_root = self.build_root_rel(ctx)?;
        let program = self.program(ctx, &cwd_rel);
        let env_keys = mode_env_keys(&command_env(ctx));
        let locked = ctx.mode.is_locked();
        let frozen = ctx.mode.is_frozen();
        let mut notes = Vec::new();
        let artifact_dir = self.artifact_dir_rel(ctx, parsed)?;
        if self.kind == LanguageKind::Dotnet && verb == Verb::Run {
            if !self.manifest.ends_with(".csproj") {
                return Err(AdapterError::new(
                    CAPABILITY_CODE,
                    "dotnet run requires a .csproj manifest, not a solution",
                )
                .with_target(self.target.clone()));
            }
            let profile = self.selector.profile.as_deref().unwrap_or("Release");
            let manifest_arg = manifest_filename(&self.manifest);
            let artifacts_path = relative_between(&cwd_rel, &build_root);
            let out_dir = relative_between(&cwd_rel, &format!("{build_root}/out"));
            let mut build_args = vec![
                "build".to_string(),
                manifest_arg,
                "-c".into(),
                profile.into(),
                "--output".into(),
                out_dir,
                "--artifacts-path".into(),
                artifacts_path,
            ];
            if locked {
                build_args.push("--no-restore".into());
            }
            if let Some(tfm) = &self.selector.native_target {
                build_args.push("-f".into());
                build_args.push(tfm.clone());
            }
            let build_spec = CommandSpec {
                program: program.clone(),
                args: build_args,
                cwd: cwd_rel.clone(),
                env_keys: env_keys.clone(),
                env: Default::default(),
            };
            let dll = relative_between(&cwd_rel, &format!("{build_root}/out/{}.dll", parsed.name));
            let run_spec = CommandSpec {
                program,
                args: vec!["exec".into(), dll],
                cwd: cwd_rel.clone(),
                env_keys,
                env: Default::default(),
            };
            let outputs = vec![artifact_dir];
            return Ok(PlanAction::sequence(
                vec![build_spec, run_spec],
                outputs,
                notes,
            ));
        }
        let mut python_env = BTreeMap::new();
        let spec = match self.kind {
            LanguageKind::Python => {
                if verb == Verb::Clean {
                    return Ok(PlanAction::remove_dir(
                        build_root,
                        "clean removes the adapter-owned Python build directory",
                    ));
                }
                let dist = match &ctx.action_out_dir {
                    Some(out) => relative_between(&cwd_rel, out),
                    None => relative_between(&cwd_rel, &format!("{build_root}/dist")),
                };
                let venv = relative_between(&cwd_rel, &format!("{build_root}/venv"));
                python_env.insert("UV_PROJECT_ENVIRONMENT".to_string(), venv);
                python_env.insert("PYTHONDONTWRITEBYTECODE".to_string(), "1".to_string());
                let mut args = vec!["build".to_string()];
                match verb {
                    Verb::Build => {
                        args.push("--wheel".into());
                    }
                    Verb::Pack => {
                        args.push("--sdist".into());
                        args.push("--wheel".into());
                    }
                    Verb::Test => {
                        args = vec!["run".to_string()];
                        if frozen {
                            args.push("--frozen".into());
                        } else if locked {
                            args.push("--locked".into());
                        }
                        if locked || frozen {
                            args.push("--offline".into());
                            args.push("--no-sync".into());
                        }
                        args.push("pytest".into());
                        args.push("-p".into());
                        args.push("no:cacheprovider".into());
                    }
                    Verb::Run => {
                        let Some(script) = parsed.scripts.first() else {
                            return Err(AdapterError::new(
                                CAPABILITY_CODE,
                                "python run requires a [project].scripts entry",
                            )
                            .with_target(self.target.clone()));
                        };
                        args = vec!["run".to_string()];
                        if frozen {
                            args.push("--frozen".into());
                        } else if locked {
                            args.push("--locked".into());
                        }
                        if locked || frozen {
                            args.push("--offline".into());
                            args.push("--no-sync".into());
                        }
                        args.push(script.clone());
                    }
                    Verb::Clean => unreachable!(),
                    Verb::Configure | Verb::Install | Verb::Deploy => unreachable!(),
                }
                if !matches!(verb, Verb::Test | Verb::Run) {
                    if frozen {
                        args.push("--frozen".into());
                    } else if locked {
                        args.push("--locked".into());
                    }
                    if locked || frozen {
                        args.push("--offline".into());
                    }
                    args.push("--out-dir".into());
                    args.push(dist);
                    if let Some(package) = &self.selector.package {
                        if package != &parsed.name {
                            args.push("--package".into());
                            args.push(package.clone());
                        }
                    }
                }
                CommandSpec {
                    program,
                    args,
                    cwd: cwd_rel.clone(),
                    env_keys,
                    env: python_env,
                }
            }
            LanguageKind::Node => {
                if verb == Verb::Clean {
                    return Ok(PlanAction::remove_dir(
                        build_root,
                        "clean removes the adapter-owned Node build directory",
                    ));
                }
                let manager = self.node_manager();
                let mut args = Vec::new();
                let selected_package = self
                    .selector
                    .package
                    .as_deref()
                    .filter(|package| *package != parsed.name.as_str());
                match manager {
                    "pnpm" => {
                        if let Some(package) = selected_package {
                            args.push("--filter".into());
                            args.push(package.to_string());
                        }
                        match verb {
                            Verb::Build => {
                                args.push("run".into());
                                args.push("build".into());
                            }
                            Verb::Test => {
                                args.push("test".into());
                            }
                            Verb::Pack => {
                                args.push("pack".into());
                                args.push("--pack-destination".into());
                                args.push(match &ctx.action_out_dir {
                                    Some(out) => relative_between(&cwd_rel, out),
                                    None => relative_between(&cwd_rel, &build_root),
                                });
                            }
                            Verb::Run => {
                                args.push("run".into());
                                args.push("start".into());
                            }
                            Verb::Clean => unreachable!(),
                            Verb::Configure | Verb::Install | Verb::Deploy => unreachable!(),
                        }
                    }
                    "npm" => {
                        if let Some(package) = selected_package {
                            args.push("--workspace".into());
                            args.push(package.to_string());
                        }
                        match verb {
                            Verb::Build => args.extend(["run".into(), "build".into()]),
                            Verb::Test => args.extend(["run".into(), "test".into()]),
                            Verb::Pack => {
                                args.push("pack".into());
                                args.push("--pack-destination".into());
                                args.push(match &ctx.action_out_dir {
                                    Some(out) => relative_between(&cwd_rel, out),
                                    None => relative_between(&cwd_rel, &build_root),
                                });
                            }
                            Verb::Run => args.extend(["run".into(), "start".into()]),
                            Verb::Clean => unreachable!(),
                            Verb::Configure | Verb::Install | Verb::Deploy => unreachable!(),
                        }
                    }
                    "yarn" => {
                        if let Some(package) = selected_package {
                            args.push("workspace".into());
                            args.push(package.to_string());
                        }
                        match verb {
                            Verb::Build => args.extend(["run".into(), "build".into()]),
                            Verb::Test => args.extend(["run".into(), "test".into()]),
                            Verb::Pack => {
                                args.push("pack".into());
                                let stem = safe_package_stem(
                                    self.selector
                                        .package
                                        .as_deref()
                                        .unwrap_or(parsed.name.as_str()),
                                )?;
                                let archive_rel = match &ctx.action_out_dir {
                                    Some(out) => format!("{out}/{stem}.tgz"),
                                    None => format!("{build_root}/{stem}.tgz"),
                                };
                                let out = relative_between(&cwd_rel, &archive_rel);
                                if parsed.node_lock_format.as_deref() == Some("berry") {
                                    args.push("--out".into());
                                } else {
                                    args.push("--filename".into());
                                }
                                args.push(out);
                            }
                            Verb::Run => args.extend(["run".into(), "start".into()]),
                            Verb::Clean => unreachable!(),
                            Verb::Configure | Verb::Install | Verb::Deploy => unreachable!(),
                        }
                    }
                    other => {
                        return Err(AdapterError::new(
                            SELECTOR_CODE,
                            format!("unsupported node package_manager `{other}`"),
                        ));
                    }
                }
                CommandSpec {
                    program,
                    args,
                    cwd: cwd_rel.clone(),
                    env_keys,
                    env: Default::default(),
                }
            }
            LanguageKind::Dotnet => {
                if verb == Verb::Clean {
                    return Ok(PlanAction::remove_dir(
                        build_root,
                        "clean removes the adapter-owned dotnet build directory",
                    ));
                }
                let profile = self.selector.profile.as_deref().unwrap_or("Release");
                let manifest_arg = manifest_filename(&self.manifest);
                let artifacts_path = relative_between(&cwd_rel, &build_root);
                let mut args = Vec::new();
                match verb {
                    Verb::Build => {
                        args.extend([
                            "build".to_string(),
                            manifest_arg,
                            "-c".into(),
                            profile.into(),
                            "--output".into(),
                            relative_between(&cwd_rel, &format!("{build_root}/out")),
                            "--artifacts-path".into(),
                            artifacts_path,
                        ]);
                        if locked {
                            args.push("--no-restore".into());
                        }
                    }
                    Verb::Test => {
                        args.extend([
                            "test".to_string(),
                            manifest_arg,
                            "-c".into(),
                            profile.into(),
                            "--artifacts-path".into(),
                            artifacts_path,
                        ]);
                        if locked {
                            args.push("--no-restore".into());
                        }
                    }
                    Verb::Pack => {
                        args.extend([
                            "pack".to_string(),
                            manifest_arg,
                            "-c".into(),
                            profile.into(),
                            "--output".into(),
                            match &ctx.action_out_dir {
                                Some(out) => relative_between(&cwd_rel, out),
                                None => relative_between(&cwd_rel, &format!("{build_root}/pack")),
                            },
                            "--artifacts-path".into(),
                            artifacts_path,
                        ]);
                        if locked {
                            args.push("--no-restore".into());
                        }
                    }
                    Verb::Clean | Verb::Run => unreachable!(),
                    Verb::Configure | Verb::Install | Verb::Deploy => unreachable!(),
                }
                if let Some(tfm) = &self.selector.native_target {
                    args.push("-f".into());
                    args.push(tfm.clone());
                }
                CommandSpec {
                    program,
                    args,
                    cwd: cwd_rel.clone(),
                    env_keys,
                    env: Default::default(),
                }
            }
            LanguageKind::Gradle => {
                let task_suffix = verb_name(verb);
                let task_base = match verb {
                    Verb::Build => "build",
                    Verb::Test => "test",
                    Verb::Pack => "assemble",
                    Verb::Clean => "clean",
                    Verb::Run => unreachable!(),
                    Verb::Configure | Verb::Install | Verb::Deploy => unreachable!(),
                };
                let _ = task_suffix;
                let task = match &self.selector.package {
                    Some(package) if package != &parsed.name => {
                        format!(":{}:{task_base}", package.trim_matches(':'))
                    }
                    _ => task_base.to_string(),
                };
                let mut args = vec![task];
                if locked {
                    args.push("--offline".into());
                }
                args.push(format!(
                    "-PpolyorchBuildDir={}",
                    relative_between(&cwd_rel, &build_root)
                ));
                args.push("--project-cache-dir".into());
                args.push(relative_between(&cwd_rel, &format!("{build_root}/cache")));
                CommandSpec {
                    program,
                    args,
                    cwd: cwd_rel.clone(),
                    env_keys,
                    env: Default::default(),
                }
            }
            LanguageKind::Flutter => {
                let target = self.selector.native_target.as_deref().unwrap_or("web");
                let profile = self.selector.profile.as_deref().unwrap_or("release");
                let mut args = Vec::new();
                match verb {
                    Verb::Build => {
                        args.extend(["build".to_string(), target.to_string()]);
                        match profile {
                            "debug" => args.push("--debug".into()),
                            "profile" => args.push("--profile".into()),
                            "release" => args.push("--release".into()),
                            other => {
                                return Err(AdapterError::new(
                                    SELECTOR_CODE,
                                    format!("unsupported Flutter profile `{other}`"),
                                )
                                .with_target(self.target.clone()))
                            }
                        }
                        if matches!(target, "web" | "aar") {
                            args.push("--output".into());
                            args.push(relative_between(
                                &cwd_rel,
                                &format!("{build_root}/{target}"),
                            ));
                        }
                    }
                    Verb::Test => args.push("test".into()),
                    Verb::Clean => args.push("clean".into()),
                    Verb::Run => args.push("run".into()),
                    Verb::Pack => unreachable!(),
                    Verb::Configure | Verb::Install | Verb::Deploy => unreachable!(),
                }
                if locked && verb != Verb::Clean {
                    args.push("--no-pub".into());
                }
                CommandSpec {
                    program,
                    args,
                    cwd: cwd_rel.clone(),
                    env_keys,
                    env: Default::default(),
                }
            }
            LanguageKind::Swiftpm => {
                if verb == Verb::Clean {
                    return Ok(PlanAction::remove_dir(
                        build_root,
                        "clean removes the adapter-owned SwiftPM scratch directory",
                    ));
                }
                let profile = self.selector.profile.as_deref().unwrap_or("release");
                let scratch = relative_between(&cwd_rel, &build_root);
                let mut args = match verb {
                    Verb::Build => vec!["build".to_string()],
                    Verb::Test => vec!["test".to_string()],
                    Verb::Run => vec!["run".to_string()],
                    Verb::Pack | Verb::Clean => unreachable!(),
                    Verb::Configure | Verb::Install | Verb::Deploy => unreachable!(),
                };
                args.extend([
                    "-c".into(),
                    profile.into(),
                    "--scratch-path".into(),
                    scratch,
                ]);
                if locked {
                    args.push("--force-resolved-versions".into());
                    args.push("--skip-update".into());
                }
                match verb {
                    Verb::Build => {
                        if let Some(target) = &self.selector.native_target {
                            args.push("--target".into());
                            args.push(target.clone());
                        }
                    }
                    Verb::Run => {
                        if let Some(target) = &self.selector.native_target {
                            args.push(target.clone());
                        }
                    }
                    Verb::Test | Verb::Pack | Verb::Clean => {}
                    Verb::Configure | Verb::Install | Verb::Deploy => unreachable!(),
                }
                CommandSpec {
                    program,
                    args,
                    cwd: cwd_rel.clone(),
                    env_keys,
                    env: Default::default(),
                }
            }
            LanguageKind::Colcon => {
                if verb == Verb::Clean {
                    return Ok(PlanAction::remove_dir(
                        build_root,
                        "clean removes the adapter-owned Colcon build tree",
                    ));
                }
                let build_type = match self
                    .selector
                    .profile
                    .as_deref()
                    .unwrap_or("release")
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "debug" => "Debug",
                    "release" => "Release",
                    "relwithdebinfo" => "RelWithDebInfo",
                    other => {
                        return Err(AdapterError::new(
                            SELECTOR_CODE,
                            format!("unsupported Colcon profile `{other}`"),
                        )
                        .with_target(self.target.clone()))
                    }
                };
                let build_base = relative_between(&cwd_rel, &format!("{build_root}/build"));
                let install_base = relative_between(&cwd_rel, &format!("{build_root}/install"));
                let log_base = relative_between(&cwd_rel, &format!("{build_root}/log"));
                let mut args = vec![
                    "--log-base".into(),
                    log_base,
                    if verb == Verb::Build { "build" } else { "test" }.to_string(),
                    "--base-paths".into(),
                    ".".into(),
                    "--build-base".into(),
                    build_base,
                    "--install-base".into(),
                    install_base,
                ];
                if let Some(package) = &self.selector.package {
                    args.push("--packages-select".into());
                    args.push(package.clone());
                }
                if verb == Verb::Build {
                    args.push("--cmake-args".into());
                    args.push(format!("-DCMAKE_BUILD_TYPE={build_type}"));
                }
                if locked {
                    notes.push(
                        "colcon has no native lockfile; manifest digest is the lock identity"
                            .into(),
                    );
                }
                CommandSpec {
                    program,
                    args,
                    cwd: cwd_rel.clone(),
                    env_keys,
                    env: Default::default(),
                }
            }
        };
        let outputs = vec![artifact_dir];
        Ok(PlanAction::command(spec, outputs, notes))
    }

    fn execute_action(
        &self,
        ctx: &RunContext,
        action: &PlanAction,
        on_chunk: &mut AdapterStreamCallback<'_>,
    ) -> Result<NativeOutcome, AdapterError> {
        match action {
            PlanAction::RemoveDir { path, note } => {
                let root = absolute_workspace_root(&ctx.workspace_root);
                let target = resolve_workspace_rel(&root, path, "build directory", LOCATOR_CODE)?;
                if fs::symlink_metadata(&target).is_ok() {
                    polyorch_core::state_fs::remove_dir_all(&root, path).map_err(|error| {
                        AdapterError::new(
                            RUN_CODE,
                            format!(
                                "refusing/failed to clean `{path}`: {}",
                                error.diagnostic.message
                            ),
                        )
                        .with_target(self.target.clone())
                    })?;
                }
                Ok(NativeOutcome {
                    success: true,
                    exit_code: Some(0),
                    stdout: String::new(),
                    stderr: String::new(),
                    logs: note.clone(),
                })
            }
            PlanAction::Command { spec, .. } => self.execute_spec_stream(ctx, spec, on_chunk),
            PlanAction::Sequence { commands, .. } => {
                let mut combined_stdout = String::new();
                let mut combined_stderr = String::new();
                let mut combined_logs = String::new();
                let mut exit_code = Some(0);
                for spec in commands {
                    let outcome = self.execute_spec_stream(ctx, spec, on_chunk)?;
                    combined_stdout.push_str(&outcome.stdout);
                    combined_stderr.push_str(&outcome.stderr);
                    append_with_newline(&mut combined_logs, &outcome.logs);
                    exit_code = outcome.exit_code;
                    if !outcome.success {
                        return Ok(NativeOutcome {
                            success: false,
                            exit_code,
                            stdout: combined_stdout,
                            stderr: combined_stderr,
                            logs: combined_logs,
                        });
                    }
                }
                Ok(NativeOutcome {
                    success: true,
                    exit_code,
                    stdout: combined_stdout,
                    stderr: combined_stderr,
                    logs: combined_logs,
                })
            }
        }
    }

    fn execute_spec_stream(
        &self,
        ctx: &RunContext,
        spec: &CommandSpec,
        on_chunk: &mut AdapterStreamCallback<'_>,
    ) -> Result<NativeOutcome, AdapterError> {
        let root = absolute_workspace_root(&ctx.workspace_root);
        let cwd = resolve_workspace_rel(&root, &spec.cwd, "cwd", "POLYORCH_CONFIG_INVALID_PATH")?;
        let mut env = command_env(ctx);
        for (key, value) in &spec.env {
            env.insert(key.clone(), value.clone());
        }
        let program = resolve_program(&spec.program, &env, &cwd, RUN_CODE)?
            .to_string_lossy()
            .into_owned();
        let run_spec = RunCommandSpec {
            program,
            args: spec.args.clone(),
            cwd,
            env: env.into_iter().collect(),
            clear_env: true,
            timeout: ctx.timeout,
            kill_grace: polyorch_core::scheduler::DEFAULT_KILL_GRACE,
            output_limit: polyorch_core::scheduler::DEFAULT_OUTPUT_LIMIT,
        };
        let outcome = run_command_streaming(&run_spec, ctx.cancel.as_deref(), |stream, chunk| {
            on_chunk(stream, chunk)
        })
        .map_err(|error| {
            AdapterError::new(
                RUN_CODE,
                format!(
                    "failed to execute `{}`: {}",
                    spec.program, error.diagnostic.message
                ),
            )
            .with_target(self.target.clone())
        })?;
        if outcome.cancelled {
            return Err(AdapterError::new(
                "POLYORCH_TASK_CANCELLED",
                format!("{} command was cancelled", self.target),
            )
            .with_target(self.target.clone()));
        }
        if outcome.timed_out {
            return Err(AdapterError::new(
                "POLYORCH_TASK_TIMEOUT",
                format!("{} command timed out", self.target),
            )
            .with_target(self.target.clone()));
        }
        let mut stdout = String::from_utf8_lossy(&outcome.stdout).into_owned();
        let mut stderr = String::from_utf8_lossy(&outcome.stderr).into_owned();
        if outcome.stdout_truncated {
            stdout.push_str("\n[stdout truncated]\n");
        }
        if outcome.stderr_truncated {
            stderr.push_str("\n[stderr truncated]\n");
        }
        stdout = redact_secrets(&stdout, &ctx.secrets);
        stderr = redact_secrets(&stderr, &ctx.secrets);
        let mut logs = stdout.clone();
        if !stderr.is_empty() {
            if !logs.is_empty() {
                logs.push('\n');
            }
            logs.push_str(&stderr);
        }
        Ok(NativeOutcome {
            success: outcome.success(),
            exit_code: outcome.exit_code,
            stdout,
            stderr,
            logs,
        })
    }
}

fn append_with_newline(target: &mut String, part: &str) {
    if part.is_empty() {
        return;
    }
    if !target.is_empty() {
        target.push('\n');
    }
    target.push_str(part);
}

enum PlanAction {
    Command {
        spec: CommandSpec,
        outputs: Vec<String>,
        notes: Vec<String>,
    },
    Sequence {
        commands: Vec<CommandSpec>,
        outputs: Vec<String>,
        notes: Vec<String>,
    },
    RemoveDir {
        path: String,
        note: String,
    },
}

impl PlanAction {
    fn command(spec: CommandSpec, outputs: Vec<String>, notes: Vec<String>) -> Self {
        Self::Command {
            spec,
            outputs,
            notes,
        }
    }

    fn sequence(commands: Vec<CommandSpec>, outputs: Vec<String>, notes: Vec<String>) -> Self {
        Self::Sequence {
            commands,
            outputs,
            notes,
        }
    }

    fn remove_dir(path: String, note: &str) -> Self {
        Self::RemoveDir {
            path,
            note: note.to_string(),
        }
    }
}

struct ParsedManifest {
    name: String,
    version: Option<String>,
    members: Vec<String>,
    member_dirs: Vec<String>,
    targets: Vec<String>,
    scripts: Vec<String>,
    lock_rel: Option<String>,
    lock_digest: Option<String>,
    node_lock_format: Option<String>,
}

struct NativeOutcome {
    success: bool,
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
    logs: String,
}

impl LanguageAdapter {
    fn run_with_stream(
        &self,
        ctx: &RunContext,
        verb: Verb,
        on_chunk: &mut AdapterStreamCallback<'_>,
    ) -> Result<RunOutcome, AdapterError> {
        let (parsed, _) = self.inspect(ctx, true)?;
        let mut action = self.action(ctx, &parsed, verb)?;
        if verb == Verb::Run && !ctx.args.is_empty() {
            append_run_args(&mut action, &ctx.args);
        }
        let native = self.execute_action(ctx, &action, on_chunk)?;
        let redactor = &ctx.secrets;
        let logs = redact_secrets(&native.logs, redactor);
        let mut diagnostics = Vec::new();
        if !native.success {
            diagnostics.push(
                Diagnostic::error(
                    RUN_CODE,
                    format!(
                        "{} {} failed for `{}`",
                        self.kind.id(),
                        verb_name(verb),
                        self.manifest
                    ),
                )
                .with_target(self.target.clone())
                .with_detail(json!({
                    "exit_code": native.exit_code,
                    "logs": logs,
                    "args": match &action {
                        PlanAction::Command { spec, .. } => Some(&spec.args),
                        PlanAction::Sequence { commands, .. } => {
                            commands.first().map(|spec| &spec.args)
                        }
                        PlanAction::RemoveDir { .. } => None,
                    },
                })),
            );
        }
        if verb == Verb::Clean && native.success {
            if let Ok(mut cached) = self.last_artifacts.lock() {
                cached.clear();
            }
        }
        let mut artifacts = Vec::new();
        if native.success && verb != Verb::Clean {
            let dir = self.artifact_dir_rel(ctx, &parsed)?;
            artifacts = scan_artifacts(&ctx.workspace_root, &dir);
            if !artifacts.is_empty() {
                if let Ok(mut cached) = self.last_artifacts.lock() {
                    *cached = artifacts.clone();
                }
            }
        }
        Ok(RunOutcome {
            target: self.target.clone(),
            verb,
            success: native.success,
            exit_code: native.exit_code,
            stdout: native.stdout,
            stderr: native.stderr,
            logs,
            diagnostics,
            compiler_diagnostics: Vec::new(),
            artifacts,
            outputs: Vec::new(),
        })
    }
}

impl BuildAdapter for LanguageAdapter {
    fn adapter(&self) -> &str {
        self.kind.id()
    }

    fn target(&self) -> &str {
        &self.target
    }

    fn capability(&self) -> CapabilityCard {
        CapabilityCard {
            face: Face::Adapter,
            verbs: self.kind.verbs(),
            readonly_probe: true,
            probe_requires_configure: false,
            supports_job_hint: false,
            supports_cancel: true,
            supports_events: false,
            contribution_kinds: vec![
                ContributionKind::EnvDelta,
                ContributionKind::ToolchainFile,
                ContributionKind::Prefix,
            ],
            declares_outputs: false,
            network_required: true,
            protocol_contract: BUILTIN_CONTRACT.into(),
            owns_dependencies: self.kind.owns_dependencies(),
            prerequisites: Default::default(),
        }
    }

    fn probe_readonly(&self, ctx: &RunContext) -> Result<ProbeReport, AdapterError> {
        let (parsed, identity) = self.inspect(ctx, true)?;
        let artifacts = self
            .last_artifacts
            .lock()
            .map(|cached| cached.clone())
            .unwrap_or_default();
        Ok(ProbeReport {
            target: self.target.clone(),
            adapter: self.kind.id().into(),
            manifest: self.manifest.clone(),
            requires_configure: false,
            selector: selector_json(&self.selector),
            native_identity: Some(identity),
            default_members: parsed.members,
            artifacts,
            diagnostics: Vec::new(),
            file_api_query: None,
        })
    }

    fn probe_configure(&self, ctx: &RunContext) -> Result<ProbeReport, AdapterError> {
        self.probe_readonly(ctx)
    }

    fn graph(&self, ctx: &RunContext) -> Result<AdapterGraph, AdapterError> {
        let (parsed, _) = self.inspect(ctx, true)?;
        let verbs = self.kind.verbs();
        let nodes = parsed
            .members
            .into_iter()
            .map(|name| GraphNode {
                id: name.clone(),
                name,
                kind: self.kind.id().into(),
                verbs: verbs.clone(),
            })
            .collect();
        Ok(AdapterGraph {
            target: self.target.clone(),
            nodes,
            artifacts: Vec::new(),
            requires_configure: false,
        })
    }

    fn plan(&self, ctx: &RunContext, verb: Verb) -> Result<AdapterPlan, AdapterError> {
        let (parsed, _) = self.inspect(ctx, true)?;
        let mut action = self.action(ctx, &parsed, verb)?;
        if verb == Verb::Run && !ctx.args.is_empty() {
            append_run_args(&mut action, &ctx.args);
        }
        let mut notes = Vec::new();
        if !parsed.members.is_empty() {
            notes.push(format!("members: {}", parsed.members.join(", ")));
        }
        let (commands, outputs, extra_notes) = match &action {
            PlanAction::Command {
                spec,
                outputs,
                notes,
            } => (vec![spec.clone()], outputs.clone(), notes.clone()),
            PlanAction::Sequence {
                commands,
                outputs,
                notes,
            } => (commands.clone(), outputs.clone(), notes.clone()),
            PlanAction::RemoveDir { note, .. } => (Vec::new(), Vec::new(), vec![note.clone()]),
        };
        notes.extend(extra_notes);
        Ok(AdapterPlan {
            target: self.target.clone(),
            verb,
            commands,
            default_members: parsed.members,
            notes,
            outputs,
            requires_configure: false,
            diagnostics: Vec::new(),
        })
    }

    fn run(&self, ctx: &RunContext, verb: Verb) -> Result<RunOutcome, AdapterError> {
        self.run_with_stream(ctx, verb, &mut |_, _| {})
    }

    fn run_streaming(
        &self,
        ctx: &RunContext,
        verb: Verb,
        on_chunk: &mut AdapterStreamCallback<'_>,
    ) -> Result<RunOutcome, AdapterError> {
        self.run_with_stream(ctx, verb, on_chunk)
    }

    fn artifacts(&self, _ctx: &RunContext) -> Result<Vec<AdapterArtifact>, AdapterError> {
        Ok(self
            .last_artifacts
            .lock()
            .map(|cached| cached.clone())
            .unwrap_or_default())
    }
}

fn validate_selectors(kind: LanguageKind, selector: &LanguageSelector) -> Result<(), AdapterError> {
    if let Some(manager) = &selector.package_manager {
        if kind != LanguageKind::Node {
            return Err(AdapterError::new(
                SELECTOR_CODE,
                format!(
                    "adapter `{}` does not support selector `package_manager`",
                    kind.id()
                ),
            ));
        }
        if !matches!(manager.as_str(), "pnpm" | "npm" | "yarn") {
            return Err(AdapterError::new(
                SELECTOR_CODE,
                format!(
                    "node package_manager `{manager}` is unsupported; expected pnpm, npm, or yarn"
                ),
            ));
        }
    }
    for (field, value) in [
        ("package", selector.package.as_deref()),
        ("profile", selector.profile.as_deref()),
        ("native_target", selector.native_target.as_deref()),
    ] {
        if let Some(value) = value {
            validate_native_name(value, field)?;
        }
    }
    let unsupported = |field: &str| {
        AdapterError::new(
            SELECTOR_CODE,
            format!(
                "adapter `{}` does not support selector `{field}`",
                kind.id()
            ),
        )
    };
    match kind {
        LanguageKind::Python | LanguageKind::Node => {
            if selector.profile.is_some() {
                return Err(unsupported("profile"));
            }
            if selector.native_target.is_some() {
                return Err(unsupported("native_target"));
            }
        }
        LanguageKind::Dotnet => {
            if selector.package.is_some() {
                return Err(unsupported("package"));
            }
        }
        LanguageKind::Gradle => {
            if selector.profile.is_some() {
                return Err(unsupported("profile"));
            }
            if selector.native_target.is_some() {
                return Err(unsupported("native_target"));
            }
        }
        LanguageKind::Flutter => {
            if let Some(profile) = selector.profile.as_deref() {
                if !matches!(profile, "debug" | "profile" | "release") {
                    return Err(AdapterError::new(
                        SELECTOR_CODE,
                        format!("unsupported Flutter profile `{profile}`"),
                    ));
                }
            }
        }
        LanguageKind::Swiftpm => {
            if let Some(profile) = selector.profile.as_deref() {
                if !matches!(profile, "debug" | "release") {
                    return Err(AdapterError::new(
                        SELECTOR_CODE,
                        format!("unsupported SwiftPM profile `{profile}`"),
                    ));
                }
            }
        }
        LanguageKind::Colcon => {
            if selector.native_target.is_some() {
                return Err(unsupported("native_target"));
            }
            if let Some(profile) = selector.profile.as_deref() {
                if !matches!(
                    profile.to_ascii_lowercase().as_str(),
                    "debug" | "release" | "relwithdebinfo"
                ) {
                    return Err(AdapterError::new(
                        SELECTOR_CODE,
                        format!("unsupported Colcon profile `{profile}`"),
                    ));
                }
            }
        }
    }
    Ok(())
}

fn validate_native_name(value: &str, field: &str) -> Result<(), AdapterError> {
    if value.is_empty()
        || value.starts_with('-')
        || !value.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+' | b'/' | b':' | b'@')
        })
        || value.contains("..")
    {
        return Err(AdapterError::new(
            SELECTOR_CODE,
            format!("invalid language adapter selector `{field}` value `{value}`"),
        ));
    }
    Ok(())
}

fn selector_json(selector: &LanguageSelector) -> Value {
    json!({
        "package": selector.package,
        "profile": selector.profile,
        "native_target": selector.native_target,
        "package_manager": selector.package_manager,
    })
}

fn parse_manifest(
    kind: LanguageKind,
    workspace_root: &Path,
    manifest: &str,
    text: &str,
    selector: &LanguageSelector,
) -> Result<ParsedManifest, AdapterError> {
    let fail = |message: String| {
        AdapterError::new(PROBE_CODE, message).with_help(
            "Inspect the native manifest with `polyorch doctor`/`plan` and fix the native project.",
        )
    };
    match kind {
        LanguageKind::Python => {
            let value: toml::Value = toml::from_str(text)
                .map_err(|error| fail(format!("invalid pyproject.toml: {error}")))?;
            let project = value
                .get("project")
                .and_then(toml::Value::as_table)
                .ok_or_else(|| fail("pyproject.toml is missing [project]".into()))?;
            let name = project
                .get("name")
                .and_then(toml::Value::as_str)
                .filter(|name| !name.trim().is_empty())
                .ok_or_else(|| fail("pyproject.toml is missing [project].name".into()))?
                .to_string();
            if let Some(package) = &selector.package {
                if package != &name {
                    return Err(AdapterError::new(
                        SELECTOR_CODE,
                        format!("python selector package `{package}` does not match `{name}`"),
                    ));
                }
            }
            let version = project
                .get("version")
                .and_then(toml::Value::as_str)
                .map(str::to_string);
            let mut scripts: Vec<String> = project
                .get("scripts")
                .and_then(toml::Value::as_table)
                .map(|table| table.keys().cloned().collect())
                .unwrap_or_default();
            scripts.sort();
            Ok(ParsedManifest {
                name: name.clone(),
                version,
                members: vec![name],
                member_dirs: Vec::new(),
                targets: Vec::new(),
                scripts,
                lock_rel: None,
                lock_digest: None,
                node_lock_format: None,
            })
        }
        LanguageKind::Node => {
            let value: Value = serde_json::from_str(text)
                .map_err(|error| fail(format!("invalid package.json: {error}")))?;
            let name = value
                .get("name")
                .and_then(Value::as_str)
                .filter(|name| !name.trim().is_empty())
                .ok_or_else(|| fail("package.json is missing name".into()))?
                .to_string();
            let version = value
                .get("version")
                .and_then(Value::as_str)
                .map(str::to_string);
            let scripts = value
                .get("scripts")
                .and_then(Value::as_object)
                .map(|map| map.keys().cloned().collect())
                .unwrap_or_default();
            let manager = selector.package_manager.as_deref().unwrap_or("pnpm");
            let (node_root_rel, workspace_patterns) =
                node_workspace_context(workspace_root, manifest, manager, &value);
            let workspace_members =
                discover_node_members(workspace_root, &node_root_rel, &workspace_patterns);
            let mut members = vec![name.clone()];
            let mut member_dirs = vec![".".to_string()];
            let manifest_from_root =
                relative_to_workspace_dir(&node_root_rel, &manifest_dir(manifest));
            if manifest_from_root != "." && !member_dirs.contains(&manifest_from_root) {
                member_dirs.push(manifest_from_root);
            }
            for (member, dir) in workspace_members {
                if !members.contains(&member) {
                    members.push(member);
                }
                if !member_dirs.contains(&dir) {
                    member_dirs.push(dir);
                }
            }
            if let Some(package) = &selector.package {
                if !members.contains(package) {
                    return Err(AdapterError::new(
                        SELECTOR_CODE,
                        format!("node selector package `{package}` is not a workspace package"),
                    ));
                }
            }
            Ok(ParsedManifest {
                name,
                version,
                members,
                member_dirs,
                targets: Vec::new(),
                scripts,
                lock_rel: None,
                lock_digest: None,
                node_lock_format: None,
            })
        }
        LanguageKind::Dotnet => {
            if !text.contains("<Project") {
                return Err(fail("dotnet manifest is not an MSBuild project".into()));
            }
            let name = xml_tag(text, "AssemblyName")
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| manifest_file_stem(manifest));
            let version = xml_tag(text, "Version");
            let mut targets = Vec::new();
            if let Some(tfm) = xml_tag(text, "TargetFramework") {
                for part in tfm.split(';').filter(|part| !part.trim().is_empty()) {
                    targets.push(part.trim().to_string());
                }
            }
            if let Some(tfms) = xml_tag(text, "TargetFrameworks") {
                for part in tfms.split(';').filter(|part| !part.trim().is_empty()) {
                    targets.push(part.trim().to_string());
                }
            }
            if let Some(tfm) = &selector.native_target {
                if !targets.is_empty() && !targets.iter().any(|item| item == tfm) {
                    return Err(AdapterError::new(
                        SELECTOR_CODE,
                        format!("dotnet target framework `{tfm}` is not declared by the manifest"),
                    ));
                }
            }
            if let Some(profile) = &selector.profile {
                if !profile.eq_ignore_ascii_case("debug")
                    && !profile.eq_ignore_ascii_case("release")
                {
                    return Err(AdapterError::new(
                        SELECTOR_CODE,
                        format!("unsupported dotnet profile `{profile}`"),
                    ));
                }
            }
            Ok(ParsedManifest {
                name: name.clone(),
                version,
                members: vec![name],
                member_dirs: Vec::new(),
                targets,
                scripts: Vec::new(),
                lock_rel: None,
                lock_digest: None,
                node_lock_format: None,
            })
        }
        LanguageKind::Gradle => {
            if !(manifest.ends_with(".gradle") || manifest.ends_with(".gradle.kts")) {
                return Err(fail(
                    "gradle manifest must be a build.gradle/settings.gradle file".into(),
                ));
            }
            let settings_text = if manifest.ends_with("settings.gradle")
                || manifest.ends_with("settings.gradle.kts")
            {
                text.to_string()
            } else {
                let dir = manifest_dir(manifest);
                let candidate = if dir == "." {
                    workspace_root.join("settings.gradle")
                } else {
                    workspace_root.join(&dir).join("settings.gradle")
                };
                fs::read_to_string(&candidate).unwrap_or_else(|_| {
                    let candidate = if dir == "." {
                        workspace_root.join("settings.gradle.kts")
                    } else {
                        workspace_root.join(&dir).join("settings.gradle.kts")
                    };
                    fs::read_to_string(&candidate).unwrap_or_default()
                })
            };
            let combined = format!("{settings_text}\n{text}");
            let name = quoted_after(&combined, "rootProject.name")
                .unwrap_or_else(|| manifest_file_stem(manifest));
            let mut includes = Vec::new();
            for line in combined.lines() {
                let trimmed = line.trim();
                if trimmed.starts_with("include")
                    && (trimmed.contains('"') || trimmed.contains('\''))
                {
                    for quoted in quoted_all(trimmed) {
                        let normalized = quoted.trim_start_matches(':').replace(':', "/");
                        if !normalized.is_empty() && !includes.contains(&normalized) {
                            includes.push(normalized);
                        }
                    }
                }
            }
            let mut members = vec![name.clone()];
            for include in includes {
                if !members.contains(&include) {
                    members.push(include);
                }
            }
            if let Some(package) = &selector.package {
                if !members.contains(package) {
                    return Err(AdapterError::new(
                        SELECTOR_CODE,
                        format!("gradle selector package `{package}` is not included by settings"),
                    ));
                }
            }
            Ok(ParsedManifest {
                name,
                version: None,
                members,
                member_dirs: Vec::new(),
                targets: Vec::new(),
                scripts: Vec::new(),
                lock_rel: None,
                lock_digest: None,
                node_lock_format: None,
            })
        }
        LanguageKind::Flutter => {
            let name = yaml_scalar(text, "name")
                .ok_or_else(|| fail("pubspec.yaml is missing name".into()))?;
            if let Some(package) = &selector.package {
                if package != &name {
                    return Err(AdapterError::new(
                        SELECTOR_CODE,
                        format!("flutter selector package `{package}` does not match `{name}`"),
                    ));
                }
            }
            let version = yaml_scalar(text, "version");
            let mut targets = Vec::new();
            for key in ["flutter", "dart"] {
                if text
                    .lines()
                    .any(|line| line.trim_start().starts_with(&format!("{key}:")))
                {
                    targets.push(key.to_string());
                }
            }
            Ok(ParsedManifest {
                name: name.clone(),
                version,
                members: vec![name],
                member_dirs: Vec::new(),
                targets,
                scripts: Vec::new(),
                lock_rel: None,
                lock_digest: None,
                node_lock_format: None,
            })
        }
        LanguageKind::Swiftpm => {
            if !text.contains("Package(") {
                return Err(fail(
                    "Package.swift does not declare a Swift package".into(),
                ));
            }
            let name = quoted_after(text, "name:")
                .ok_or_else(|| fail("Package.swift is missing package name".into()))?;
            if let Some(package) = &selector.package {
                if package != &name {
                    return Err(AdapterError::new(
                        SELECTOR_CODE,
                        format!("swiftpm selector package `{package}` does not match `{name}`"),
                    ));
                }
            }
            let mut targets = Vec::new();
            for line in text.lines() {
                if line.contains(".target(")
                    || line.contains(".executableTarget(")
                    || line.contains(".testTarget(")
                    || line.contains(".binaryTarget(")
                {
                    if let Some(target) = quoted_after(line, "name:") {
                        if !targets.contains(&target) {
                            targets.push(target);
                        }
                    }
                }
            }
            if let Some(target) = &selector.native_target {
                if !targets.is_empty() && !targets.contains(target) {
                    return Err(AdapterError::new(
                        SELECTOR_CODE,
                        format!("swiftpm target `{target}` is not declared in Package.swift"),
                    ));
                }
            }
            let mut members = vec![name.clone()];
            for target in &targets {
                if !members.contains(target) {
                    members.push(target.clone());
                }
            }
            Ok(ParsedManifest {
                name,
                version: None,
                members,
                member_dirs: Vec::new(),
                targets,
                scripts: Vec::new(),
                lock_rel: None,
                lock_digest: None,
                node_lock_format: None,
            })
        }
        LanguageKind::Colcon => {
            if !text.contains("<package") {
                return Err(fail("colcon manifest is not a ROS package.xml".into()));
            }
            let name = xml_tag(text, "name")
                .filter(|name| !name.is_empty())
                .ok_or_else(|| fail("package.xml is missing <name>".into()))?;
            if let Some(package) = &selector.package {
                if package != &name {
                    return Err(AdapterError::new(
                        SELECTOR_CODE,
                        format!("colcon selector package `{package}` does not match `{name}`"),
                    ));
                }
            }
            let version = xml_tag(text, "version");
            let mut targets = Vec::new();
            for tag in ["depend", "build_depend", "exec_depend", "test_depend"] {
                for dep in xml_tags(text, tag) {
                    if !dep.trim().is_empty() && !targets.contains(&dep) {
                        targets.push(dep);
                    }
                }
            }
            Ok(ParsedManifest {
                name: name.clone(),
                version,
                members: vec![name],
                member_dirs: Vec::new(),
                targets,
                scripts: Vec::new(),
                lock_rel: None,
                lock_digest: None,
                node_lock_format: None,
            })
        }
    }
}

fn node_workspace_patterns(value: &Value) -> Vec<String> {
    let mut patterns = Vec::new();
    if let Some(workspaces) = value.get("workspaces") {
        if let Some(items) = workspaces.as_array() {
            patterns.extend(items.iter().filter_map(Value::as_str).map(str::to_string));
        } else if let Some(items) = workspaces.get("packages").and_then(Value::as_array) {
            patterns.extend(items.iter().filter_map(Value::as_str).map(str::to_string));
        }
    }
    patterns
}

fn pnpm_workspace_patterns(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix('-') {
            let value = rest.trim().trim_matches('"').trim_matches('\'');
            if !value.is_empty() {
                out.push(value.to_string());
            }
        }
    }
    out
}

fn node_lock_names(manager: &str) -> &'static [&'static str] {
    match manager {
        "npm" => &["npm-shrinkwrap.json", "package-lock.json"],
        "yarn" => &["yarn.lock"],
        _ => &["pnpm-lock.yaml"],
    }
}

fn node_workspace_context(
    workspace_root: &Path,
    manifest: &str,
    manager: &str,
    manifest_value: &Value,
) -> (String, Vec<String>) {
    let manifest_dir_rel = manifest_dir(manifest);
    let own_patterns = node_workspace_patterns(manifest_value);
    let mut patterns = own_patterns.clone();
    let mut own_marker = !patterns.is_empty();
    if manager == "pnpm" {
        if let Some(sibling) = sibling_rel(manifest, "pnpm-workspace.yaml") {
            let path = workspace_root.join(&sibling);
            if path.is_file() {
                own_marker = true;
                if let Ok(yaml) = fs::read_to_string(path) {
                    patterns.extend(pnpm_workspace_patterns(&yaml));
                }
            }
        }
    }
    let own_lock = node_lock_names(manager).iter().any(|name| {
        sibling_rel(manifest, name)
            .map(|rel| workspace_root.join(rel).is_file())
            .unwrap_or(false)
    });
    if own_marker || own_lock {
        return (manifest_dir_rel, patterns);
    }
    let mut dir = manifest_dir_rel.clone();
    while dir != "." {
        dir = parent_dir_rel(&dir);
        let abs = if dir == "." {
            workspace_root.to_path_buf()
        } else {
            workspace_root.join(&dir)
        };
        let mut root_patterns = Vec::new();
        if let Ok(text) = fs::read_to_string(abs.join("package.json")) {
            if let Ok(value) = serde_json::from_str::<Value>(&text) {
                root_patterns.extend(node_workspace_patterns(&value));
            }
        }
        let mut marker = !root_patterns.is_empty();
        if manager == "pnpm" {
            let yaml_path = abs.join("pnpm-workspace.yaml");
            if yaml_path.is_file() {
                marker = true;
                if let Ok(yaml) = fs::read_to_string(yaml_path) {
                    root_patterns.extend(pnpm_workspace_patterns(&yaml));
                }
            }
        }
        if !marker
            && node_lock_names(manager)
                .iter()
                .any(|name| abs.join(name).is_file())
        {
            marker = true;
        }
        if marker {
            return (dir, root_patterns);
        }
    }
    (manifest_dir_rel, patterns)
}

fn relative_to_workspace_dir(base_rel: &str, path_rel: &str) -> String {
    if base_rel == "." || path_rel == "." {
        return path_rel.to_string();
    }
    if base_rel == path_rel {
        return ".".to_string();
    }
    let prefix = format!("{base_rel}/");
    path_rel
        .strip_prefix(&prefix)
        .unwrap_or(path_rel)
        .to_string()
}

fn parent_dir_rel(dir: &str) -> String {
    dir.rsplit_once('/')
        .map(|(parent, _)| parent.to_string())
        .unwrap_or_else(|| ".".to_string())
}

fn discover_node_members(
    workspace_root: &Path,
    base_rel: &str,
    patterns: &[String],
) -> Vec<(String, String)> {
    let base = if base_rel == "." {
        workspace_root.to_path_buf()
    } else {
        workspace_root.join(base_rel)
    };
    let mut members: Vec<(String, String)> = Vec::new();
    for pattern in patterns {
        let normalized = pattern.trim_start_matches("./");
        if let Some(prefix) = normalized.strip_suffix("/*") {
            if prefix.contains('*') || prefix.contains('?') {
                continue;
            }
            let Ok(entries) = fs::read_dir(base.join(prefix)) else {
                continue;
            };
            let mut package_dirs: Vec<PathBuf> = entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_dir())
                .collect();
            package_dirs.sort();
            for dir in package_dirs {
                let rel_dir = dir
                    .strip_prefix(&base)
                    .unwrap_or(&dir)
                    .to_string_lossy()
                    .replace('\\', "/");
                if let Ok(text) = fs::read_to_string(dir.join("package.json")) {
                    if let Ok(value) = serde_json::from_str::<Value>(&text) {
                        if let Some(name) = value.get("name").and_then(Value::as_str) {
                            if !members
                                .iter()
                                .any(|(item, _): &(String, String)| item == name)
                            {
                                members.push((name.to_string(), rel_dir));
                            }
                        }
                    }
                }
            }
        } else if !normalized.contains('*') && !normalized.contains('?') {
            if let Ok(text) = fs::read_to_string(base.join(normalized).join("package.json")) {
                if let Ok(value) = serde_json::from_str::<Value>(&text) {
                    if let Some(name) = value.get("name").and_then(Value::as_str) {
                        if !members
                            .iter()
                            .any(|(item, _): &(String, String)| item == name)
                        {
                            members.push((name.to_string(), normalized.to_string()));
                        }
                    }
                }
            }
        }
    }
    members
}
fn find_native_lock(workspace_root: &Path, candidates: &[String]) -> Option<(String, String)> {
    for rel in candidates {
        if let Ok(text) = fs::read_to_string(workspace_root.join(rel)) {
            return Some((rel.clone(), text));
        }
    }
    None
}

fn pnpm_importers(text: &str) -> Result<Vec<String>, String> {
    let mut in_importers = false;
    let mut out = Vec::new();
    for line in text.lines() {
        if !in_importers {
            if line.trim() == "importers:" {
                in_importers = true;
            }
            continue;
        }
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            break;
        }
        if indent != 2 {
            continue;
        }
        let Some((key, _)) = line.trim().split_once(':') else {
            continue;
        };
        let key = key.trim().trim_matches('"').trim_matches('\'');
        if !key.is_empty() && !out.iter().any(|item| item == key) {
            out.push(key.to_string());
        }
    }
    Ok(out)
}

fn validate_npm_lock(text: &str, parsed: &ParsedManifest, lock_file: &str) -> Result<(), String> {
    let value: Value =
        serde_json::from_str(text).map_err(|error| format!("{lock_file} is not JSON: {error}"))?;
    let obj = value
        .as_object()
        .ok_or_else(|| format!("{lock_file} must be a JSON object"))?;
    let version = obj
        .get("lockfileVersion")
        .and_then(Value::as_f64)
        .ok_or_else(|| format!("{lock_file} is missing numeric lockfileVersion"))?;
    if version < 1.0 {
        return Err(format!("{lock_file} lockfileVersion must be >= 1"));
    }
    if let Some(packages) = obj.get("packages") {
        let packages = packages
            .as_object()
            .ok_or_else(|| format!("{lock_file} packages must be an object"))?;
        if !packages.contains_key("") {
            return Err(format!(
                "{lock_file} packages is missing the root \"\" entry"
            ));
        }
        for member in &parsed.member_dirs {
            if member != "." && !packages.contains_key(member) {
                return Err(format!(
                    "{lock_file} packages is missing workspace member `{member}`"
                ));
            }
        }
    } else if obj.get("dependencies").and_then(Value::as_object).is_none() {
        return Err(format!(
            "{lock_file} requires a packages or dependencies object"
        ));
    }
    Ok(())
}

fn yarn_lock_is_berry(text: &str) -> bool {
    text.lines().any(|line| line.trim() == "__metadata:")
}

fn yarn_lock_entry_keys(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty()
                || trimmed.starts_with('#')
                || line.trim_start() != line
                || trimmed == "__metadata:"
                || !trimmed.ends_with(':')
            {
                return None;
            }
            Some(
                trimmed
                    .trim_end_matches(':')
                    .trim_matches('"')
                    .trim_matches('\'')
                    .trim()
                    .to_string(),
            )
        })
        .collect()
}

fn validate_yarn_lock(text: &str, parsed: &ParsedManifest) -> Result<(), String> {
    let lines: Vec<&str> = text.lines().collect();
    let classic = lines.iter().any(|line| line.trim() == "# yarn lockfile v1");
    if classic {
        let keys = yarn_lock_entry_keys(text);
        if keys.is_empty() {
            return Err("yarn.lock classic header has no entries".into());
        }
        // Yarn classic v1 does not write local workspace packages into yarn.lock.
        return Ok(());
    }
    if yarn_lock_is_berry(text) {
        let keys = yarn_lock_entry_keys(text);
        if keys.is_empty() {
            return Err("yarn.lock Berry metadata has no package entries".into());
        }
        validate_yarn_workspace_members(&keys, parsed)?;
        return Ok(());
    }
    Err("yarn.lock is neither classic v1 nor a Berry lockfile".into())
}

fn validate_yarn_workspace_members(keys: &[String], parsed: &ParsedManifest) -> Result<(), String> {
    for member in parsed
        .members
        .iter()
        .filter(|member| **member != parsed.name)
    {
        let prefix = format!("{member}@");
        if !keys
            .iter()
            .any(|key| key == member || key.starts_with(&prefix))
        {
            return Err(format!(
                "yarn.lock has no entry for workspace member `{member}`"
            ));
        }
    }
    Ok(())
}

fn safe_package_stem(name: &str) -> Result<String, AdapterError> {
    let mut sanitized = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
            sanitized.push(ch);
        } else {
            sanitized.push('-');
        }
    }
    let stem = sanitized
        .trim_matches(|ch| ch == '-' || ch == '.')
        .to_string();
    if stem.is_empty() || stem == "." || stem == ".." || stem.contains('/') || stem.contains('\\') {
        return Err(AdapterError::new(
            SELECTOR_CODE,
            format!("cannot derive safe yarn pack filename from `{name}`"),
        ));
    }
    Ok(stem)
}

fn validate_native_lock(
    kind: LanguageKind,
    package_manager: Option<&str>,
    lock_file: &str,
    text: &str,
    parsed: &ParsedManifest,
) -> Result<(), String> {
    let name = &parsed.name;
    if text.trim().is_empty() {
        return Err("lockfile is empty".into());
    }
    match kind {
        LanguageKind::Python => {
            let needle = format!("name = \"{name}\"");
            if text.lines().any(|line| line.trim() == needle) {
                Ok(())
            } else {
                Err(format!("expected package entry `{name}`"))
            }
        }
        LanguageKind::Node => {
            let manager = package_manager.unwrap_or("pnpm");
            match manager {
                "npm" => validate_npm_lock(text, parsed, lock_file),
                "yarn" => validate_yarn_lock(text, parsed),
                _ => {
                    if !text.contains("lockfileVersion") {
                        return Err("pnpm-lock.yaml has no lockfileVersion".into());
                    }
                    let importers = pnpm_importers(text)?;
                    if importers.is_empty() {
                        return Err("pnpm-lock.yaml has no importers".into());
                    }
                    for expected in &parsed.member_dirs {
                        if !importers.iter().any(|item| item == expected) {
                            return Err(format!("missing workspace importer `{expected}`"));
                        }
                    }
                    for importer in &importers {
                        if !parsed.member_dirs.iter().any(|item| item == importer) {
                            return Err(format!("unknown workspace importer `{importer}`"));
                        }
                    }
                    Ok(())
                }
            }
        }
        LanguageKind::Dotnet => {
            let value: Value = serde_json::from_str(text)
                .map_err(|error| format!("packages.lock.json is not JSON: {error}"))?;
            if value.get("version").is_some()
                && value
                    .get("dependencies")
                    .and_then(Value::as_object)
                    .is_some()
            {
                Ok(())
            } else {
                Err("packages.lock.json lacks version/dependencies".into())
            }
        }
        LanguageKind::Gradle => {
            let lines: Vec<&str> = text
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
                .collect();
            let valid = !lines.is_empty()
                && lines.iter().all(|line| {
                    line.strip_prefix("empty=")
                        .is_some_and(|value| !value.is_empty())
                        || (line.contains(':') && line.contains('='))
                });
            if valid {
                Ok(())
            } else {
                Err(
                    "gradle.lockfile has no valid locked dependency or empty-configuration lines"
                        .into(),
                )
            }
        }
        LanguageKind::Flutter => {
            if text.lines().any(|line| line.trim() == "packages:") {
                Ok(())
            } else {
                Err("pubspec.lock has no packages section".into())
            }
        }
        LanguageKind::Swiftpm => {
            let value: Value = serde_json::from_str(text)
                .map_err(|error| format!("Package.resolved is not JSON: {error}"))?;
            let pins = value
                .pointer("/pins")
                .or_else(|| value.pointer("/object/pins"));
            if pins.is_some_and(Value::is_array) {
                Ok(())
            } else {
                Err("Package.resolved has no pins array".into())
            }
        }
        LanguageKind::Colcon => Ok(()),
    }
}

fn scan_artifacts(workspace_root: &Path, dir_rel: &str) -> Vec<AdapterArtifact> {
    let root = absolute_workspace_root(workspace_root);
    let dir = root.join(dir_rel);
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut files = Vec::new();
    collect_files(&dir, &mut files);
    files.sort();
    let mut artifacts = Vec::new();
    for path in files.into_iter().take(200) {
        let rel = match workspace_relative_path(&root, &path, LOCATOR_CODE) {
            Ok(rel) => rel,
            Err(_) => continue,
        };
        let label = path.strip_prefix(&dir).unwrap_or(&path);
        let id = label
            .to_string_lossy()
            .replace(['/', '\\'], "-")
            .trim_start_matches('-')
            .to_string();
        if id.is_empty() {
            continue;
        }
        let kind = artifact_kind(&path);
        if let Ok(artifact) = AdapterArtifact::new(id, kind, rel) {
            artifacts.push(artifact);
        }
    }
    artifacts
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect_files(&path, out);
        } else if file_type.is_file() {
            out.push(path);
        }
    }
}

fn artifact_kind(path: &Path) -> &'static str {
    let ext = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
    match ext.to_ascii_lowercase().as_str() {
        "whl" => "python-wheel",
        "tar" | "gz" | "tgz" => "archive",
        "zip" => "archive",
        "jar" | "aar" => "jar",
        "apk" => "android-apk",
        "nupkg" => "nupkg",
        "dll" | "so" | "dylib" | "a" => "library",
        "exe" | "" => "binary",
        _ => "file",
    }
}

fn manifest_dir(manifest: &str) -> String {
    match manifest.rsplit_once('/') {
        Some((dir, _)) if !dir.is_empty() => dir.to_string(),
        _ => ".".to_string(),
    }
}

fn manifest_filename(manifest: &str) -> String {
    manifest
        .rsplit_once('/')
        .map(|(_, file)| file.to_string())
        .unwrap_or_else(|| manifest.to_string())
}

fn manifest_file_stem(manifest: &str) -> String {
    let file = manifest_filename(manifest);
    file.rsplit_once('.')
        .map(|(stem, _)| stem.to_string())
        .unwrap_or(file)
}

fn sibling_rel(manifest: &str, file: &str) -> Option<String> {
    match manifest.rsplit_once('/') {
        Some((dir, _)) if !dir.is_empty() => Some(format!("{dir}/{file}")),
        Some(_) => Some(file.to_string()),
        None => Some(file.to_string()),
    }
}

fn append_run_args(action: &mut PlanAction, args: &[String]) {
    match action {
        PlanAction::Command { spec, .. } => spec.args.extend(args.iter().cloned()),
        PlanAction::Sequence { commands, .. } => {
            if let Some(spec) = commands.last_mut() {
                spec.args.extend(args.iter().cloned());
            }
        }
        PlanAction::RemoveDir { .. } => {}
    }
}

fn relative_between(from_dir: &str, to: &str) -> String {
    let from: Vec<&str> = if from_dir == "." {
        Vec::new()
    } else {
        from_dir
            .split('/')
            .filter(|part| !part.is_empty() && *part != ".")
            .collect()
    };
    let to_parts: Vec<&str> = to
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    let mut common = 0;
    while common < from.len() && common < to_parts.len() && from[common] == to_parts[common] {
        common += 1;
    }
    let mut out: Vec<String> = std::iter::repeat_n("..".to_string(), from.len() - common).collect();
    out.extend(to_parts[common..].iter().map(|part| (*part).to_string()));
    if out.is_empty() {
        ".".into()
    } else {
        out.join("/")
    }
}

fn quoted_after(text: &str, needle: &str) -> Option<String> {
    let index = text.find(needle)?;
    let rest = &text[index + needle.len()..];
    let start = rest
        .char_indices()
        .find(|(_, ch)| *ch == '"' || *ch == '\'')?
        .0;
    let quote = rest[start..].chars().next()?;
    let tail = &rest[start + quote.len_utf8()..];
    let end = tail.find(quote)?;
    Some(tail[..end].to_string())
}

fn quoted_all(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '"' || ch == '\'' {
            let quote = ch;
            let mut value = String::new();
            for next in chars.by_ref() {
                if next == quote {
                    break;
                }
                value.push(next);
            }
            out.push(value);
        }
    }
    out
}

fn xml_tag(text: &str, tag: &str) -> Option<String> {
    xml_tags(text, tag).into_iter().next()
}

fn xml_tags(text: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(&open) {
        let after_open = &rest[start + open.len()..];
        let Some(end) = after_open.find(&close) else {
            break;
        };
        out.push(after_open[..end].trim().to_string());
        rest = &after_open[end + close.len()..];
    }
    out
}

fn yaml_scalar(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        if line.starts_with(char::is_whitespace) || line.trim_start().starts_with('#') {
            continue;
        }
        let Some((found, value)) = line.split_once(':') else {
            continue;
        };
        if found.trim() == key {
            let value = value.trim().trim_matches('"').trim_matches('\'');
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn verb_name(verb: Verb) -> &'static str {
    verb.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_are_workspace_scoped() {
        assert_eq!(
            relative_between(".", ".polyorch/build/x"),
            ".polyorch/build/x"
        );
        assert_eq!(
            relative_between("pkg", ".polyorch/build/x"),
            "../.polyorch/build/x"
        );
        assert_eq!(relative_between("a/b", "a/b/c"), "c");
    }

    #[test]
    fn quoted_and_yaml_helpers_extract_native_names() {
        assert_eq!(
            quoted_after("rootProject.name = 'demo'", "rootProject.name").as_deref(),
            Some("demo")
        );
        assert_eq!(
            yaml_scalar("name: demo\nversion: 0.1.0\n", "name").as_deref(),
            Some("demo")
        );
    }
}
