//! Process adapter: per-verb command manifests reusing the task schema subset.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    absolute_workspace_root, command_env, redact_secrets, resolve_program, resolve_workspace_rel,
    validate_workspace_rel, AdapterArtifact, AdapterError, AdapterGraph, AdapterPlan,
    AdapterStreamCallback, BuildAdapter, CapabilityCard, CommandSpec, ContributionKind, Diagnostic,
    Face, GraphNode, ProbeReport, RunContext, RunOutcome, Verb, BUILTIN_CONTRACT,
};

const ADAPTER_ID: &str = "process";
const PARSE_CODE: &str = "POLYORCH_CONFIG_INVALID_SYNTAX";
const VALUE_CODE: &str = "POLYORCH_CONFIG_INVALID_VALUE";
const PATH_CODE: &str = "POLYORCH_CONFIG_INVALID_PATH";
const EXEC_CODE: &str = "POLYORCH_ADAPTER_PROCESS_EXEC_FAILED";
const CAPABILITY_CODE: &str = "POLYORCH_ADAPTER_CAPABILITY_UNAVAILABLE";
const LOCATOR_CODE: &str = "POLYORCH_ADAPTER_ARTIFACT_LOCATOR_INVALID";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ProcessArtifact {
    pub id: String,
    pub path: String,
    #[serde(default)]
    pub kind: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ProcessArtifactSpec {
    Path(String),
    Detailed(ProcessArtifact),
}

impl ProcessArtifactSpec {
    pub fn resolve(&self) -> ProcessArtifact {
        match self {
            ProcessArtifactSpec::Path(path) => ProcessArtifact {
                id: Path::new(path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.clone()),
                path: path.clone(),
                kind: None,
            },
            ProcessArtifactSpec::Detailed(artifact) => artifact.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ProcessVerb {
    pub command: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub pass_env: Vec<String>,
    #[serde(default)]
    pub secrets: Vec<String>,
    #[serde(default)]
    pub inputs: Vec<String>,
    #[serde(default)]
    pub outputs: Vec<String>,
    #[serde(default)]
    pub artifacts: Vec<ProcessArtifactSpec>,
    #[serde(default)]
    pub cwd: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ProcessManifest {
    #[serde(default)]
    pub build: Option<ProcessVerb>,
    #[serde(default)]
    pub test: Option<ProcessVerb>,
    #[serde(default)]
    pub pack: Option<ProcessVerb>,
    #[serde(default)]
    pub clean: Option<ProcessVerb>,
    #[serde(default)]
    pub configure: Option<ProcessVerb>,
    #[serde(default)]
    pub run: Option<ProcessVerb>,
    #[serde(default)]
    pub install: Option<ProcessVerb>,
    #[serde(default)]
    pub deploy: Option<ProcessVerb>,
}

impl ProcessManifest {
    pub fn parse(text: &str) -> Result<Self, AdapterError> {
        let manifest: Self = toml::from_str(text).map_err(|error| {
            AdapterError::new(PARSE_CODE, format!("invalid process manifest: {error}"))
        })?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn load(path: &Path) -> Result<Self, AdapterError> {
        let text = fs::read_to_string(path).map_err(|error| {
            AdapterError::new(
                PATH_CODE,
                format!("cannot read process manifest `{}`: {error}", path.display()),
            )
        })?;
        Self::parse(&text)
    }

    pub fn validate(&self) -> Result<(), AdapterError> {
        const ALL: [Verb; 8] = [
            Verb::Configure,
            Verb::Build,
            Verb::Test,
            Verb::Pack,
            Verb::Clean,
            Verb::Run,
            Verb::Install,
            Verb::Deploy,
        ];
        if ALL.iter().all(|verb| self.verb(*verb).is_none()) {
            return Err(AdapterError::new(
                VALUE_CODE,
                "process manifest must declare at least one verb table",
            ));
        }
        for verb in ALL {
            if let Some(spec) = self.verb(verb) {
                validate_verb(spec, verb)?;
            }
        }
        Ok(())
    }

    pub fn verb(&self, verb: Verb) -> Option<&ProcessVerb> {
        match verb {
            Verb::Configure => self.configure.as_ref(),
            Verb::Build => self.build.as_ref(),
            Verb::Test => self.test.as_ref(),
            Verb::Pack => self.pack.as_ref(),
            Verb::Clean => self.clean.as_ref(),
            Verb::Run => self.run.as_ref(),
            Verb::Install => self.install.as_ref(),
            Verb::Deploy => self.deploy.as_ref(),
        }
    }

    pub fn verbs(&self) -> Vec<Verb> {
        [
            Verb::Configure,
            Verb::Build,
            Verb::Test,
            Verb::Pack,
            Verb::Clean,
            Verb::Run,
            Verb::Install,
            Verb::Deploy,
        ]
        .into_iter()
        .filter(|verb| self.verb(*verb).is_some())
        .collect()
    }
}

#[derive(Debug, Clone)]
pub struct ProcessAdapter {
    target: String,
    manifest: String,
    declared_verbs: Vec<Verb>,
}

impl ProcessAdapter {
    pub fn new(
        target: impl Into<String>,
        manifest: impl Into<String>,
    ) -> Result<Self, AdapterError> {
        let manifest = validate_workspace_rel(&manifest.into(), "manifest")
            .map_err(|error| AdapterError::new(PATH_CODE, error.diagnostic.message))?;
        Ok(Self {
            target: target.into(),
            manifest,
            declared_verbs: Vec::new(),
        })
    }

    pub fn with_manifest_verbs(mut self, verbs: Vec<Verb>) -> Self {
        self.declared_verbs = verbs;
        self
    }

    fn load_manifest(&self, ctx: &RunContext) -> Result<ProcessManifest, AdapterError> {
        let workspace_root = absolute_workspace_root(&ctx.workspace_root);
        let path = resolve_workspace_rel(&workspace_root, &self.manifest, "manifest", PATH_CODE)?;
        ProcessManifest::load(&path)
    }

    fn run_with_stream(
        &self,
        ctx: &RunContext,
        verb: Verb,
        on_chunk: &mut AdapterStreamCallback<'_>,
    ) -> Result<RunOutcome, AdapterError> {
        let manifest = self.load_manifest(ctx)?;
        let spec = manifest.verb(verb).ok_or_else(|| {
            AdapterError::new(
                CAPABILITY_CODE,
                format!(
                    "process manifest `{}` has no `{}` verb",
                    self.manifest,
                    verb_name(verb)
                ),
            )
        })?;
        let (resolved, env) = self.resolve_for_verb(ctx, &manifest, verb, true)?;
        let workspace_root = absolute_workspace_root(&ctx.workspace_root);
        let cwd = resolve_workspace_rel(&workspace_root, &resolved.cwd, "cwd", PATH_CODE)?;
        let program =
            resolved.command.first().cloned().ok_or_else(|| {
                AdapterError::new(VALUE_CODE, "process command must not be empty")
            })?;
        let program = resolve_program(&program, &env, &cwd, EXEC_CODE)?;
        let mut args = resolved.command[1..].to_vec();
        if verb == Verb::Run {
            args.extend(ctx.args.clone());
        }
        let outcome = crate::run_streaming_command(&program, &args, &cwd, &env, ctx, on_chunk)
            .map_err(|error| {
                AdapterError::new(
                    EXEC_CODE,
                    format!(
                        "failed to execute process command `{}`: {}",
                        program.display(),
                        error.diagnostic.message
                    ),
                )
            })?;
        if outcome.cancelled {
            return Err(AdapterError::new(
                "POLYORCH_TASK_CANCELLED",
                format!("process `{}` command was cancelled", verb_name(verb)),
            )
            .with_target(self.target.clone()));
        }
        if outcome.timed_out {
            return Err(AdapterError::new(
                "POLYORCH_TASK_TIMEOUT",
                format!("process `{}` command timed out", verb_name(verb)),
            )
            .with_target(self.target.clone()));
        }
        let exit_code = outcome.exit_code;
        let success = outcome.success();
        let secret_values = secret_map(spec, ctx);
        let stdout = redact_secrets(&String::from_utf8_lossy(&outcome.stdout), &secret_values);
        let stderr = redact_secrets(&String::from_utf8_lossy(&outcome.stderr), &secret_values);
        let mut logs = stdout.clone();
        if !stderr.is_empty() {
            if !logs.is_empty() {
                logs.push('\n');
            }
            logs.push_str(&stderr);
        }
        let mut diagnostics = Vec::new();
        if !success {
            diagnostics.push(
                Diagnostic::error(
                    EXEC_CODE,
                    format!("process `{}` command failed", verb_name(verb)),
                )
                .with_target(self.target.clone())
                .with_detail(json!({
                    "exit_code": exit_code,
                    "logs": logs,
                })),
            );
        }
        Ok(RunOutcome {
            target: self.target.clone(),
            verb,
            success,
            exit_code,
            stdout,
            stderr,
            logs,
            diagnostics,
            compiler_diagnostics: Vec::new(),
            artifacts: resolved.artifacts,
            outputs: resolved.outputs,
        })
    }

    fn resolve_for_verb(
        &self,
        ctx: &RunContext,
        manifest: &ProcessManifest,
        verb: Verb,
        require_values: bool,
    ) -> Result<(ResolvedVerb, BTreeMap<String, String>), AdapterError> {
        let spec = manifest.verb(verb).ok_or_else(|| {
            AdapterError::new(
                CAPABILITY_CODE,
                format!(
                    "process manifest `{}` has no `{}` verb",
                    self.manifest,
                    verb_name(verb)
                ),
            )
        })?;
        let env = resolve_verb_env(spec, ctx, require_values)?;
        let cwd = match &spec.cwd {
            Some(cwd) => validate_workspace_rel(cwd, "cwd")
                .map_err(|error| AdapterError::new(PATH_CODE, error.diagnostic.message))?,
            None => ".".to_string(),
        };
        let outputs: Vec<String> = spec
            .outputs
            .iter()
            .map(|output| {
                validate_workspace_rel(output, "outputs")
                    .map_err(|error| AdapterError::new(PATH_CODE, error.diagnostic.message))
            })
            .collect::<Result<_, _>>()?;
        let mut artifacts = Vec::new();
        for artifact_spec in &spec.artifacts {
            let artifact = artifact_spec.resolve();
            let mut built = AdapterArtifact::new(
                artifact.id,
                artifact.kind.unwrap_or_else(|| "file".to_string()),
                artifact.path,
            )?;
            let mut native = BTreeMap::new();
            native.insert("process_verb".to_string(), verb_name(verb).to_string());
            built.locator.native = Some(native);
            artifacts.push(built);
        }
        let env_keys: BTreeSet<String> = env.keys().cloned().collect();
        Ok((
            ResolvedVerb {
                command: spec.command.clone(),
                cwd,
                outputs,
                artifacts,
                env_keys: env_keys.into_iter().collect(),
            },
            env,
        ))
    }
}

impl BuildAdapter for ProcessAdapter {
    fn adapter(&self) -> &str {
        ADAPTER_ID
    }

    fn target(&self) -> &str {
        &self.target
    }

    fn capability(&self) -> CapabilityCard {
        let mut prerequisites = BTreeMap::new();
        for verb in &self.declared_verbs {
            let deps: Vec<Verb> = polyorch_config::action_meta::adapter_default_prerequisites(
                ADAPTER_ID,
                verb.as_str(),
            )
            .iter()
            .filter_map(|dep| Verb::parse(dep))
            .filter(|dep| self.declared_verbs.contains(dep))
            .collect();
            if !deps.is_empty() {
                prerequisites.insert(*verb, deps);
            }
        }
        CapabilityCard {
            face: Face::Adapter,
            verbs: self.declared_verbs.clone(),
            readonly_probe: true,
            probe_requires_configure: false,
            supports_job_hint: false,
            supports_cancel: false,
            supports_events: false,
            contribution_kinds: vec![ContributionKind::EnvDelta],
            declares_outputs: true,
            network_required: false,
            protocol_contract: BUILTIN_CONTRACT.into(),
            owns_dependencies: false,
            prerequisites,
        }
    }

    fn probe_readonly(&self, ctx: &RunContext) -> Result<ProbeReport, AdapterError> {
        let manifest = self.load_manifest(ctx)?;
        let verbs = manifest.verbs();
        let native_identity = json!({
            "adapter": ADAPTER_ID,
            "manifest": self.manifest,
            "verbs": verbs.iter().map(|verb| verb_name(*verb)).collect::<Vec<_>>(),
        });
        Ok(ProbeReport {
            target: self.target.clone(),
            adapter: ADAPTER_ID.into(),
            manifest: self.manifest.clone(),
            requires_configure: false,
            selector: json!({
                "verbs": verbs.iter().map(|verb| verb_name(*verb)).collect::<Vec<_>>(),
            }),
            native_identity: Some(native_identity),
            default_members: Vec::new(),
            artifacts: Vec::new(),
            diagnostics: Vec::new(),
            file_api_query: None,
        })
    }

    fn probe_configure(&self, ctx: &RunContext) -> Result<ProbeReport, AdapterError> {
        self.probe_readonly(ctx)
    }

    fn graph(&self, ctx: &RunContext) -> Result<AdapterGraph, AdapterError> {
        let manifest = self.load_manifest(ctx)?;
        let verbs = manifest.verbs();
        Ok(AdapterGraph {
            target: self.target.clone(),
            nodes: vec![GraphNode {
                id: self.target.clone(),
                name: self.target.clone(),
                kind: "process".into(),
                verbs,
            }],
            artifacts: Vec::new(),
            requires_configure: false,
        })
    }

    fn plan(&self, ctx: &RunContext, verb: Verb) -> Result<AdapterPlan, AdapterError> {
        let manifest = self.load_manifest(ctx)?;
        let (resolved, _env) = self.resolve_for_verb(ctx, &manifest, verb, false)?;
        let program =
            resolved.command.first().cloned().ok_or_else(|| {
                AdapterError::new(VALUE_CODE, "process command must not be empty")
            })?;
        let args = resolved.command[1..].to_vec();
        Ok(AdapterPlan {
            target: self.target.clone(),
            verb,
            commands: vec![CommandSpec {
                program,
                args,
                cwd: resolved.cwd,
                env_keys: resolved.env_keys,
                env: Default::default(),
            }],
            default_members: Vec::new(),
            notes: Vec::new(),
            outputs: resolved.outputs,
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

    fn artifacts(&self, ctx: &RunContext) -> Result<Vec<AdapterArtifact>, AdapterError> {
        let manifest = self.load_manifest(ctx)?;
        let mut artifacts = Vec::new();
        for verb in manifest.verbs() {
            if let Some(spec) = manifest.verb(verb) {
                for artifact_spec in &spec.artifacts {
                    let artifact = artifact_spec.resolve();
                    let mut built = AdapterArtifact::new(
                        artifact.id,
                        artifact.kind.unwrap_or_else(|| "file".to_string()),
                        artifact.path,
                    )?;
                    let mut native = BTreeMap::new();
                    native.insert("process_verb".to_string(), verb_name(verb).to_string());
                    built.locator.native = Some(native);
                    artifacts.push(built);
                }
            }
        }
        Ok(artifacts)
    }
}

struct ResolvedVerb {
    command: Vec<String>,
    cwd: String,
    outputs: Vec<String>,
    artifacts: Vec<AdapterArtifact>,
    env_keys: Vec<String>,
}

fn validate_verb(spec: &ProcessVerb, verb: Verb) -> Result<(), AdapterError> {
    if spec.command.is_empty() {
        return Err(AdapterError::new(
            VALUE_CODE,
            format!("process `{}` command must not be empty", verb_name(verb)),
        ));
    }
    if spec
        .command
        .iter()
        .any(|part| part.is_empty() || part.contains('\0'))
    {
        return Err(AdapterError::new(
            VALUE_CODE,
            format!(
                "process `{}` command arguments must be non-empty strings without NUL",
                verb_name(verb)
            ),
        ));
    }
    for (key, value) in &spec.env {
        if !is_env_name(key) {
            return Err(AdapterError::new(
                VALUE_CODE,
                format!("invalid process env variable name `{key}`"),
            ));
        }
        if value.contains('\0') {
            return Err(AdapterError::new(
                VALUE_CODE,
                format!("process env value for `{key}` contains NUL"),
            ));
        }
    }
    let mut pass_seen = BTreeSet::new();
    for name in &spec.pass_env {
        if !is_env_name(name) {
            return Err(AdapterError::new(
                VALUE_CODE,
                format!("invalid pass_env variable name `{name}`"),
            ));
        }
        if !pass_seen.insert(name.as_str()) {
            return Err(AdapterError::new(
                VALUE_CODE,
                format!("duplicate pass_env variable `{name}`"),
            ));
        }
    }
    let mut secret_seen = BTreeSet::new();
    for name in &spec.secrets {
        if !is_secret_name(name) {
            return Err(AdapterError::new(
                VALUE_CODE,
                format!("invalid secret name `{name}`"),
            ));
        }
        if !secret_seen.insert(name.as_str()) {
            return Err(AdapterError::new(
                VALUE_CODE,
                format!("duplicate secret name `{name}`"),
            ));
        }
        if pass_seen.contains(name.as_str()) {
            return Err(AdapterError::new(
                VALUE_CODE,
                format!("variable `{name}` cannot be both pass_env and secret"),
            ));
        }
    }
    for input in &spec.inputs {
        validate_workspace_rel(input, "inputs")
            .map_err(|error| AdapterError::new(PATH_CODE, error.diagnostic.message))?;
    }
    let outputs: Vec<String> = spec
        .outputs
        .iter()
        .map(|output| {
            validate_workspace_rel(output, "outputs")
                .map_err(|error| AdapterError::new(PATH_CODE, error.diagnostic.message))
        })
        .collect::<Result<_, _>>()?;
    if let Some(cwd) = &spec.cwd {
        validate_workspace_rel(cwd, "cwd")
            .map_err(|error| AdapterError::new(PATH_CODE, error.diagnostic.message))?;
    }
    for artifact_spec in &spec.artifacts {
        let artifact = artifact_spec.resolve();
        if artifact.id.trim().is_empty() {
            return Err(AdapterError::new(
                VALUE_CODE,
                format!(
                    "process `{}` artifact id must not be empty",
                    verb_name(verb)
                ),
            ));
        }
        let path = validate_workspace_rel(&artifact.path, "artifacts")
            .map_err(|error| AdapterError::new(LOCATOR_CODE, error.diagnostic.message))?;
        if !outputs.iter().any(|output| path_is_under(&path, output)) {
            return Err(AdapterError::new(
                VALUE_CODE,
                format!(
                    "process `{}` artifact `{}` must be covered by declared outputs",
                    verb_name(verb),
                    artifact.path
                ),
            ));
        }
    }
    Ok(())
}

fn path_is_under(path: &str, output: &str) -> bool {
    if output == "." {
        return true;
    }
    path == output || path.starts_with(&format!("{output}/"))
}

fn is_env_name(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first == '_' || first.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
}

fn is_secret_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .chars()
            .all(|ch| ch == '_' || ch.is_ascii_uppercase() || ch.is_ascii_digit())
        && value
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_uppercase() || ch == '_')
}

fn resolve_verb_env(
    spec: &ProcessVerb,
    ctx: &RunContext,
    require_values: bool,
) -> Result<BTreeMap<String, String>, AdapterError> {
    let mut env = command_env(ctx);
    for name in &spec.pass_env {
        match std::env::var(name) {
            Ok(value) => {
                env.insert(name.clone(), value);
            }
            Err(_) if require_values => {
                return Err(AdapterError::new(
                    "POLYORCH_TASK_PASS_ENV_MISSING",
                    format!("pass_env variable `{name}` is not set"),
                )
                .with_detail(json!({"variable": name})));
            }
            Err(_) => {
                env.entry(name.clone()).or_default();
            }
        }
    }
    for name in &spec.secrets {
        match ctx.secrets.get(name) {
            Some(value) => {
                env.insert(name.clone(), value.clone());
            }
            None if require_values => {
                return Err(AdapterError::new(
                    "POLYORCH_TASK_SECRET_MISSING",
                    format!("secret `{name}` is not available in the task allowlist"),
                )
                .with_detail(json!({"secret": name})));
            }
            None => {
                env.entry(name.clone()).or_default();
            }
        }
    }
    for (key, value) in &spec.env {
        env.insert(key.clone(), value.clone());
    }
    for (key, value) in &env {
        if value.contains('\0') {
            return Err(AdapterError::new(
                VALUE_CODE,
                format!("environment value for `{key}` contains NUL"),
            ));
        }
    }
    Ok(env)
}

fn secret_map(spec: &ProcessVerb, ctx: &RunContext) -> BTreeMap<String, String> {
    let mut secrets = ctx.secrets.clone();
    for (key, value) in &spec.env {
        if spec.secrets.contains(key) {
            secrets.insert(key.clone(), value.clone());
        }
    }
    secrets
}

fn verb_name(verb: Verb) -> &'static str {
    verb.as_str()
}
