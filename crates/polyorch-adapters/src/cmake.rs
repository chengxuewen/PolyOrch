//! CMake adapter: static preset probe, out-of-tree enforcement and native verbs.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{
    absolute_workspace_root, command_env, lexical_normalize, mode_env_keys, resolve_program,
    resolve_workspace_rel, validate_workspace_rel, workspace_relative_path, AdapterArtifact,
    AdapterError, AdapterGraph, AdapterPlan, AdapterStreamCallback, BuildAdapter, CapabilityCard,
    CommandSpec, ContributionKind, Face, GraphNode, Mode, ProbeReport, RunContext, RunOutcome,
    Verb, BUILTIN_CONTRACT,
};

const ADAPTER_ID: &str = "cmake";
const BINARY_DIR_CODE: &str = "POLYORCH_ADAPTER_CMAKE_BINARY_DIR_IN_SOURCE";
const SELECTOR_CODE: &str = "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID";
const CONFIGURE_CODE: &str = "POLYORCH_ADAPTER_CMAKE_CONFIGURE_FAILED";
const BUILD_CODE: &str = "POLYORCH_ADAPTER_CMAKE_BUILD_FAILED";
const PACK_EMPTY_CODE: &str = "POLYORCH_ADAPTER_CMAKE_PACK_EMPTY";
const LOCATOR_CODE: &str = "POLYORCH_ADAPTER_ARTIFACT_LOCATOR_INVALID";
const CAPABILITY_CODE: &str = "POLYORCH_ADAPTER_CAPABILITY_UNAVAILABLE";
const NOT_CONFIGURED_CODE: &str = "POLYORCH_ADAPTER_CMAKE_NOT_CONFIGURED";
const PACK_DEST_NONEMPTY_CODE: &str = "POLYORCH_ADAPTER_PACK_DEST_NONEMPTY";
const PACK_SDK_INCOMPLETE_CODE: &str = "POLYORCH_ADAPTER_CMAKE_SDK_INCOMPLETE";
const INSTALL_PREFIX_CODE: &str = "POLYORCH_ADAPTER_INSTALL_PREFIX_REQUIRED";
const INSTALL_DEST_NONEMPTY_CODE: &str = "POLYORCH_ADAPTER_INSTALL_DEST_NONEMPTY";
const INSTALL_REPLACE_REQUIRED_CODE: &str = "POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CmakeSelector {
    pub preset: String,
    #[serde(default)]
    pub native_target: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CmakeAdapter {
    target: String,
    manifest: String,
    selector: CmakeSelector,
    cmake_program: String,
    ctest_program: String,
}

impl CmakeAdapter {
    pub fn new(
        target: impl Into<String>,
        manifest: impl Into<String>,
        selector: CmakeSelector,
    ) -> Result<Self, AdapterError> {
        let manifest = validate_workspace_rel(&manifest.into(), "manifest").map_err(|error| {
            AdapterError::new("POLYORCH_CONFIG_INVALID_PATH", error.diagnostic.message)
        })?;
        validate_native_name(&selector.preset, "preset")?;
        if let Some(native_target) = &selector.native_target {
            validate_native_name(native_target, "native_target")?;
        }
        Ok(Self {
            target: target.into(),
            manifest,
            selector,
            cmake_program: "cmake".into(),
            ctest_program: "ctest".into(),
        })
    }

    pub fn with_programs(
        mut self,
        cmake_program: impl Into<String>,
        ctest_program: impl Into<String>,
    ) -> Self {
        self.cmake_program = cmake_program.into();
        self.ctest_program = ctest_program.into();
        self
    }

    pub fn build_dir(&self, ctx: &RunContext) -> Result<PathBuf, AdapterError> {
        let preset = self.resolve_preset(ctx)?;
        Ok(preset.binary_dir_abs)
    }

    fn resolve_preset(&self, ctx: &RunContext) -> Result<ResolvedPreset, AdapterError> {
        let workspace_root = absolute_workspace_root(&ctx.workspace_root);
        let manifest_abs = resolve_workspace_rel(
            &workspace_root,
            &self.manifest,
            "manifest",
            "POLYORCH_CONFIG_INVALID_PATH",
        )?;
        let manifest_text = fs::read_to_string(&manifest_abs).map_err(|error| {
            AdapterError::new(
                "POLYORCH_CONFIG_INVALID_PATH",
                format!("cannot read CMake presets `{}`: {error}", self.manifest),
            )
        })?;
        let parsed: Value = serde_json::from_str(&manifest_text).map_err(|error| {
            AdapterError::new(
                "POLYORCH_CONFIG_INVALID_SYNTAX",
                format!("invalid CMake presets JSON `{}`: {error}", self.manifest),
            )
        })?;
        let presets = parsed
            .get("configurePresets")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                AdapterError::new(
                    "POLYORCH_CONFIG_INVALID_VALUE",
                    format!("`{}` has no configurePresets array", self.manifest),
                )
            })?;
        let mut selected: Option<&Value> = None;
        for preset in presets {
            if preset.get("name").and_then(Value::as_str) == Some(self.selector.preset.as_str()) {
                selected = Some(preset);
                break;
            }
        }
        let selected = selected.ok_or_else(|| {
            AdapterError::new(
                SELECTOR_CODE,
                format!(
                    "CMake preset `{}` is not declared in `{}`",
                    self.selector.preset, self.manifest
                ),
            )
        })?;
        let source_dir_abs = manifest_abs
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| workspace_root.clone());
        let source_rel = workspace_relative_path(&workspace_root, &source_dir_abs, LOCATOR_CODE)?;
        let allowed_root = lexical_normalize(&workspace_root.join(".polyorch/build"));
        let binary_dir_abs = match selected.get("binaryDir").and_then(Value::as_str) {
            Some(raw) => {
                let expanded =
                    expand_preset_macros(raw, &source_dir_abs, &self.selector.preset, &ctx.env)?;
                let candidate = if Path::new(&expanded).is_absolute() {
                    PathBuf::from(&expanded)
                } else {
                    source_dir_abs.join(&expanded)
                };
                lexical_normalize(&candidate)
            }
            None => lexical_normalize(
                &allowed_root
                    .join(&self.target)
                    .join(&ctx.platform)
                    .join(&self.selector.preset),
            ),
        };
        validate_binary_dir(
            &binary_dir_abs,
            &source_dir_abs,
            &allowed_root,
            &self.manifest,
        )?;
        let binary_dir_rel =
            workspace_relative_path(&workspace_root, &binary_dir_abs, BINARY_DIR_CODE)?;
        let cache_variables = selected
            .get("cacheVariables")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let query_rel = format!(
            "{}/.cmake/api/v1/query/client-polyorch/codemodel-v2",
            binary_dir_rel
        );
        Ok(ResolvedPreset {
            workspace_root,
            source_rel,
            binary_dir_abs,
            binary_dir_rel,
            query_rel,
            cache_variables,
        })
    }

    fn cache_exists(preset: &ResolvedPreset) -> bool {
        preset.binary_dir_abs.join("CMakeCache.txt").is_file()
    }

    fn configure_spec(&self, ctx: &RunContext, preset: &ResolvedPreset) -> CommandSpec {
        let mut args = vec![
            "--preset".to_string(),
            self.selector.preset.clone(),
            "-S".to_string(),
            preset.source_rel.clone(),
            "-B".to_string(),
            preset.binary_dir_rel.clone(),
        ];
        if ctx.mode == Mode::Frozen {
            args.push("-DFETCHCONTENT_FULLY_DISCONNECTED=ON".to_string());
        }
        CommandSpec {
            program: self.cmake_program.clone(),
            args,
            cwd: ".".into(),
            env_keys: mode_env_keys(&command_env(ctx)),
            env: Default::default(),
        }
    }

    fn build_spec(&self, ctx: &RunContext, preset: &ResolvedPreset) -> CommandSpec {
        let mut args = vec!["--build".to_string(), preset.binary_dir_rel.clone()];
        if let Some(target) = &self.selector.native_target {
            args.push("--target".to_string());
            args.push(target.clone());
        }
        CommandSpec {
            program: self.cmake_program.clone(),
            args,
            cwd: ".".into(),
            env_keys: mode_env_keys(&command_env(ctx)),
            env: Default::default(),
        }
    }

    fn test_spec(&self, ctx: &RunContext, preset: &ResolvedPreset) -> CommandSpec {
        CommandSpec {
            program: self.ctest_program.clone(),
            args: vec![
                "--test-dir".to_string(),
                preset.binary_dir_rel.clone(),
                "--output-on-failure".to_string(),
            ],
            cwd: ".".into(),
            env_keys: mode_env_keys(&command_env(ctx)),
            env: Default::default(),
        }
    }

    fn install_spec(
        &self,
        ctx: &RunContext,
        preset: &ResolvedPreset,
        staging_rel: &str,
    ) -> CommandSpec {
        CommandSpec {
            program: self.cmake_program.clone(),
            args: vec![
                "--install".to_string(),
                preset.binary_dir_rel.clone(),
                "--prefix".to_string(),
                staging_rel.to_string(),
            ],
            cwd: ".".into(),
            env_keys: mode_env_keys(&command_env(ctx)),
            env: Default::default(),
        }
    }

    fn staging_rel(preset: &ResolvedPreset) -> String {
        if preset.binary_dir_rel == "." {
            "install".to_string()
        } else {
            format!("{}/install", preset.binary_dir_rel)
        }
    }

    fn execute_native(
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
                format!("cmake `{}` command was cancelled", spec.program),
            )
            .with_target(self.target.clone()));
        }
        if outcome.timed_out {
            return Err(AdapterError::new(
                "POLYORCH_TASK_TIMEOUT",
                format!("cmake `{}` command timed out", spec.program),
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

    fn configure(&self, ctx: &RunContext) -> Result<ProbeReport, AdapterError> {
        let preset = self.resolve_preset(ctx)?;
        self.write_query_file(&preset)?;
        let spec = self.configure_spec(ctx, &preset);
        let run = self.execute_native(&spec, ctx, CONFIGURE_CODE, &mut |_, _| {})?;
        if !run.success {
            return Err(AdapterError::new(
                CONFIGURE_CODE,
                format!(
                    "CMake configure failed for preset `{}`",
                    self.selector.preset
                ),
            )
            .with_detail(json!({
                "exit_code": run.exit_code,
                "stdout": run.stdout,
                "stderr": run.stderr,
            })));
        }
        let _ = polyorch_core::state_fs::write_file(
            &preset.workspace_root,
            &Self::env_marker_rel(&preset),
            Self::env_marker(ctx).as_bytes(),
        );
        self.probe_readonly(ctx)
    }

    fn require_configured(&self, ctx: &RunContext) -> Result<ResolvedPreset, AdapterError> {
        let preset = self.resolve_preset(ctx)?;
        if !Self::cache_exists(&preset) {
            return Err(AdapterError::new(
                NOT_CONFIGURED_CODE,
                format!(
                    "CMake target `{}` is not configured; run the configure action first",
                    self.target
                ),
            )
            .with_target(self.target.clone()));
        }
        Ok(preset)
    }

    fn env_marker_path(preset: &ResolvedPreset) -> PathBuf {
        preset.binary_dir_abs.join(".polyorch-configure-env.json")
    }

    fn env_marker_rel(preset: &ResolvedPreset) -> String {
        format!("{}/.polyorch-configure-env.json", preset.binary_dir_rel)
    }

    fn write_query_file(&self, preset: &ResolvedPreset) -> Result<(), AdapterError> {
        if let Some((parent, _)) = preset.query_rel.rsplit_once('/') {
            polyorch_core::state_fs::ensure_dir(&preset.workspace_root, parent).map_err(|e| {
                AdapterError::new(
                    CONFIGURE_CODE,
                    format!("failed to create CMake File API query directory: {e}"),
                )
            })?;
        }
        polyorch_core::state_fs::write_file(&preset.workspace_root, &preset.query_rel, b"").map_err(
            |e| {
                AdapterError::new(
                    CONFIGURE_CODE,
                    format!("failed to write CMake File API query: {e}"),
                )
            },
        )
    }

    fn env_marker(ctx: &RunContext) -> String {
        let mode = match ctx.mode {
            Mode::Default => "default",
            Mode::Locked => "locked",
            Mode::Frozen => "frozen",
        };
        serde_json::to_string(&json!({
            "env": ctx.env,
            "identity": ctx.context_identity,
            "platform": ctx.platform,
            "mode": mode,
        }))
        .unwrap_or_default()
    }

    fn configured_fingerprint_matches(&self, ctx: &RunContext, preset: &ResolvedPreset) -> bool {
        Self::cache_exists(preset)
            && fs::read_to_string(Self::env_marker_path(preset))
                .map(|text| text == Self::env_marker(ctx))
                .unwrap_or(false)
    }

    fn remove_owned_binary_dir(
        &self,
        ctx: &RunContext,
        preset: &ResolvedPreset,
    ) -> Result<(), AdapterError> {
        let _ = ctx;
        polyorch_core::state_fs::remove_dir_all(&preset.workspace_root, &preset.binary_dir_rel)
            .map_err(|error| {
                AdapterError::new(
                    CONFIGURE_CODE,
                    format!(
                        "failed to remove CMake build directory `{}`: {}",
                        preset.binary_dir_rel, error.diagnostic.message
                    ),
                )
            })
    }

    fn prepare_install_prefix(
        &self,
        ctx: &RunContext,
        field: &str,
        code: &str,
    ) -> Result<(String, PathBuf), AdapterError> {
        let workspace_root = absolute_workspace_root(&ctx.workspace_root);
        let rel = match field {
            "pack" => ctx.action_out_dir.as_deref(),
            _ => ctx.install_prefix.as_deref(),
        }
        .ok_or_else(|| {
            AdapterError::new(
                INSTALL_PREFIX_CODE,
                format!(
                    "CMake `{field}` action requires an explicit workspace-relative destination"
                ),
            )
            .with_target(self.target.clone())
        })?;
        let normalized = validate_workspace_rel(rel, "prefix")
            .map_err(|err| AdapterError::new(code, err.diagnostic.message))?;
        if normalized == "." {
            return Err(AdapterError::new(
                code,
                format!("CMake `{field}` destination must not be the workspace root"),
            ));
        }
        polyorch_core::state_fs::check_no_symlink(&workspace_root, &normalized)
            .map_err(|err| AdapterError::new(code, err.diagnostic.message))?;
        let absolute = resolve_workspace_rel(&workspace_root, &normalized, "prefix", code)?;
        Ok((normalized, absolute))
    }

    fn dir_is_nonempty(path: &Path) -> bool {
        fs::read_dir(path)
            .map(|mut entries| entries.next().is_some())
            .unwrap_or(false)
    }

    fn sdk_install_complete(
        workspace_root: &Path,
        staging_rel: &str,
    ) -> Result<bool, AdapterError> {
        let staging_abs = workspace_root.join(staging_rel);
        let staging_root = staging_abs.clone();
        let workspace_text = workspace_root.to_string_lossy().into_owned();
        let mut has_cmake_config = false;
        let mut has_header = false;
        let mut has_pkg_config = false;
        let mut has_license = false;
        let mut requires_library = false;
        let mut has_library = false;
        let mut stack = vec![staging_abs];
        while let Some(dir) = stack.pop() {
            let entries = match fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let ft = match entry.file_type() {
                    Ok(ft) => ft,
                    Err(_) => continue,
                };
                if ft.is_dir() {
                    stack.push(path);
                    continue;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                let rel = path
                    .strip_prefix(&staging_root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let metadata = fs::metadata(&path);
                let nonempty = metadata
                    .map(|m| m.is_file() && m.len() > 0)
                    .unwrap_or(false);
                if nonempty
                    && name.starts_with("lib")
                    && name != "LICENSE"
                    && (name.contains(".so") || name.ends_with(".a") || name.ends_with(".dylib"))
                {
                    has_library = true;
                }
                if rel.starts_with("share/licenses/") && nonempty {
                    has_license = true;
                }
                if name.ends_with("Config.cmake") || name.ends_with("-config.cmake") {
                    if let Ok(text) = fs::read_to_string(&path) {
                        if !text.trim().is_empty() && text.contains("add_library") {
                            has_cmake_config = true;
                        }
                    }
                }
                if (name.ends_with(".h") || name.ends_with(".hpp")) && nonempty {
                    has_header = true;
                }
                if name.ends_with(".pc") {
                    if let Ok(text) = fs::read_to_string(&path) {
                        let trimmed = text.trim();
                        if !trimmed.is_empty()
                            && !trimmed.contains(&workspace_text)
                            && !trimmed.contains(".polyorch")
                            && trimmed.contains("Name:")
                            && (trimmed.contains("Libs:") || trimmed.contains("Cflags:"))
                        {
                            let prefix_ok = trimmed
                                .lines()
                                .filter_map(|line| line.strip_prefix("prefix="))
                                .all(|value| {
                                    let value = value.trim();
                                    value.contains("${") || value.starts_with('.')
                                });
                            if prefix_ok {
                                has_pkg_config = true;
                                if trimmed
                                    .lines()
                                    .any(|line| line.starts_with("Libs:") && line.contains("-l"))
                                {
                                    requires_library = true;
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(has_cmake_config
            && has_header
            && has_pkg_config
            && has_license
            && (!requires_library || has_library))
    }

    fn discover_artifacts(
        &self,
        ctx: &RunContext,
        preset: &ResolvedPreset,
        dir: &Path,
    ) -> Vec<AdapterArtifact> {
        let mut artifacts = self.file_api_artifacts(ctx, preset);
        if artifacts.is_empty() {
            artifacts = scan_build_artifacts(
                &preset.workspace_root,
                dir,
                &preset.binary_dir_rel,
                &self.selector.preset,
            );
        }
        artifacts
    }

    fn file_api_artifacts(
        &self,
        _ctx: &RunContext,
        preset: &ResolvedPreset,
    ) -> Vec<AdapterArtifact> {
        let reply_dir = preset.binary_dir_abs.join(".cmake/api/v1/reply");
        let entries = match fs::read_dir(&reply_dir) {
            Ok(entries) => entries,
            Err(_) => return Vec::new(),
        };
        let mut codemodel_files = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("codemodel-v2-") && name.ends_with(".json") {
                codemodel_files.push(entry.path());
            }
        }
        codemodel_files.sort();
        let codemodel_path = match codemodel_files.pop() {
            Some(path) => path,
            None => return Vec::new(),
        };
        let codemodel: Value = match fs::read_to_string(&codemodel_path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
        {
            Some(value) => value,
            None => return Vec::new(),
        };
        let targets = codemodel
            .pointer("/configurations/0/targets")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut artifacts = Vec::new();
        for target in targets {
            let json_file = match target.get("jsonFile").and_then(Value::as_str) {
                Some(value) => value,
                None => continue,
            };
            let target_name = target
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("target")
                .to_string();
            let target_path = reply_dir.join(json_file);
            let target_json: Value = match fs::read_to_string(&target_path)
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
            {
                Some(value) => value,
                None => continue,
            };
            let entries = target_json
                .get("artifacts")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for artifact in entries {
                let raw_path = match artifact.get("path").and_then(Value::as_str) {
                    Some(value) => value,
                    None => continue,
                };
                let absolute = if Path::new(raw_path).is_absolute() {
                    PathBuf::from(raw_path)
                } else {
                    preset.binary_dir_abs.join(raw_path)
                };
                let relative = match workspace_relative_path(
                    &preset.workspace_root,
                    &absolute,
                    LOCATOR_CODE,
                ) {
                    Ok(value) => value,
                    Err(_) => continue,
                };
                let kind = if raw_path.ends_with(".so")
                    || raw_path.contains(".so.")
                    || raw_path.ends_with(".dylib")
                    || raw_path.ends_with(".dll")
                    || raw_path.ends_with(".a")
                    || raw_path.ends_with(".lib")
                {
                    "library"
                } else {
                    "binary"
                };
                let id = workspace_relative_path(&preset.binary_dir_abs, &absolute, LOCATOR_CODE)
                    .unwrap_or_else(|_| raw_path.to_string());
                let mut native = BTreeMap::new();
                native.insert("cmake_target".to_string(), target_name.clone());
                native.insert("cmake_preset".to_string(), self.selector.preset.clone());
                if let Ok(artifact) = AdapterArtifact::new(id, kind, relative) {
                    artifacts.push(AdapterArtifact {
                        locator: artifact.locator.with_native(native),
                        ..artifact
                    });
                }
            }
        }
        dedupe_artifacts(artifacts)
    }

    fn executable_path(&self, preset: &ResolvedPreset) -> Option<PathBuf> {
        let names: Vec<String> = match &self.selector.native_target {
            Some(target) => vec![target.clone()],
            None => vec![self.target.clone()],
        };
        for name in names {
            let candidate = preset.binary_dir_abs.join(&name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        None
    }

    fn outcome_from_native(
        &self,
        _ctx: &RunContext,
        verb: Verb,
        run: NativeRun,
        failure_code: &str,
        artifacts: Vec<AdapterArtifact>,
    ) -> RunOutcome {
        let mut diagnostics = Vec::new();
        if !run.success {
            diagnostics.push(
                crate::Diagnostic::error(
                    failure_code,
                    format!("native CMake `{}` failed", verb_name(verb)),
                )
                .with_target(self.target.clone())
                .with_detail(json!({
                    "exit_code": run.exit_code,
                    "stdout": run.stdout,
                    "stderr": run.stderr,
                })),
            );
        }
        let logs = combine_logs(&run.stdout, &run.stderr);
        RunOutcome {
            target: self.target.clone(),
            verb,
            success: run.success,
            exit_code: run.exit_code,
            stdout: run.stdout,
            stderr: run.stderr,
            logs,
            diagnostics,
            compiler_diagnostics: Vec::new(),
            artifacts,
            outputs: Vec::new(),
        }
    }
}

fn default_prerequisites(verbs: &[Verb]) -> BTreeMap<Verb, Vec<Verb>> {
    let mut out = BTreeMap::new();
    for verb in verbs {
        let deps: Vec<Verb> =
            polyorch_config::action_meta::adapter_default_prerequisites(ADAPTER_ID, verb.as_str())
                .iter()
                .filter_map(|dep| Verb::parse(dep))
                .collect();
        if !deps.is_empty() {
            out.insert(*verb, deps);
        }
    }
    out
}

impl CmakeAdapter {
    fn run_with_stream(
        &self,
        ctx: &RunContext,
        verb: Verb,
        on_chunk: &mut AdapterStreamCallback<'_>,
    ) -> Result<RunOutcome, AdapterError> {
        match verb {
            Verb::Configure => {
                let preset = self.resolve_preset(ctx)?;
                if self.configured_fingerprint_matches(ctx, &preset) {
                    return Ok(RunOutcome {
                        target: self.target.clone(),
                        verb,
                        success: true,
                        exit_code: Some(0),
                        stdout: String::new(),
                        stderr: String::new(),
                        logs: "CMake configure cache is up to date".into(),
                        diagnostics: Vec::new(),
                        compiler_diagnostics: Vec::new(),
                        artifacts: Vec::new(),
                        outputs: vec![preset.binary_dir_rel.clone()],
                    });
                }
                if fs::symlink_metadata(&preset.binary_dir_abs).is_ok() {
                    self.remove_owned_binary_dir(ctx, &preset)?;
                }
                self.write_query_file(&preset)?;
                let spec = self.configure_spec(ctx, &preset);
                let run = self.execute_native(&spec, ctx, CONFIGURE_CODE, on_chunk)?;
                if !run.success {
                    return Ok(self.outcome_from_native(
                        ctx,
                        verb,
                        run,
                        CONFIGURE_CODE,
                        Vec::new(),
                    ));
                }
                polyorch_core::state_fs::write_file(
                    &preset.workspace_root,
                    &Self::env_marker_rel(&preset),
                    Self::env_marker(ctx).as_bytes(),
                )
                .map_err(|error| {
                    AdapterError::new(
                        CONFIGURE_CODE,
                        format!(
                            "failed to record CMake configure environment: {}",
                            error.diagnostic.message
                        ),
                    )
                })?;
                let artifacts = self.discover_artifacts(ctx, &preset, &preset.binary_dir_abs);
                let mut outcome =
                    self.outcome_from_native(ctx, verb, run, CONFIGURE_CODE, artifacts);
                outcome.outputs = vec![preset.binary_dir_rel];
                Ok(outcome)
            }
            Verb::Build => {
                let preset = self.require_configured(ctx)?;
                let spec = self.build_spec(ctx, &preset);
                let run = self.execute_native(&spec, ctx, BUILD_CODE, on_chunk)?;
                let artifacts = if run.success {
                    self.discover_artifacts(ctx, &preset, &preset.binary_dir_abs)
                } else {
                    Vec::new()
                };
                let mut outcome = self.outcome_from_native(ctx, verb, run, BUILD_CODE, artifacts);
                outcome.outputs = outcome
                    .artifacts
                    .iter()
                    .map(|artifact| artifact.locator.path.clone())
                    .collect();
                Ok(outcome)
            }
            Verb::Test => {
                let preset = self.require_configured(ctx)?;
                let spec = self.test_spec(ctx, &preset);
                let run = self.execute_native(&spec, ctx, BUILD_CODE, on_chunk)?;
                Ok(self.outcome_from_native(ctx, verb, run, BUILD_CODE, Vec::new()))
            }
            Verb::Pack => {
                let preset = self.require_configured(ctx)?;
                let build_spec = self.build_spec(ctx, &preset);
                let build_run = self.execute_native(&build_spec, ctx, BUILD_CODE, on_chunk)?;
                if !build_run.success {
                    return Ok(self.outcome_from_native(
                        ctx,
                        verb,
                        build_run,
                        BUILD_CODE,
                        Vec::new(),
                    ));
                }
                let explicit_out = ctx.action_out_dir.is_some();
                let staging = match &ctx.action_out_dir {
                    Some(rel) => validate_workspace_rel(rel, "out_dir").map_err(|err| {
                        AdapterError::new(PACK_DEST_NONEMPTY_CODE, err.diagnostic.message)
                    })?,
                    None => Self::staging_rel(&preset),
                };
                if staging == "." {
                    return Err(AdapterError::new(
                        PACK_DEST_NONEMPTY_CODE,
                        "pack destination must not be the workspace root",
                    )
                    .with_target(self.target.clone()));
                }
                polyorch_core::state_fs::check_no_symlink(&preset.workspace_root, &staging)
                    .map_err(|err| {
                        AdapterError::new(PACK_DEST_NONEMPTY_CODE, err.diagnostic.message)
                            .with_target(self.target.clone())
                    })?;
                let staging_abs = preset.workspace_root.join(&staging);
                match fs::symlink_metadata(&staging_abs) {
                    Ok(meta) => {
                        if meta.file_type().is_symlink() || !meta.is_dir() {
                            return Err(AdapterError::new(
                                PACK_DEST_NONEMPTY_CODE,
                                format!("pack destination `{staging}` is not a regular directory"),
                            )
                            .with_target(self.target.clone()));
                        }
                        if Self::dir_is_nonempty(&staging_abs) {
                            if explicit_out {
                                return Err(AdapterError::new(
                                    PACK_DEST_NONEMPTY_CODE,
                                    format!(
                                        "pack destination `{staging}` already exists and is not empty"
                                    ),
                                )
                                .with_target(self.target.clone()));
                            }
                            polyorch_core::state_fs::remove_dir_all(
                                &preset.workspace_root,
                                &staging,
                            )
                            .map_err(|error| {
                                AdapterError::new(
                                    PACK_EMPTY_CODE,
                                    format!(
                                        "failed to clear staging directory `{staging}`: {}",
                                        error.diagnostic.message
                                    ),
                                )
                            })?;
                        } else {
                            polyorch_core::state_fs::remove_empty_dir(
                                &preset.workspace_root,
                                &staging,
                            )
                            .map_err(|error| {
                                AdapterError::new(
                                    PACK_EMPTY_CODE,
                                    format!(
                                        "failed to clear staging directory `{staging}`: {}",
                                        error.diagnostic.message
                                    ),
                                )
                            })?;
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => {
                        return Err(AdapterError::new(
                            PACK_EMPTY_CODE,
                            format!("cannot inspect pack destination `{staging}`: {error}"),
                        ));
                    }
                }
                let cleanup_pack = |staging: &str| {
                    let _ =
                        polyorch_core::state_fs::remove_dir_all(&preset.workspace_root, staging);
                };
                let spec = self.install_spec(ctx, &preset, &staging);
                let mut run = match self.execute_native(&spec, ctx, BUILD_CODE, on_chunk) {
                    Ok(run) => run,
                    Err(error) => {
                        cleanup_pack(&staging);
                        return Err(error);
                    }
                };
                run.stdout = format!("{}{}", build_run.stdout, run.stdout);
                run.stderr = format!("{}{}", build_run.stderr, run.stderr);
                if !run.success {
                    cleanup_pack(&staging);
                    return Ok(self.outcome_from_native(ctx, verb, run, BUILD_CODE, Vec::new()));
                }
                let artifacts = if staging_abs.is_dir() {
                    scan_build_artifacts(
                        &preset.workspace_root,
                        &staging_abs,
                        &staging,
                        &self.selector.preset,
                    )
                } else {
                    Vec::new()
                };
                let manifest_rel = format!("{}/install_manifest.txt", preset.binary_dir_rel);
                let manifest_nonempty =
                    fs::read_to_string(preset.binary_dir_abs.join("install_manifest.txt"))
                        .map(|text| !text.trim().is_empty())
                        .unwrap_or(false);
                if !staging_abs.is_dir() || !manifest_nonempty || artifacts.is_empty() {
                    cleanup_pack(&staging);
                    return Err(AdapterError::new(
                        PACK_EMPTY_CODE,
                        format!(
                            "CMake pack installed no files into `{staging}`; declare install() rules in the CMake project"
                        ),
                    )
                    .with_target(self.target.clone())
                    .with_detail(json!({
                        "staging": staging,
                        "install_manifest": manifest_rel,
                        "staging_exists": staging_abs.is_dir(),
                        "manifest_nonempty": manifest_nonempty,
                        "artifact_count": artifacts.len(),
                    })));
                }
                let sdk_complete =
                    match Self::sdk_install_complete(&preset.workspace_root, &staging) {
                        Ok(value) => value,
                        Err(error) => {
                            cleanup_pack(&staging);
                            return Err(error);
                        }
                    };
                if !sdk_complete {
                    cleanup_pack(&staging);
                    return Err(AdapterError::new(
                        PACK_SDK_INCOMPLETE_CODE,
                        format!(
                            "CMake SDK `{staging}` is incomplete: header install, install(EXPORT) package Config, and relocatable pkg-config metadata are required"
                        ),
                    )
                    .with_target(self.target.clone())
                    .with_detail(json!({"staging": staging, "missing": "sdk_metadata"})));
                }
                let mut outcome = self.outcome_from_native(ctx, verb, run, BUILD_CODE, artifacts);
                outcome.outputs.push(staging);
                Ok(outcome)
            }
            Verb::Clean => {
                let preset = self.resolve_preset(ctx)?;
                if fs::symlink_metadata(&preset.binary_dir_abs).is_err() {
                    return Ok(RunOutcome {
                        target: self.target.clone(),
                        verb,
                        success: true,
                        exit_code: Some(0),
                        stdout: String::new(),
                        stderr: String::new(),
                        logs: "build directory is not configured; clean is a no-op".into(),
                        diagnostics: Vec::new(),
                        compiler_diagnostics: Vec::new(),
                        artifacts: Vec::new(),
                        outputs: Vec::new(),
                    });
                }
                self.remove_owned_binary_dir(ctx, &preset)?;
                Ok(RunOutcome {
                    target: self.target.clone(),
                    verb,
                    success: true,
                    exit_code: Some(0),
                    stdout: String::new(),
                    stderr: String::new(),
                    logs: format!("removed CMake build directory `{}`", preset.binary_dir_rel),
                    diagnostics: Vec::new(),
                    compiler_diagnostics: Vec::new(),
                    artifacts: Vec::new(),
                    outputs: vec![preset.binary_dir_rel],
                })
            }
            Verb::Run => {
                let preset = self.require_configured(ctx)?;
                let executable = self
                    .executable_path(&preset)
                    .or_else(|| {
                        self.file_api_artifacts(ctx, &preset)
                            .into_iter()
                            .filter(|artifact| artifact.kind == "binary")
                            .find_map(|artifact| {
                                let candidate = preset.workspace_root.join(&artifact.locator.path);
                                if candidate.is_file() {
                                    Some(candidate)
                                } else {
                                    None
                                }
                            })
                    })
                    .ok_or_else(|| {
                        AdapterError::new(
                            CAPABILITY_CODE,
                            format!(
                                "no built executable found for CMake target `{}`",
                                self.target
                            ),
                        )
                    })?;
                let relative =
                    workspace_relative_path(&preset.workspace_root, &executable, LOCATOR_CODE)?;
                let spec = CommandSpec {
                    program: relative,
                    args: ctx.args.clone(),
                    cwd: ".".into(),
                    env_keys: mode_env_keys(&command_env(ctx)),
                    env: Default::default(),
                };
                let run = self.execute_native(&spec, ctx, CAPABILITY_CODE, on_chunk)?;
                Ok(self.outcome_from_native(ctx, verb, run, CAPABILITY_CODE, Vec::new()))
            }
            Verb::Install => {
                let preset = self.require_configured(ctx)?;
                let (prefix_rel, prefix_abs) =
                    self.prepare_install_prefix(ctx, "install", INSTALL_PREFIX_CODE)?;
                let staging_rel = match &ctx.pack_output {
                    Some(rel) => validate_workspace_rel(rel, "pack output").map_err(|err| {
                        AdapterError::new(PACK_EMPTY_CODE, err.diagnostic.message)
                            .with_target(self.target.clone())
                    })?,
                    None => Self::staging_rel(&preset),
                };
                if staging_rel == "." {
                    return Err(AdapterError::new(
                        PACK_EMPTY_CODE,
                        "pack output must not be the workspace root",
                    )
                    .with_target(self.target.clone()));
                }
                polyorch_core::state_fs::check_no_symlink(&preset.workspace_root, &staging_rel)
                    .map_err(|error| {
                        AdapterError::new(PACK_EMPTY_CODE, error.diagnostic.message)
                            .with_target(self.target.clone())
                    })?;
                let staging_abs = preset.workspace_root.join(&staging_rel);
                match fs::symlink_metadata(&staging_abs) {
                    Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {}
                    _ => {
                        return Err(AdapterError::new(
                            PACK_EMPTY_CODE,
                            format!(
                                "CMake pack artifact `{staging_rel}` is missing; run the pack prerequisite first"
                            ),
                        )
                        .with_target(self.target.clone()));
                    }
                }
                let owner = polyorch_core::install::InstallOwner {
                    target: self.target.clone(),
                    action: "install".into(),
                };
                let outcome = polyorch_core::install::apply_install_transaction(
                    &preset.workspace_root,
                    &staging_rel,
                    &prefix_rel,
                    &owner,
                    ctx.install_replace,
                    false,
                )
                .map_err(|error| {
                    AdapterError::new(INSTALL_PREFIX_CODE, error.diagnostic.message)
                        .with_target(self.target.clone())
                })?;
                let replaced = match outcome {
                    polyorch_core::install::InstallApplyOutcome::Applied(report) => report.replaced,
                    polyorch_core::install::InstallApplyOutcome::NotDirectory(_) => {
                        return Err(AdapterError::new(
                            INSTALL_DEST_NONEMPTY_CODE,
                            format!(
                                "install destination `{prefix_rel}` is not a regular directory"
                            ),
                        )
                        .with_target(self.target.clone()));
                    }
                    polyorch_core::install::InstallApplyOutcome::ReplaceRequired(report) => {
                        return Err(AdapterError::new(
                            INSTALL_REPLACE_REQUIRED_CODE,
                            report.replace_required_diagnostic().message,
                        )
                        .with_help(polyorch_core::install::INSTALL_REPLACE_REQUIRED_HELP)
                        .with_detail(report.diagnostic_detail())
                        .with_target(self.target.clone()));
                    }
                };
                let artifacts = scan_build_artifacts(
                    &preset.workspace_root,
                    &prefix_abs,
                    &prefix_rel,
                    &self.selector.preset,
                );
                let action = if replaced { "replaced" } else { "installed" };
                Ok(RunOutcome {
                    target: self.target.clone(),
                    verb,
                    success: true,
                    exit_code: Some(0),
                    stdout: String::new(),
                    stderr: String::new(),
                    logs: format!(
                        "{action} packed CMake SDK from `{staging_rel}` to `{prefix_rel}`"
                    ),
                    diagnostics: Vec::new(),
                    compiler_diagnostics: Vec::new(),
                    artifacts,
                    outputs: vec![prefix_rel],
                })
            }
            Verb::Deploy => Err(AdapterError::new(
                CAPABILITY_CODE,
                "adapter `cmake` does not support verb `deploy`",
            )
            .with_target(self.target.clone())),
        }
    }
}

impl BuildAdapter for CmakeAdapter {
    fn adapter(&self) -> &str {
        ADAPTER_ID
    }

    fn target(&self) -> &str {
        &self.target
    }

    fn capability(&self) -> CapabilityCard {
        CapabilityCard {
            face: Face::Adapter,
            verbs: vec![
                Verb::Configure,
                Verb::Build,
                Verb::Test,
                Verb::Pack,
                Verb::Clean,
                Verb::Run,
                Verb::Install,
            ],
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
            network_required: false,
            protocol_contract: BUILTIN_CONTRACT.into(),
            owns_dependencies: false,
            prerequisites: default_prerequisites(&[
                Verb::Configure,
                Verb::Build,
                Verb::Test,
                Verb::Pack,
                Verb::Clean,
                Verb::Run,
                Verb::Install,
            ]),
        }
    }

    fn probe_readonly(&self, ctx: &RunContext) -> Result<ProbeReport, AdapterError> {
        let preset = self.resolve_preset(ctx)?;
        let artifacts = self.file_api_artifacts(ctx, &preset);
        let file_api_reply = !artifacts.is_empty();
        let native_identity = json!({
            "adapter": ADAPTER_ID,
            "manifest": self.manifest,
            "preset": self.selector.preset,
            "source_dir": preset.source_rel,
            "binary_dir": preset.binary_dir_rel,
            "cache_variables": preset.cache_variables,
            "file_api_reply": file_api_reply,
        });
        Ok(ProbeReport {
            target: self.target.clone(),
            adapter: ADAPTER_ID.into(),
            manifest: self.manifest.clone(),
            requires_configure: false,
            selector: json!({
                "preset": self.selector.preset,
                "native_target": self.selector.native_target,
            }),
            native_identity: Some(native_identity),
            default_members: Vec::new(),
            artifacts,
            diagnostics: Vec::new(),
            file_api_query: Some(preset.query_rel),
        })
    }

    fn probe_configure(&self, ctx: &RunContext) -> Result<ProbeReport, AdapterError> {
        self.configure(ctx)
    }

    fn graph(&self, ctx: &RunContext) -> Result<AdapterGraph, AdapterError> {
        let probe = self.probe_readonly(ctx)?;
        Ok(AdapterGraph {
            target: self.target.clone(),
            nodes: vec![GraphNode {
                id: self.target.clone(),
                name: self
                    .selector
                    .native_target
                    .clone()
                    .unwrap_or_else(|| self.selector.preset.clone()),
                kind: "cmake".into(),
                verbs: self.capability().verbs,
            }],
            artifacts: probe.artifacts,
            requires_configure: probe.requires_configure,
        })
    }

    fn plan(&self, ctx: &RunContext, verb: Verb) -> Result<AdapterPlan, AdapterError> {
        let preset = self.resolve_preset(ctx)?;
        let configured = Self::cache_exists(&preset);
        let mut commands = Vec::new();
        let mut notes = Vec::new();
        let mut outputs = Vec::new();
        let mut requires_configure = false;
        match verb {
            Verb::Configure => {
                commands.push(self.configure_spec(ctx, &preset));
                outputs.push(preset.binary_dir_rel.clone());
            }
            Verb::Build => {
                if !configured {
                    requires_configure = true;
                    notes.push("configure prerequisite is required before build".to_string());
                }
                commands.push(self.build_spec(ctx, &preset));
            }
            Verb::Test => {
                if !configured {
                    requires_configure = true;
                    notes.push("configure prerequisite is required before test".to_string());
                }
                commands.push(self.test_spec(ctx, &preset));
            }
            Verb::Pack => {
                let staging = ctx
                    .action_out_dir
                    .clone()
                    .unwrap_or_else(|| Self::staging_rel(&preset));
                if !configured {
                    requires_configure = true;
                }
                commands.push(self.build_spec(ctx, &preset));
                commands.push(self.install_spec(ctx, &preset, &staging));
                outputs.push(staging);
            }
            Verb::Clean => {
                if configured {
                    notes.push("clean removes the adapter-owned CMake build directory".to_string());
                    outputs.push(preset.binary_dir_rel.clone());
                } else {
                    notes.push("build directory is not configured; clean is a no-op".to_string());
                }
            }
            Verb::Run => {
                if !configured {
                    requires_configure = true;
                }
                if let Some(executable) = self.executable_path(&preset) {
                    if let Ok(relative) =
                        workspace_relative_path(&preset.workspace_root, &executable, LOCATOR_CODE)
                    {
                        commands.push(CommandSpec {
                            program: relative,
                            args: ctx.args.clone(),
                            cwd: ".".into(),
                            env_keys: mode_env_keys(&command_env(ctx)),
                            env: Default::default(),
                        });
                    }
                }
            }
            Verb::Install => {
                let prefix = ctx
                    .install_prefix
                    .clone()
                    .unwrap_or_else(|| "<install-prefix>".to_string());
                let pack_output = ctx
                    .pack_output
                    .clone()
                    .unwrap_or_else(|| Self::staging_rel(&preset));
                if !configured {
                    requires_configure = true;
                }
                notes.push(format!(
                    "installs packed CMake SDK from `{pack_output}` to `{prefix}`"
                ));
                outputs.push(prefix);
            }
            Verb::Deploy => {
                return Err(AdapterError::new(
                    CAPABILITY_CODE,
                    "adapter `cmake` does not support verb `deploy`",
                )
                .with_target(self.target.clone()))
            }
        }
        Ok(AdapterPlan {
            target: self.target.clone(),
            verb,
            commands,
            default_members: Vec::new(),
            notes,
            outputs,
            requires_configure,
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

    fn artifacts(&self, ctx: &RunContext) -> Result<Vec<AdapterArtifact>, AdapterError> {
        let preset = self.resolve_preset(ctx)?;
        if !preset.binary_dir_abs.is_dir() {
            return Ok(Vec::new());
        }
        Ok(self.discover_artifacts(ctx, &preset, &preset.binary_dir_abs))
    }
}

struct ResolvedPreset {
    workspace_root: PathBuf,
    source_rel: String,
    binary_dir_abs: PathBuf,
    binary_dir_rel: String,
    query_rel: String,
    cache_variables: Value,
}

struct NativeRun {
    success: bool,
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn validate_native_name(name: &str, field: &str) -> Result<(), AdapterError> {
    if name.is_empty()
        || name.starts_with('-')
        || name.chars().any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(AdapterError::new(
            SELECTOR_CODE,
            format!("invalid CMake selector `{field}` value `{name}`"),
        ));
    }
    Ok(())
}

fn expand_preset_macros(
    input: &str,
    source_dir: &Path,
    preset_name: &str,
    env: &BTreeMap<String, String>,
) -> Result<String, AdapterError> {
    let source = source_dir.to_string_lossy().into_owned();
    let parent = source_dir
        .parent()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut out = String::new();
    let mut rest = input;
    while let Some(index) = rest.find('$') {
        out.push_str(&rest[..index]);
        let tail = &rest[index..];
        if let Some(stripped) = tail.strip_prefix("${sourceDir}") {
            out.push_str(&source);
            rest = stripped;
        } else if let Some(stripped) = tail.strip_prefix("${sourceParentDir}") {
            out.push_str(&parent);
            rest = stripped;
        } else if let Some(stripped) = tail.strip_prefix("${presetName}") {
            out.push_str(preset_name);
            rest = stripped;
        } else if let Some(stripped) = tail.strip_prefix("${dollar}") {
            out.push('$');
            rest = stripped;
        } else if let Some(stripped) = tail.strip_prefix("$env{") {
            let end = stripped.find('}').ok_or_else(|| {
                AdapterError::new(
                    BINARY_DIR_CODE,
                    "unterminated $env macro in CMake preset binaryDir",
                )
            })?;
            let name = &stripped[..end];
            let value = env.get(name).ok_or_else(|| {
                AdapterError::new(
                    BINARY_DIR_CODE,
                    format!("unresolved $env{{{name}}} macro in CMake preset binaryDir"),
                )
            })?;
            out.push_str(value);
            rest = &stripped[end + 1..];
        } else {
            return Err(AdapterError::new(
                BINARY_DIR_CODE,
                format!("unsupported macro in CMake preset binaryDir `{input}`"),
            ));
        }
    }
    out.push_str(rest);
    Ok(out)
}

fn validate_binary_dir(
    binary_dir: &Path,
    source_dir: &Path,
    allowed_root: &Path,
    manifest: &str,
) -> Result<(), AdapterError> {
    if binary_dir == source_dir
        || binary_dir.starts_with(source_dir)
        || source_dir.starts_with(binary_dir)
    {
        return Err(AdapterError::new(
            BINARY_DIR_CODE,
            format!("CMake preset in `{manifest}` sets binaryDir inside the source directory"),
        )
        .with_detail(json!({
            "reason": "inside_source",
            "binary_dir": workspace_display(binary_dir),
            "source_dir": workspace_display(source_dir),
        })));
    }
    if binary_dir == allowed_root || !binary_dir.starts_with(allowed_root) {
        return Err(AdapterError::new(
            BINARY_DIR_CODE,
            format!(
                "CMake preset in `{manifest}` sets binaryDir outside the managed `.polyorch/build` root"
            ),
        )
        .with_detail(json!({
            "reason": "outside_build_root",
            "binary_dir": workspace_display(binary_dir),
            "allowed_root": workspace_display(allowed_root),
        })));
    }
    Ok(())
}

fn workspace_display(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn scan_build_artifacts(
    workspace_root: &Path,
    dir: &Path,
    binary_rel: &str,
    preset: &str,
) -> Vec<AdapterArtifact> {
    let mut artifacts = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((current, depth)) = stack.pop() {
        let entries = match fs::read_dir(&current) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let file_type = match entry.file_type() {
                Ok(value) => value,
                Err(_) => continue,
            };
            if file_type.is_dir() {
                if depth < 2
                    && !matches!(
                        name.as_str(),
                        "CMakeFiles" | ".cmake" | "install" | "_deps" | "Testing"
                    )
                {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if is_cmake_metadata(&name) {
                continue;
            }
            let relative = match workspace_relative_path(workspace_root, &path, LOCATOR_CODE) {
                Ok(value) => value,
                Err(_) => continue,
            };
            let local_id = path
                .strip_prefix(dir)
                .map(|rel| rel.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| name.clone());
            let mut native = BTreeMap::new();
            native.insert("cmake_binary_dir".to_string(), binary_rel.to_string());
            native.insert("cmake_preset".to_string(), preset.to_string());
            if let Ok(artifact) =
                AdapterArtifact::new(local_id, artifact_kind(&name, &path), relative)
            {
                artifacts.push(AdapterArtifact {
                    locator: artifact.locator.with_native(native),
                    ..artifact
                });
            }
        }
    }
    artifacts.sort_by(|left, right| left.locator.path.cmp(&right.locator.path));
    dedupe_artifacts(artifacts)
}

fn is_cmake_metadata(name: &str) -> bool {
    matches!(
        name,
        "CMakeCache.txt"
            | "Makefile"
            | "cmake_install.cmake"
            | "CTestTestfile.cmake"
            | "compile_commands.json"
            | "build.ninja"
            | "rules.ninja"
    ) || name.starts_with(".ninja")
}

fn artifact_kind(name: &str, path: &Path) -> &'static str {
    if name.ends_with(".so")
        || name.contains(".so.")
        || name.ends_with(".dylib")
        || name.ends_with(".dll")
        || name.ends_with(".a")
        || name.ends_with(".lib")
    {
        return "library";
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = fs::metadata(path) {
            if metadata.permissions().mode() & 0o111 != 0 {
                return "binary";
            }
        }
    }
    "file"
}

fn dedupe_artifacts(artifacts: Vec<AdapterArtifact>) -> Vec<AdapterArtifact> {
    let mut seen = BTreeMap::new();
    for artifact in artifacts {
        seen.entry(artifact.locator.path.clone())
            .or_insert(artifact);
    }
    seen.into_values().collect()
}

fn combine_logs(stdout: &str, stderr: &str) -> String {
    if stdout.is_empty() {
        return stderr.to_string();
    }
    if stderr.is_empty() {
        return stdout.to_string();
    }
    format!("{stdout}\n{stderr}")
}

fn verb_name(verb: Verb) -> &'static str {
    verb.as_str()
}
