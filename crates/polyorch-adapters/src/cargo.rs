//! Cargo adapter: metadata probe, selector validation and JSON message mapping.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{
    absolute_workspace_root, command_env, mode_env_keys, resolve_program, resolve_workspace_rel,
    validate_workspace_rel, workspace_relative_path, AdapterArtifact, AdapterError, AdapterGraph,
    AdapterPlan, AdapterStreamCallback, BuildAdapter, CapabilityCard, CommandSpec,
    ContributionKind, Diagnostic, Face, GraphNode, Mode, NativeDiagnostic, NativeLocation,
    ProbeReport, RunContext, RunOutcome, Verb, BUILTIN_CONTRACT,
};

const ADAPTER_ID: &str = "cargo";
const SELECTOR_CODE: &str = "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID";
const METADATA_CODE: &str = "POLYORCH_ADAPTER_CARGO_METADATA_FAILED";
const BUILD_CODE: &str = "POLYORCH_ADAPTER_CARGO_BUILD_FAILED";
const LOCATOR_CODE: &str = "POLYORCH_ADAPTER_ARTIFACT_LOCATOR_INVALID";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CargoSelector {
    #[serde(default)]
    pub package: Option<String>,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub all_features: bool,
    #[serde(default)]
    pub no_default_features: bool,
}

#[derive(Debug, Clone)]
pub struct CargoAdapter {
    target: String,
    manifest: String,
    selector: CargoSelector,
    cargo_program: String,
    last_artifacts: Arc<Mutex<Vec<AdapterArtifact>>>,
}

impl CargoAdapter {
    pub fn new(
        target: impl Into<String>,
        manifest: impl Into<String>,
        selector: CargoSelector,
    ) -> Result<Self, AdapterError> {
        let manifest = validate_workspace_rel(&manifest.into(), "manifest").map_err(|error| {
            AdapterError::new("POLYORCH_CONFIG_INVALID_PATH", error.diagnostic.message)
        })?;
        if let Some(package) = &selector.package {
            validate_selector_name(package, "package")?;
        }
        if let Some(profile) = &selector.profile {
            validate_selector_name(profile, "profile")?;
        }
        for feature in &selector.features {
            validate_selector_name(feature, "features")?;
        }
        Ok(Self {
            target: target.into(),
            manifest,
            selector,
            cargo_program: "cargo".into(),
            last_artifacts: Arc::new(Mutex::new(Vec::new())),
        })
    }

    pub fn with_program(mut self, program: impl Into<String>) -> Self {
        self.cargo_program = program.into();
        self
    }

    fn mode_flags(ctx: &RunContext) -> Vec<String> {
        match ctx.mode {
            Mode::Default => Vec::new(),
            Mode::Locked => vec!["--locked".to_string()],
            Mode::Frozen => vec!["--locked".to_string(), "--offline".to_string()],
        }
    }

    fn target_dir_rel(&self, ctx: &RunContext) -> Result<String, AdapterError> {
        let workspace_root = absolute_workspace_root(&ctx.workspace_root);
        let build_root = if ctx.build_root.is_absolute() {
            ctx.build_root.clone()
        } else {
            workspace_root.join(&ctx.build_root)
        };
        let target_dir = build_root
            .join(&self.target)
            .join(&ctx.platform)
            .join("cargo");
        workspace_relative_path(&workspace_root, &target_dir, LOCATOR_CODE)
    }

    fn clean_outcome(&self, ctx: &RunContext) -> Result<RunOutcome, AdapterError> {
        let workspace_root = absolute_workspace_root(&ctx.workspace_root);
        let rel = self.target_dir_rel(ctx)?;
        let abs = workspace_root.join(&rel);
        let logs = match fs::symlink_metadata(&abs) {
            Ok(_) => {
                polyorch_core::state_fs::remove_dir_all(&workspace_root, &rel).map_err(
                    |error| {
                        AdapterError::new(
                            BUILD_CODE,
                            format!(
                                "failed to remove Cargo target directory `{rel}`: {}",
                                error.diagnostic.message
                            ),
                        )
                        .with_target(self.target.clone())
                    },
                )?;
                format!("removed Cargo target directory `{rel}`")
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                format!("Cargo target directory `{rel}` is not present; clean is a no-op")
            }
            Err(error) => {
                return Err(AdapterError::new(
                    BUILD_CODE,
                    format!("cannot inspect Cargo target directory `{rel}`: {error}"),
                )
                .with_target(self.target.clone()))
            }
        };
        if let Ok(mut cached) = self.last_artifacts.lock() {
            cached.clear();
        }
        Ok(RunOutcome {
            target: self.target.clone(),
            verb: Verb::Clean,
            success: true,
            exit_code: Some(0),
            stdout: String::new(),
            stderr: String::new(),
            logs,
            diagnostics: Vec::new(),
            compiler_diagnostics: Vec::new(),
            artifacts: Vec::new(),
            outputs: vec![rel],
        })
    }

    fn metadata_spec(&self, ctx: &RunContext) -> CommandSpec {
        let mut args = vec![
            "metadata".to_string(),
            "--format-version".to_string(),
            "1".to_string(),
            "--no-deps".to_string(),
            "--manifest-path".to_string(),
            self.manifest.clone(),
        ];
        args.extend(Self::mode_flags(ctx));
        CommandSpec {
            program: self.cargo_program.clone(),
            args,
            cwd: ".".into(),
            env_keys: mode_env_keys(&command_env(ctx)),
            env: Default::default(),
        }
    }

    fn common_selector_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        if let Some(package) = &self.selector.package {
            args.push("--package".to_string());
            args.push(package.clone());
        }
        if let Some(profile) = &self.selector.profile {
            args.push("--profile".to_string());
            args.push(profile.clone());
        }
        if !self.selector.features.is_empty() {
            args.push("--features".to_string());
            args.push(self.selector.features.join(","));
        }
        if self.selector.all_features {
            args.push("--all-features".to_string());
        }
        if self.selector.no_default_features {
            args.push("--no-default-features".to_string());
        }
        args
    }

    fn command_spec(
        &self,
        ctx: &RunContext,
        resolved: &ResolvedCargo,
        verb: Verb,
    ) -> Result<CommandSpec, AdapterError> {
        let target_dir = self.target_dir_rel(ctx)?;
        let env_keys = mode_env_keys(&command_env(ctx));
        let mut args = match verb {
            Verb::Configure | Verb::Install | Verb::Deploy => {
                return Err(AdapterError::new(
                    "POLYORCH_ADAPTER_CAPABILITY_UNAVAILABLE",
                    format!("adapter `cargo` does not support verb `{}`", verb.as_str()),
                )
                .with_target(self.target.clone()))
            }
            Verb::Build => vec!["build".to_string()],
            Verb::Test => vec!["test".to_string()],
            Verb::Pack => vec!["package".to_string()],
            Verb::Clean => vec!["clean".to_string()],
            Verb::Run => vec!["run".to_string()],
        };
        args.extend([
            "--manifest-path".to_string(),
            self.manifest.clone(),
            "--target-dir".to_string(),
            target_dir,
        ]);
        if verb != Verb::Clean {
            args.extend(Self::mode_flags(ctx));
        }
        match verb {
            Verb::Clean => {
                if let Some(package) = &self.selector.package {
                    args.push("--package".to_string());
                    args.push(package.clone());
                }
            }
            Verb::Pack => {
                args.push("--no-verify".to_string());
                args.push("--allow-dirty".to_string());
                args.extend(self.package_selector_args(resolved));
            }
            Verb::Build | Verb::Test | Verb::Run => {
                args.extend(self.common_selector_args());
                args.push("--message-format=json".to_string());
                if verb == Verb::Run && !ctx.args.is_empty() {
                    args.push("--".to_string());
                    args.extend(ctx.args.iter().cloned());
                }
            }
            Verb::Configure | Verb::Install | Verb::Deploy => unreachable!(),
        }
        Ok(CommandSpec {
            program: self.cargo_program.clone(),
            args,
            cwd: ".".into(),
            env_keys,
            env: Default::default(),
        })
    }

    fn package_selector_args(&self, _resolved: &ResolvedCargo) -> Vec<String> {
        let mut args = Vec::new();
        if let Some(package) = &self.selector.package {
            args.push("--package".to_string());
            args.push(package.clone());
        }
        if !self.selector.features.is_empty() {
            args.push("--features".to_string());
            args.push(self.selector.features.join(","));
        }
        if self.selector.all_features {
            args.push("--all-features".to_string());
        }
        if self.selector.no_default_features {
            args.push("--no-default-features".to_string());
        }
        args
    }

    fn execute(
        &self,
        spec: &CommandSpec,
        ctx: &RunContext,
        failure_code: &str,
        on_chunk: &mut AdapterStreamCallback<'_>,
    ) -> Result<NativeRun, AdapterError> {
        let cwd = resolve_workspace_rel(
            &ctx.workspace_root,
            &spec.cwd,
            "cwd",
            "POLYORCH_CONFIG_INVALID_PATH",
        )?;
        let env = command_env(ctx);
        let program = resolve_program(&spec.program, &env, &cwd, failure_code)?;
        let outcome = crate::run_streaming_command(&program, &spec.args, &cwd, &env, ctx, on_chunk)
            .map_err(|error| {
                AdapterError::new(
                    failure_code,
                    format!(
                        "failed to execute `{}`: {}",
                        spec.program, error.diagnostic.message
                    ),
                )
            })?;
        if outcome.cancelled {
            return Err(AdapterError::new(
                "POLYORCH_TASK_CANCELLED",
                format!("cargo `{}` command was cancelled", spec.program),
            )
            .with_target(self.target.clone()));
        }
        if outcome.timed_out {
            return Err(AdapterError::new(
                "POLYORCH_TASK_TIMEOUT",
                format!("cargo `{}` command timed out", spec.program),
            )
            .with_target(self.target.clone()));
        }
        let stdout = String::from_utf8_lossy(&outcome.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&outcome.stderr).into_owned();
        Ok(NativeRun {
            success: outcome.success(),
            exit_code: outcome.exit_code,
            stdout,
            stderr,
        })
    }

    fn resolve_metadata(&self, ctx: &RunContext) -> Result<ResolvedCargo, AdapterError> {
        let spec = self.metadata_spec(ctx);
        let run = self.execute(&spec, ctx, METADATA_CODE, &mut |_, _| {})?;
        if !run.success {
            return Err(AdapterError::new(
                METADATA_CODE,
                format!("cargo metadata failed for `{}`", self.manifest),
            )
            .with_detail(json!({
                "exit_code": run.exit_code,
                "stderr": run.stderr,
                "args": spec.args,
            })));
        }
        let metadata: CargoMetadata = serde_json::from_str(&run.stdout).map_err(|error| {
            AdapterError::new(
                METADATA_CODE,
                format!("invalid cargo metadata JSON: {error}"),
            )
        })?;
        let workspace_root = absolute_workspace_root(&ctx.workspace_root);
        let metadata_root = Path::new(&metadata.workspace_root);
        let workspace_rel = workspace_relative_path(&workspace_root, metadata_root, METADATA_CODE)?;
        let member_ids: BTreeSet<&str> = metadata
            .workspace_members
            .iter()
            .map(String::as_str)
            .collect();
        let packages: Vec<&CargoPackage> = metadata
            .packages
            .iter()
            .filter(|package| member_ids.contains(package.id.as_str()))
            .collect();
        let default_ids: Vec<&str> = if metadata.workspace_default_members.is_empty() {
            metadata
                .workspace_members
                .iter()
                .map(String::as_str)
                .collect()
        } else {
            metadata
                .workspace_default_members
                .iter()
                .map(String::as_str)
                .collect()
        };
        let default_members: Vec<String> = default_ids
            .iter()
            .filter_map(|id| {
                packages
                    .iter()
                    .find(|package| package.id == *id)
                    .map(|package| package.name.clone())
            })
            .collect();
        let selected_packages: Vec<&CargoPackage> =
            if let Some(package_name) = &self.selector.package {
                let found: Vec<&CargoPackage> = packages
                    .iter()
                    .copied()
                    .filter(|package| package.name == *package_name)
                    .collect();
                if found.is_empty() {
                    return Err(AdapterError::new(
                        SELECTOR_CODE,
                        format!(
                            "cargo package `{package_name}` is not a workspace member of `{}`",
                            self.manifest
                        ),
                    ));
                }
                found
            } else {
                packages
                    .iter()
                    .copied()
                    .filter(|package| default_ids.contains(&package.id.as_str()))
                    .collect()
            };
        if let Some(profile) = &self.selector.profile {
            validate_profile(profile, metadata_root)?;
        }
        let available_features: BTreeSet<&str> = selected_packages
            .iter()
            .flat_map(|package| package.features.keys().map(String::as_str))
            .collect();
        for feature in &self.selector.features {
            if !available_features.contains(feature.as_str()) {
                return Err(AdapterError::new(
                    SELECTOR_CODE,
                    format!(
                        "cargo feature `{feature}` is not present in selected package(s) for `{}`",
                        self.manifest
                    ),
                ));
            }
        }
        let mut package_summaries = Vec::new();
        for package in metadata.packages.iter().cloned() {
            let manifest_rel = workspace_relative_path(
                &workspace_root,
                Path::new(&package.manifest_path),
                METADATA_CODE,
            )?;
            package_summaries.push(json!({
                "name": package.name,
                "version": package.version,
                "manifest": manifest_rel,
                "features": package.features.keys().cloned().collect::<Vec<_>>(),
                "targets": package.targets.iter().map(|target| target.name.clone()).collect::<Vec<_>>(),
            }));
        }
        package_summaries.sort_by(|left, right| {
            left.get("name")
                .and_then(Value::as_str)
                .cmp(&right.get("name").and_then(Value::as_str))
        });
        Ok(ResolvedCargo {
            workspace_rel,
            default_members,
            selected_members: selected_packages
                .iter()
                .map(|package| package.name.clone())
                .collect(),
            package_summaries,
        })
    }

    fn parse_json_messages(
        &self,
        stdout: &str,
        stderr: &str,
        workspace_root: &Path,
    ) -> ParsedMessages {
        let mut diagnostics = Vec::new();
        let mut artifacts = Vec::new();
        let mut human_lines = Vec::new();
        for line in stdout.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let value: Value = match serde_json::from_str(trimmed) {
                Ok(value) => value,
                Err(_) => {
                    human_lines.push(line.to_string());
                    continue;
                }
            };
            match value.get("reason").and_then(Value::as_str) {
                Some("compiler-message") => {
                    if let Some(message) = value.get("message") {
                        if let Some(diagnostic) = map_compiler_message(message, workspace_root) {
                            diagnostics.push(diagnostic);
                        }
                    }
                }
                Some("compiler-artifact") => {
                    artifacts.extend(map_compiler_artifact(&value, workspace_root));
                }
                _ => {}
            }
        }
        let mut logs = human_lines.join("\n");
        if !stderr.is_empty() {
            if !logs.is_empty() {
                logs.push('\n');
            }
            logs.push_str(stderr);
        }
        ParsedMessages {
            logs,
            diagnostics,
            artifacts: dedupe_artifacts(artifacts),
        }
    }

    fn outcome(
        &self,
        ctx: &RunContext,
        verb: Verb,
        spec: &CommandSpec,
        run: NativeRun,
        parse_json: bool,
    ) -> RunOutcome {
        let workspace_root = absolute_workspace_root(&ctx.workspace_root);
        let parsed = if parse_json {
            self.parse_json_messages(&run.stdout, &run.stderr, &workspace_root)
        } else {
            let mut logs = run.stdout.clone();
            if !run.stderr.is_empty() {
                if !logs.is_empty() {
                    logs.push('\n');
                }
                logs.push_str(&run.stderr);
            }
            ParsedMessages {
                logs,
                diagnostics: Vec::new(),
                artifacts: Vec::new(),
            }
        };
        if verb == Verb::Clean && run.success {
            if let Ok(mut cached) = self.last_artifacts.lock() {
                cached.clear();
            }
        }
        if !parsed.artifacts.is_empty() {
            if let Ok(mut cached) = self.last_artifacts.lock() {
                *cached = parsed.artifacts.clone();
            }
        }
        let mut diagnostics = Vec::new();
        if !run.success {
            let mut detail = json!({
                "exit_code": run.exit_code,
                "args": spec.args,
                "logs": parsed.logs,
            });
            if let Some(location) = parsed
                .diagnostics
                .iter()
                .find(|d| d.severity == "error" && d.location.is_some())
                .or_else(|| parsed.diagnostics.iter().find(|d| d.location.is_some()))
                .and_then(|d| d.location.as_ref())
            {
                detail["location"] = serde_json::to_value(location).unwrap_or(Value::Null);
            }
            diagnostics.push(
                Diagnostic::error(
                    BUILD_CODE,
                    format!("cargo {} failed for `{}`", verb_name(verb), self.manifest),
                )
                .with_target(self.target.clone())
                .with_detail(detail),
            );
        }
        RunOutcome {
            target: self.target.clone(),
            verb,
            success: run.success,
            exit_code: run.exit_code,
            stdout: run.stdout,
            stderr: run.stderr,
            logs: parsed.logs,
            diagnostics,
            compiler_diagnostics: parsed.diagnostics,
            artifacts: parsed.artifacts,
            outputs: Vec::new(),
        }
    }
}

impl CargoAdapter {
    fn run_with_stream(
        &self,
        ctx: &RunContext,
        verb: Verb,
        on_chunk: &mut AdapterStreamCallback<'_>,
    ) -> Result<RunOutcome, AdapterError> {
        if verb == Verb::Clean {
            return self.clean_outcome(ctx);
        }
        let resolved = self.resolve_metadata(ctx)?;
        let spec = self.command_spec(ctx, &resolved, verb)?;
        let parse_json = matches!(verb, Verb::Build | Verb::Test | Verb::Run);
        let run = self.execute(&spec, ctx, BUILD_CODE, on_chunk)?;
        let mut outcome = self.outcome(ctx, verb, &spec, run, parse_json);
        if verb == Verb::Pack && outcome.success {
            let workspace_root = absolute_workspace_root(&ctx.workspace_root);
            let package_dir = workspace_root
                .join(self.target_dir_rel(ctx)?)
                .join("package");
            if let Some(out_rel) = &ctx.action_out_dir {
                let out_abs =
                    resolve_workspace_rel(&workspace_root, out_rel, "out_dir", LOCATOR_CODE)?;
                if out_abs.exists() {
                    let nonempty = std::fs::read_dir(&out_abs)
                        .map(|mut entries| entries.next().is_some())
                        .unwrap_or(false);
                    if nonempty {
                        return Err(AdapterError::new(
                            "POLYORCH_ADAPTER_PACK_DEST_NONEMPTY",
                            format!("pack destination `{out_rel}` already exists and is not empty"),
                        )
                        .with_target(self.target.clone()));
                    }
                }
                std::fs::create_dir_all(&out_abs).map_err(|e| {
                    AdapterError::new(BUILD_CODE, format!("cannot create pack destination: {e}"))
                })?;
                collect_packaged_crates(&package_dir, &out_abs, &self.target)?;
                outcome.outputs.push(out_rel.clone());
            } else {
                let packaged =
                    collect_default_package_outputs(&package_dir, &workspace_root, &self.target)?;
                if !packaged.artifacts.is_empty() {
                    if let Ok(mut cached) = self.last_artifacts.lock() {
                        *cached = packaged.artifacts.clone();
                    }
                }
                outcome.outputs.extend(packaged.outputs);
                outcome.artifacts = packaged.artifacts;
            }
        }
        Ok(outcome)
    }
}

impl BuildAdapter for CargoAdapter {
    fn adapter(&self) -> &str {
        ADAPTER_ID
    }

    fn target(&self) -> &str {
        &self.target
    }

    fn capability(&self) -> CapabilityCard {
        CapabilityCard {
            face: Face::Adapter,
            verbs: vec![Verb::Build, Verb::Test, Verb::Pack, Verb::Clean, Verb::Run],
            readonly_probe: true,
            probe_requires_configure: false,
            supports_job_hint: true,
            supports_cancel: false,
            supports_events: true,
            contribution_kinds: vec![
                ContributionKind::EnvDelta,
                ContributionKind::ToolchainFile,
                ContributionKind::Prefix,
            ],
            declares_outputs: false,
            network_required: true,
            protocol_contract: BUILTIN_CONTRACT.into(),
            owns_dependencies: true,
            prerequisites: Default::default(),
        }
    }

    fn probe_readonly(&self, ctx: &RunContext) -> Result<ProbeReport, AdapterError> {
        let resolved = self.resolve_metadata(ctx)?;
        let native_identity = json!({
            "adapter": ADAPTER_ID,
            "manifest": self.manifest,
            "workspace_root": resolved.workspace_rel,
            "packages": resolved.package_summaries,
            "default_members": resolved.default_members,
        });
        Ok(ProbeReport {
            target: self.target.clone(),
            adapter: ADAPTER_ID.into(),
            manifest: self.manifest.clone(),
            requires_configure: false,
            selector: json!({
                "package": self.selector.package,
                "profile": self.selector.profile,
                "features": self.selector.features,
                "all_features": self.selector.all_features,
                "no_default_features": self.selector.no_default_features,
            }),
            native_identity: Some(native_identity),
            default_members: resolved.default_members,
            artifacts: self.artifacts(ctx).unwrap_or_default(),
            diagnostics: Vec::new(),
            file_api_query: None,
        })
    }

    fn probe_configure(&self, ctx: &RunContext) -> Result<ProbeReport, AdapterError> {
        self.probe_readonly(ctx)
    }

    fn graph(&self, ctx: &RunContext) -> Result<AdapterGraph, AdapterError> {
        let resolved = self.resolve_metadata(ctx)?;
        let verbs = self.capability().verbs;
        let nodes = resolved
            .selected_members
            .into_iter()
            .map(|name| GraphNode {
                id: name.clone(),
                name,
                kind: "cargo".into(),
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
        if verb == Verb::Clean {
            let target_dir = self.target_dir_rel(ctx)?;
            return Ok(AdapterPlan {
                target: self.target.clone(),
                verb,
                commands: Vec::new(),
                default_members: Vec::new(),
                notes: vec![format!(
                    "clean removes the adapter-owned Cargo target directory `{target_dir}`"
                )],
                outputs: vec![target_dir],
                requires_configure: false,
                diagnostics: Vec::new(),
            });
        }
        let resolved = self.resolve_metadata(ctx)?;
        let spec = self.command_spec(ctx, &resolved, verb)?;
        let default_members = resolved.default_members.clone();
        let mut notes = Vec::new();
        if default_members.is_empty() {
            notes.push("default-members: (none)".to_string());
        } else {
            notes.push(format!("default-members: {}", default_members.join(", ")));
        }
        if self.selector.package.is_none() {
            notes.push(format!(
                "package selector omitted; using Cargo default-members: {}",
                default_members.join(", ")
            ));
        }
        Ok(AdapterPlan {
            target: self.target.clone(),
            verb,
            commands: vec![spec],
            default_members,
            notes,
            outputs: Vec::new(),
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

#[derive(Debug, Deserialize)]
struct CargoMetadata {
    packages: Vec<CargoPackage>,
    #[serde(default)]
    workspace_members: Vec<String>,
    #[serde(default)]
    workspace_default_members: Vec<String>,
    workspace_root: String,
}

#[derive(Debug, Clone, Deserialize)]
struct CargoPackage {
    id: String,
    name: String,
    version: String,
    manifest_path: String,
    #[serde(default)]
    features: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    targets: Vec<CargoTarget>,
}

#[derive(Debug, Clone, Deserialize)]
struct CargoTarget {
    name: String,
}

struct ResolvedCargo {
    workspace_rel: String,
    default_members: Vec<String>,
    selected_members: Vec<String>,
    package_summaries: Vec<Value>,
}

struct NativeRun {
    success: bool,
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
}

struct ParsedMessages {
    logs: String,
    diagnostics: Vec<NativeDiagnostic>,
    artifacts: Vec<AdapterArtifact>,
}

fn validate_selector_name(value: &str, field: &str) -> Result<(), AdapterError> {
    if value.is_empty()
        || value.starts_with('-')
        || value
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control() || ch == '=')
    {
        return Err(AdapterError::new(
            SELECTOR_CODE,
            format!("invalid Cargo selector `{field}` value `{value}`"),
        ));
    }
    Ok(())
}

fn validate_profile(profile: &str, metadata_root: &Path) -> Result<(), AdapterError> {
    if matches!(profile, "dev" | "release" | "test" | "bench") {
        return Ok(());
    }
    let manifest_path = metadata_root.join("Cargo.toml");
    let text = fs::read_to_string(&manifest_path).map_err(|error| {
        AdapterError::new(
            METADATA_CODE,
            format!("cannot read workspace Cargo.toml for profile validation: {error}"),
        )
    })?;
    let value: toml::Value = toml::from_str(&text).map_err(|error| {
        AdapterError::new(
            METADATA_CODE,
            format!("cannot parse workspace Cargo.toml for profile validation: {error}"),
        )
    })?;
    let declared = value
        .get("profile")
        .and_then(toml::Value::as_table)
        .map(|table| table.contains_key(profile))
        .unwrap_or(false);
    if !declared {
        return Err(AdapterError::new(
            SELECTOR_CODE,
            format!("cargo profile `{profile}` is not declared in the workspace manifest"),
        ));
    }
    Ok(())
}

fn map_compiler_message(message: &Value, workspace_root: &Path) -> Option<NativeDiagnostic> {
    let severity = message
        .get("level")
        .and_then(Value::as_str)
        .unwrap_or("note")
        .to_string();
    let text = message.get("message").and_then(Value::as_str)?.to_string();
    let code = message
        .get("code")
        .and_then(|code| code.get("code"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let rendered = message
        .get("rendered")
        .and_then(Value::as_str)
        .map(str::to_string);
    let location = message
        .get("spans")
        .and_then(Value::as_array)
        .and_then(|spans| select_primary_span(spans, workspace_root));
    Some(NativeDiagnostic {
        source: "rustc".into(),
        severity,
        message: text,
        code,
        rendered,
        location,
    })
}

fn select_primary_span(spans: &[Value], workspace_root: &Path) -> Option<NativeLocation> {
    let with_file = |span: &&Value| {
        span.get("file_name")
            .and_then(Value::as_str)
            .is_some_and(|name| !name.is_empty())
    };
    let span = spans
        .iter()
        .find(|span| {
            span.get("is_primary").and_then(Value::as_bool) == Some(true) && with_file(span)
        })
        .or_else(|| spans.iter().find(with_file))?;
    let file_name = span.get("file_name").and_then(Value::as_str)?;
    let path = workspace_relative_path(workspace_root, Path::new(file_name), LOCATOR_CODE).ok()?;
    if path == "." {
        return None;
    }
    let line = span
        .get("line_start")
        .and_then(Value::as_u64)
        .filter(|value| *value > 0 && *value <= u32::MAX as u64)? as u32;
    let column = span
        .get("column_start")
        .and_then(Value::as_u64)
        .filter(|value| *value > 0 && *value <= u32::MAX as u64)? as u32;
    let end_line = span
        .get("line_end")
        .and_then(Value::as_u64)
        .filter(|value| *value > 0 && *value <= u32::MAX as u64)
        .map(|value| value as u32);
    let end_column = span
        .get("column_end")
        .and_then(Value::as_u64)
        .filter(|value| *value > 0 && *value <= u32::MAX as u64)
        .map(|value| value as u32);
    Some(NativeLocation {
        path,
        line,
        column,
        end_line,
        end_column,
    })
}

fn map_compiler_artifact(value: &Value, workspace_root: &Path) -> Vec<AdapterArtifact> {
    let target_name = value
        .pointer("/target/name")
        .and_then(Value::as_str)
        .unwrap_or("cargo")
        .to_string();
    let target_kinds: Vec<String> = value
        .pointer("/target/kind")
        .and_then(Value::as_array)
        .map(|kinds| {
            kinds
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let executable = value
        .get("executable")
        .and_then(Value::as_str)
        .map(str::to_string);
    let mut out = Vec::new();
    let filenames = value
        .get("filenames")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for filename in filenames {
        let filename = match filename.as_str() {
            Some(value) => value,
            None => continue,
        };
        let path = Path::new(filename);
        let relative = match workspace_relative_path(workspace_root, path, LOCATOR_CODE) {
            Ok(value) => value,
            Err(_) => continue,
        };
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| relative.clone());
        let kind = if executable.as_deref() == Some(filename)
            || target_kinds.iter().any(|kind| kind == "bin")
        {
            "binary"
        } else if target_kinds.iter().any(|kind| {
            matches!(
                kind.as_str(),
                "lib" | "rlib" | "cdylib" | "staticlib" | "dylib" | "proc-macro"
            )
        }) || name.ends_with(".rlib")
            || name.ends_with(".so")
            || name.contains(".so.")
            || name.ends_with(".a")
            || name.ends_with(".dylib")
            || name.ends_with(".dll")
        {
            "library"
        } else {
            "file"
        };
        let mut native = BTreeMap::new();
        native.insert("cargo_target".to_string(), target_name.clone());
        if let Ok(artifact) = AdapterArtifact::new(name, kind, relative) {
            out.push(AdapterArtifact {
                locator: artifact.locator.with_native(native),
                ..artifact
            });
        }
    }
    out
}

struct DefaultPackageOutputs {
    outputs: Vec<String>,
    artifacts: Vec<AdapterArtifact>,
}

fn collect_default_package_outputs(
    package_dir: &Path,
    workspace_root: &Path,
    target: &str,
) -> Result<DefaultPackageOutputs, AdapterError> {
    let entries = match std::fs::read_dir(package_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(DefaultPackageOutputs {
                outputs: Vec::new(),
                artifacts: Vec::new(),
            })
        }
        Err(error) => {
            return Err(AdapterError::new(
                BUILD_CODE,
                format!("cannot inspect cargo package output: {error}"),
            )
            .with_target(target.to_string()))
        }
    };
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("crate") {
            continue;
        }
        files.push(path);
    }
    files.sort();
    let mut outputs = Vec::new();
    let mut artifacts = Vec::new();
    for path in files {
        let rel = workspace_relative_path(workspace_root, &path, LOCATOR_CODE)?;
        if rel.split('/').any(|part| part == "tmp-crate") {
            continue;
        }
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| rel.clone());
        let artifact = AdapterArtifact::new(name, "archive", rel.clone())
            .map_err(|error| AdapterError::new(LOCATOR_CODE, error.diagnostic.message))?;
        outputs.push(rel);
        artifacts.push(artifact);
    }
    Ok(DefaultPackageOutputs { outputs, artifacts })
}

fn collect_packaged_crates(
    package_dir: &Path,
    out_abs: &Path,
    target: &str,
) -> Result<(), AdapterError> {
    let entries = match std::fs::read_dir(package_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(AdapterError::new(
                BUILD_CODE,
                format!("cannot inspect cargo package output: {error}"),
            )
            .with_target(target.to_string()))
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("crate") {
            continue;
        }
        let name = entry.file_name();
        std::fs::copy(&path, out_abs.join(&name)).map_err(|error| {
            AdapterError::new(
                BUILD_CODE,
                format!("cannot copy cargo package `{}`: {error}", path.display()),
            )
            .with_target(target.to_string())
        })?;
    }
    Ok(())
}

fn dedupe_artifacts(artifacts: Vec<AdapterArtifact>) -> Vec<AdapterArtifact> {
    let mut seen = BTreeMap::new();
    for artifact in artifacts {
        seen.entry(artifact.locator.path.clone())
            .or_insert(artifact);
    }
    seen.into_values().collect()
}

fn verb_name(verb: Verb) -> &'static str {
    verb.as_str()
}
