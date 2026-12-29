//! Resolution inputs, portable lock generation, providers, and dev overrides for the CLI.

use polyorch_adapters::cargo::{CargoAdapter, CargoSelector};
use polyorch_adapters::cmake::{CmakeAdapter, CmakeSelector};
use polyorch_adapters::language::LanguageKind;
use polyorch_adapters::process::ProcessAdapter;
use polyorch_adapters::{
    AdapterError, BuildAdapter, LanguageAdapter, LanguageSelector, RunContext as AdapterContext,
};
use polyorch_config::{Config, ConfigError, DepBinding, EnvBinding, ExecBinding, TaskKind};
use polyorch_core::diag::{Diagnostic, PolyError};
use polyorch_core::graph;
use polyorch_core::platform::{is_canonical_platform, PlatformPrereqs};
use polyorch_core::plugin::{
    command_digest, executable_digest, protocol_digest_check, resolve_program, PluginClient,
    PluginConfig, DEFAULT_TIMEOUT_MS,
};
use polyorch_lock::model::{
    AdapterContract, ArtifactPlanEntry, GeneratedBy, InputDigests, LockInputs, Lockfile,
    PluginIdentity, PluginKind, ProviderLock, Providers, ScriptEngine, ToolIdentity, ToolSource,
    LOCK_SCHEMA_VERSION, QUICKJS_SNAPSHOT_DIGEST, QUICKJS_VERSION,
};
use polyorch_lock::{digest_json_jcs, digest_sha256, digest_sha256_bytes, Mode as LockMode};
use polyorch_lock::{
    EnvironmentAvailability, ProviderKind, ProviderSelection, ProviderStatus, ToolAvailability,
};
use polyorch_providers::state_roots::{
    StateEntryMarker, StateRootKey, StateRootRole, StateRootSpec,
};
use polyorch_providers::{
    ConanProvider, CondaProvider, ContainerProvider, DependencyProvider, EnvironmentProvider,
    ExecutionProvider, Mode as ProviderMode, PixiProvider, ProviderContribution, ProviderError,
    ProviderLogSink, RunContext as ProviderContext, SystemProvider,
    ToolSource as ProviderToolSource, VcpkgProvider,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Host environment context used only by read-only adapter metadata probes
/// (lock identity and `plan`); target/task execution uses the clean provider env.
pub(crate) fn host_adapter_context(root: &Path, platform: &str, mode: LockMode) -> AdapterContext {
    let mut ctx = AdapterContext::new(root, platform, crate::adapter_mode(mode));
    for key in ["PATH", "HOME", "TMPDIR", "CARGO_HOME", "RUSTUP_HOME"] {
        if let Ok(value) = env::var(key) {
            ctx = ctx.with_env(key, value);
        }
    }
    ctx
}

pub(crate) fn config_err(e: ConfigError) -> PolyError {
    PolyError::validation(Diagnostic::error(e.code, e.message))
}

/// Deterministic canonical config digest over parsed TOML serialized as sorted JSON.
pub(crate) fn config_digest(text: &str) -> Result<String, PolyError> {
    let mut value: toml::Value = toml::from_str(text).map_err(|err| {
        PolyError::validation(Diagnostic::error(
            "POLYORCH_CONFIG_INVALID_SYNTAX",
            err.to_string(),
        ))
    })?;
    // Execution policy (`[parallel]`) is deliberately excluded from resolution identity.
    if let toml::Value::Table(table) = &mut value {
        table.remove("parallel");
    }
    let json_value = toml_to_json(value);
    Ok(digest_json_jcs(&json_value))
}

fn toml_to_json(value: toml::Value) -> Value {
    match value {
        toml::Value::String(s) => Value::String(s),
        toml::Value::Integer(i) => json!(i),
        toml::Value::Float(f) => serde_json::Number::from_f64(f)
            .map(Value::Number)
            .unwrap_or_else(|| Value::String(f.to_string())),
        toml::Value::Boolean(b) => Value::Bool(b),
        toml::Value::Datetime(d) => Value::String(d.to_string()),
        toml::Value::Array(items) => Value::Array(items.into_iter().map(toml_to_json).collect()),
        toml::Value::Table(table) => {
            let mut keys: Vec<String> = table.keys().cloned().collect();
            keys.sort();
            let mut map = serde_json::Map::new();
            for key in keys {
                if let Some(value) = table.get(&key) {
                    map.insert(key, toml_to_json(value.clone()));
                }
            }
            Value::Object(map)
        }
    }
}

pub(crate) fn scripts_digest(root: &Path, config: &Config) -> String {
    let mut paths: Vec<String> = config
        .tasks
        .values()
        .filter_map(|t| t.script.clone())
        .chain(config.actions.values().map(|a| a.script.clone()))
        .collect();
    paths.sort();
    paths.dedup();
    let mut entries = Vec::new();
    for path in paths {
        let data = fs::read(root.join(&path)).unwrap_or_default();
        entries.push((path, digest_sha256_bytes(&data)));
    }
    digest_sha256(&serde_json::to_string(&entries).unwrap_or_default())
}

pub(crate) fn make_adapter(
    root: &Path,
    target_id: &str,
    config: &Config,
) -> Result<Box<dyn BuildAdapter>, PolyError> {
    let t = config.targets.get(target_id).ok_or_else(|| {
        PolyError::validation(Diagnostic::error(
            "POLYORCH_USAGE_UNKNOWN_SELECTOR",
            format!("unknown target {target_id}"),
        ))
    })?;
    let err = |e: AdapterError| adapter_to_validation(e);
    let adapter: Box<dyn BuildAdapter> = match t.adapter.as_str() {
        "cmake" => {
            let preset = t.preset.clone().unwrap_or_else(|| "release".into());
            Box::new(
                CmakeAdapter::new(
                    target_id,
                    &t.manifest,
                    CmakeSelector {
                        preset,
                        native_target: t.native_target.clone(),
                    },
                )
                .map_err(err)?,
            )
        }
        "cargo" => {
            let sel = CargoSelector {
                package: t.package.clone(),
                profile: t.profile.clone(),
                features: t.features.clone(),
                all_features: t.all_features.unwrap_or(false),
                no_default_features: t.no_default_features.unwrap_or(false),
            };
            Box::new(CargoAdapter::new(target_id, &t.manifest, sel).map_err(err)?)
        }
        "process" => {
            let adapter = ProcessAdapter::new(target_id, &t.manifest).map_err(err)?;
            let manifest_path = root.join(&t.manifest);
            let verbs = polyorch_adapters::ProcessManifest::load(&manifest_path)
                .map(|manifest| manifest.verbs())
                .unwrap_or_default();
            Box::new(adapter.with_manifest_verbs(verbs))
        }
        "python" | "node" | "dotnet" | "gradle" | "flutter" | "swiftpm" | "colcon" => {
            let kind = match t.adapter.as_str() {
                "python" => LanguageKind::Python,
                "node" => LanguageKind::Node,
                "dotnet" => LanguageKind::Dotnet,
                "gradle" => LanguageKind::Gradle,
                "flutter" => LanguageKind::Flutter,
                "swiftpm" => LanguageKind::Swiftpm,
                "colcon" => LanguageKind::Colcon,
                _ => unreachable!(),
            };
            let selector = LanguageSelector {
                package: t.package.clone(),
                profile: t.profile.clone(),
                native_target: t.native_target.clone(),
                package_manager: t.package_manager.clone(),
            };
            Box::new(LanguageAdapter::new(kind, target_id, &t.manifest, selector).map_err(err)?)
        }
        other => {
            return Err(PolyError::validation(Diagnostic::error(
                "POLYORCH_CONFIG_INVALID_VALUE",
                format!("unsupported adapter {other}"),
            )))
        }
    };
    Ok(adapter)
}

pub(crate) fn core_platform_prerequisites(
    prerequisites: &polyorch_config::PlatformPrerequisites,
) -> Result<PlatformPrereqs, PolyError> {
    let value = serde_json::to_value(prerequisites).map_err(|error| {
        PolyError::validation(Diagnostic::error(
            "POLYORCH_CONFIG_INVALID_VALUE",
            format!("invalid platform prerequisites: {error}"),
        ))
    })?;
    PlatformPrereqs::parse_json(&value)
}

pub(crate) fn adapter_to_validation(e: AdapterError) -> PolyError {
    let d = e.diagnostic;
    let mut diag = Diagnostic::error(d.code, d.message);
    if let Some(help) = d.help {
        diag = diag.with_help(help);
    }
    if let Some(target) = d.target {
        diag = diag.with_target(target);
    }
    if let Some(task) = d.task {
        diag = diag.with_task(task);
    }
    if let Some(detail) = d.detail {
        diag = diag.with_detail(detail);
    }
    PolyError::validation(diag)
}

pub(crate) struct DevOverrideInfo {
    pub lock: polyorch_lock::DevOverride,
    pub path: String,
}

pub(crate) fn resolve_dev_override(
    root: &Path,
    cli_source: Option<&str>,
    mode: LockMode,
) -> Result<Option<DevOverrideInfo>, PolyError> {
    let local_path = root.join(".polyorch.local.toml");
    let local_source = if local_path.is_file() {
        let text = fs::read_to_string(&local_path)
            .map_err(|e| PolyError::io("read local override", &e))?;
        let table: toml::Table = toml::from_str(&text).map_err(|e| {
            PolyError::validation(Diagnostic::error(
                "POLYORCH_CONFIG_INVALID_SYNTAX",
                format!("invalid .polyorch.local.toml: {e}"),
            ))
        })?;
        for key in table.keys() {
            if key != "source" {
                return Err(PolyError::validation(Diagnostic::error(
                    "POLYORCH_CONFIG_UNKNOWN_KEY",
                    format!(
                        "unknown key `{key}` in .polyorch.local.toml (only `source` is allowed)"
                    ),
                )));
            }
        }
        match table.get("source").and_then(|v| v.as_str()) {
            Some(value) if !value.is_empty() => Some(value.to_string()),
            _ => {
                return Err(PolyError::validation(Diagnostic::error(
                    "POLYORCH_CONFIG_INVALID_VALUE",
                    ".polyorch.local.toml requires a non-empty string `source`",
                )))
            }
        }
    } else {
        None
    };
    let env_source = env::var("POLYORCH_DEV_SOURCE").ok();
    let resolved = polyorch_lock::resolve_dev_override(
        cli_source,
        env_source.as_deref(),
        local_source.as_deref(),
    );
    if let Some(dev) = resolved {
        if !mode.allows_dev_override() {
            return Err(PolyError::validation(Diagnostic::error(
                "POLYORCH_FROZEN_DEV_OVERRIDE_REJECTED",
                format!(
                    "dev override ({}) is not allowed under --locked/--frozen",
                    dev.path
                ),
            )));
        }
        let path = dev.path.clone();
        Ok(Some(DevOverrideInfo { lock: dev, path }))
    } else {
        Ok(None)
    }
}

pub(crate) fn declared_platforms(config: &Config, requested: &str) -> Vec<String> {
    let mut set = BTreeSet::new();
    if let Some(set_id) = &config.defaults.platform_set {
        if let Some(ps) = config.platform_sets.get(set_id) {
            set.extend(ps.platforms.iter().cloned());
        }
    }
    for target in config.targets.values() {
        set.extend(target.platforms.iter().cloned());
        if let Some(set_id) = &target.platform_set {
            if let Some(ps) = config.platform_sets.get(set_id) {
                set.extend(ps.platforms.iter().cloned());
            }
        }
    }
    for task in config.tasks.values() {
        set.extend(task.platforms.iter().cloned());
        if let Some(set_id) = &task.platform_set {
            if let Some(ps) = config.platform_sets.get(set_id) {
                set.extend(ps.platforms.iter().cloned());
            }
        }
    }
    for ps in config.platform_sets.values() {
        set.extend(ps.platforms.iter().cloned());
    }
    if is_canonical_platform(requested) {
        set.insert(requested.to_string());
    }
    if set.is_empty() {
        set.insert(polyorch_core::platform::host_platform_id().to_string());
    }
    set.into_iter().collect()
}

fn sibling_rel(manifest: &str, file: &str) -> Option<String> {
    match manifest.rsplit_once('/') {
        Some((dir, _)) if !dir.is_empty() => Some(format!("{dir}/{file}")),
        Some(_) => Some(file.to_string()),
        None => Some(file.to_string()),
    }
}

/// Cheap file-digest inputs (manifests and native lockfiles) independent of probing.
fn native_lock_files(root: &Path, config: &Config) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for t in config.targets.values() {
        let manifest = t.manifest.trim_start_matches("./").to_string();
        let data = fs::read(root.join(&manifest)).unwrap_or_default();
        out.insert(manifest.clone(), digest_sha256_bytes(&data));
        let extra = match t.adapter.as_str() {
            "cargo" => vec![
                sibling_rel(&manifest, "Cargo.lock"),
                Some("Cargo.lock".to_string()),
            ],
            "cmake" => vec![sibling_rel(&manifest, "CMakeLists.txt")],
            "python" => vec![
                sibling_rel(&manifest, "uv.lock"),
                Some("uv.lock".to_string()),
            ],
            "node" => {
                let names: Vec<&str> = match t.package_manager.as_deref().unwrap_or("pnpm") {
                    "npm" => vec!["npm-shrinkwrap.json", "package-lock.json"],
                    "yarn" => vec!["yarn.lock"],
                    _ => vec!["pnpm-lock.yaml"],
                };
                let mut candidates = Vec::new();
                for name in &names {
                    if let Some(sibling) = sibling_rel(&manifest, name) {
                        if !candidates.contains(&sibling) {
                            candidates.push(sibling);
                        }
                    }
                }
                for name in &names {
                    if !candidates.iter().any(|path| path == name) {
                        candidates.push((*name).to_string());
                    }
                }
                candidates
                    .into_iter()
                    .find(|rel| root.join(rel).is_file())
                    .into_iter()
                    .map(Some)
                    .collect()
            }
            "dotnet" => vec![
                sibling_rel(&manifest, "packages.lock.json"),
                Some("packages.lock.json".to_string()),
            ],
            "gradle" => vec![
                sibling_rel(&manifest, "gradle.lockfile"),
                Some("gradle.lockfile".to_string()),
            ],
            "flutter" => vec![
                sibling_rel(&manifest, "pubspec.lock"),
                Some("pubspec.lock".to_string()),
            ],
            "swiftpm" => vec![
                sibling_rel(&manifest, "Package.resolved"),
                Some("Package.resolved".to_string()),
            ],
            "colcon" => vec![sibling_rel(&manifest, "colcon.meta")],
            _ => vec![None],
        };
        for path in extra.into_iter().flatten() {
            if out.contains_key(&path) {
                continue;
            }
            if let Ok(bytes) = fs::read(root.join(&path)) {
                out.insert(path, digest_sha256_bytes(&bytes));
            }
        }
    }
    for binding in config.env.values() {
        if binding.provider != "conda" {
            continue;
        }
        let mut paths = vec![binding
            .manifest
            .clone()
            .unwrap_or_else(|| "environment.yml".to_string())];
        if let Some(lockfile) = &binding.lockfile {
            paths.push(lockfile.clone());
        }
        for path in paths {
            if out.contains_key(&path) {
                continue;
            }
            if let Ok(bytes) = fs::read(root.join(&path)) {
                out.insert(path, digest_sha256_bytes(&bytes));
            }
        }
    }
    for binding in config.deps.values() {
        for path in dependency_native_paths(binding) {
            if out.contains_key(&path) {
                continue;
            }
            if let Ok(bytes) = fs::read(root.join(&path)) {
                out.insert(path, digest_sha256_bytes(&bytes));
            }
        }
    }
    out
}

fn normalize_native_identity(value: Value) -> Value {
    match value {
        Value::Object(mut map) => {
            map.remove("file_api_reply");
            Value::Object(
                map.into_iter()
                    .map(|(k, v)| (k, normalize_native_identity(v)))
                    .collect(),
            )
        }
        Value::Array(items) => {
            Value::Array(items.into_iter().map(normalize_native_identity).collect())
        }
        other => other,
    }
}

fn native_identities(
    root: &Path,
    config: &Config,
    ctx: &AdapterContext,
) -> Result<BTreeMap<String, String>, PolyError> {
    let mut per_adapter: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for (id, target) in &config.targets {
        let adapter = make_adapter(root, id, config)?;
        let report = adapter.probe_readonly(ctx).map_err(adapter_to_validation)?;
        let identity = report.native_identity.unwrap_or(Value::Null);
        let manifest_bytes = fs::read(root.join(&target.manifest)).unwrap_or_default();
        let payload = json!({
            "target": id,
            "adapter": target.adapter,
            "manifest": target.manifest,
            "manifestDigest": digest_sha256_bytes(&manifest_bytes),
            "selector": report.selector,
            "nativeIdentity": normalize_native_identity(identity),
        });
        per_adapter
            .entry(target.adapter.clone())
            .or_default()
            .push((id.clone(), digest_json_jcs(&payload)));
    }
    let mut out = BTreeMap::new();
    for (adapter, mut entries) in per_adapter {
        entries.sort();
        out.insert(adapter, digest_json_jcs(&json!(entries)));
    }
    Ok(out)
}

pub(crate) fn provider_mode(mode: LockMode) -> ProviderMode {
    match mode {
        LockMode::Default => ProviderMode::Default,
        LockMode::Locked => ProviderMode::Locked,
        LockMode::Frozen => ProviderMode::Frozen,
    }
}

fn provider_context(root: &Path, platform: &str, mode: LockMode) -> ProviderContext {
    ProviderContext::new(root, platform, provider_mode(mode))
}

pub(crate) fn provider_context_with_env(
    root: &Path,
    platform: &str,
    mode: LockMode,
    env_delta: &BTreeMap<String, String>,
) -> ProviderContext {
    let mut ctx = provider_context(root, platform, mode);
    for (key, value) in env_delta {
        ctx = ctx.with_env(key.clone(), value.clone());
    }
    ctx
}

pub(crate) fn provider_to_poly(e: ProviderError) -> PolyError {
    let d = e.diagnostic;
    let mut diag = Diagnostic::error(d.code, d.message);
    if let Some(help) = d.help {
        diag = diag.with_help(help);
    }
    if let Some(target) = d.target {
        diag = diag.with_target(target);
    }
    if let Some(task) = d.task {
        diag = diag.with_task(task);
    }
    if let Some(related) = d.related {
        diag = diag.with_related(related);
    }
    if let Some(detail) = d.detail {
        diag = diag.with_detail(detail);
    }
    PolyError::validation(diag)
}

fn make_provider(binding: &EnvBinding) -> Result<Box<dyn EnvironmentProvider>, PolyError> {
    match binding.provider.as_str() {
        "pixi" => {
            let provider = PixiProvider::from_binding(
                binding.manifest.as_deref(),
                binding.lockfile.as_deref(),
                binding.environment.as_deref(),
            )
            .map_err(provider_to_poly)?
            .with_program(polyorch_providers::pixi::resolve_pixi_program());
            Ok(Box::new(provider))
        }
        "conda" => {
            let provider = CondaProvider::from_binding(
                binding.manifest.as_deref(),
                binding.lockfile.as_deref(),
                binding.environment.as_deref(),
            )
            .map_err(provider_to_poly)?;
            Ok(Box::new(provider))
        }
        "system" => Ok(Box::new(SystemProvider::new(std::iter::empty::<String>()))),
        other => Err(PolyError::validation(Diagnostic::error(
            "POLYORCH_CONFIG_INVALID_VALUE",
            format!("unsupported env provider {other}"),
        ))),
    }
}

pub(crate) fn make_container_runner(binding: &ExecBinding) -> Result<ContainerProvider, PolyError> {
    ContainerProvider::from_binding(
        &binding.provider,
        binding.image.as_deref(),
        binding.digest.as_deref(),
        binding.uid,
        binding.gid,
        binding.network.as_deref(),
        &binding.mounts,
    )
    .map_err(provider_to_poly)
}

fn make_exec_provider(binding: &ExecBinding) -> Result<Box<dyn ExecutionProvider>, PolyError> {
    match binding.provider.as_str() {
        "docker" | "podman" => Ok(Box::new(make_container_runner(binding)?)),
        other => Err(PolyError::validation(Diagnostic::error(
            "POLYORCH_CONFIG_INVALID_VALUE",
            format!("unsupported exec provider {other}"),
        ))),
    }
}

pub(crate) fn process_exec_providers(
    root: &Path,
    config: &Config,
    platform: &str,
    mode: LockMode,
) -> Result<(), PolyError> {
    let ctx = provider_context(root, platform, mode);
    for binding in config.exec.values() {
        if binding.provider == "host" {
            continue;
        }
        let provider = make_exec_provider(binding)?;
        provider.probe_readonly(&ctx).map_err(provider_to_poly)?;
        if mode.is_frozen() {
            let verified = provider.verify_locked(&ctx).map_err(provider_to_poly)?;
            if !verified.verified {
                return Err(PolyError::validation(Diagnostic::error(
                    "POLYORCH_PROVIDER_EXEC_VERIFY_FAILED",
                    "container image verification failed under --frozen",
                )));
            }
        }
    }
    Ok(())
}

fn make_dependency_provider(
    id: &str,
    binding: &DepBinding,
) -> Result<Box<dyn DependencyProvider>, PolyError> {
    match binding.provider.as_str() {
        "vcpkg" => {
            let provider = VcpkgProvider::from_binding(
                id,
                binding.manifest.as_deref(),
                binding.lockfile.as_deref(),
                binding.profile.as_deref(),
                binding.triplet.as_deref(),
            )
            .map_err(provider_to_poly)?;
            Ok(Box::new(provider))
        }
        "conan" => {
            let mut provider = ConanProvider::from_binding(
                id,
                binding.manifest.as_deref(),
                binding.lockfile.as_deref(),
                binding.profile.as_deref(),
                binding.triplet.as_deref(),
            )
            .map_err(provider_to_poly)?;
            if let Some(home) = binding.conan_home.as_deref() {
                provider = provider.with_conan_home(home).map_err(provider_to_poly)?;
            }
            Ok(Box::new(provider))
        }
        other => Err(PolyError::validation(Diagnostic::error(
            "POLYORCH_CONFIG_INVALID_VALUE",
            format!("unsupported deps provider {other}"),
        ))),
    }
}

fn validate_providers_readonly(
    root: &Path,
    config: &Config,
    platform: &str,
    mode: LockMode,
    active_env_ids: Option<&BTreeSet<String>>,
    active_dep_ids: Option<&BTreeSet<String>>,
) -> Result<(), PolyError> {
    if mode.is_frozen()
        && config.env.iter().any(|(id, e)| {
            e.provider == "system" && active_env_ids.is_none_or(|active| active.contains(id))
        })
    {
        return Err(PolyError::validation(Diagnostic::error(
            "POLYORCH_FROZEN_PROVIDER_NOT_VERIFIABLE",
            "system provider is non-hermetic and rejected under --frozen",
        )));
    }
    let ctx = provider_context(root, platform, mode);
    for (id, binding) in &config.env {
        if let Some(active) = active_env_ids {
            if !active.contains(id) {
                continue;
            }
        }
        if binding.provider != "pixi" && binding.provider != "conda" {
            continue;
        }
        let provider = make_provider(binding)?;
        provider.probe_readonly(&ctx).map_err(provider_to_poly)?;
    }
    for (id, binding) in &config.deps {
        if let Some(active) = active_dep_ids {
            if !active.contains(id) {
                continue;
            }
        }
        let provider = make_dependency_provider(id, binding)?;
        provider.probe_readonly(&ctx).map_err(provider_to_poly)?;
    }
    for binding in config.exec.values() {
        if binding.provider == "host" {
            continue;
        }
        let provider = make_exec_provider(binding)?;
        provider.probe_readonly(&ctx).map_err(provider_to_poly)?;
    }
    Ok(())
}

fn provider_locks(root: &Path, config: &Config) -> Providers {
    let mut providers = Providers::default();
    for (id, e) in &config.env {
        let locked = e.provider != "system";
        let mut p = ProviderLock::new(id.clone(), locked).with_protocol("builtin-1");
        let lock_rel = if e.provider == "pixi" {
            e.lockfile
                .clone()
                .or_else(|| sibling_rel(e.manifest.as_deref().unwrap_or("pixi.toml"), "pixi.lock"))
        } else if e.provider == "conda" {
            e.lockfile.clone().or_else(|| {
                Some(
                    e.manifest
                        .clone()
                        .unwrap_or_else(|| "environment.yml".into()),
                )
            })
        } else {
            e.lockfile.clone()
        };
        if let Some(lf) = lock_rel {
            if let Ok(data) = fs::read(root.join(&lf)) {
                p = p.with_lock(lf, digest_sha256_bytes(&data));
            }
        }
        providers.env.push(p);
    }
    for (id, d) in &config.deps {
        let mut p = ProviderLock::new(id.clone(), true).with_protocol("builtin-1");
        let lock_rel = dependency_lock_rel(d);
        if let Some(lf) = lock_rel {
            if let Ok(data) = fs::read(root.join(&lf)) {
                p = p.with_lock(lf, digest_sha256_bytes(&data));
            }
        }
        providers.deps.push(p);
    }
    for id in config.exec.keys() {
        providers
            .exec
            .push(ProviderLock::new(id.clone(), true).with_protocol("builtin-1"));
    }
    providers
}

fn dependency_lock_rel(binding: &DepBinding) -> Option<String> {
    match binding.provider.as_str() {
        "vcpkg" => binding
            .manifest
            .clone()
            .or_else(|| Some("vcpkg.json".to_string())),
        "conan" => binding.lockfile.clone().or_else(|| {
            Some(
                binding
                    .manifest
                    .as_deref()
                    .and_then(|manifest| sibling_rel(manifest, "conan.lock"))
                    .unwrap_or_else(|| "conan.lock".to_string()),
            )
        }),
        _ => binding.lockfile.clone(),
    }
}

fn dependency_native_paths(binding: &DepBinding) -> Vec<String> {
    let mut paths = Vec::new();
    match binding.provider.as_str() {
        "vcpkg" => {
            paths.push(
                binding
                    .manifest
                    .clone()
                    .unwrap_or_else(|| "vcpkg.json".to_string()),
            );
        }
        "conan" => {
            let manifest = binding
                .manifest
                .clone()
                .unwrap_or_else(|| "conanfile.py".to_string());
            let lockfile = binding.lockfile.clone().unwrap_or_else(|| {
                sibling_rel(&manifest, "conan.lock").unwrap_or_else(|| "conan.lock".to_string())
            });
            paths.push(manifest);
            paths.push(lockfile);
        }
        _ => {}
    }
    if let Some(profile) = &binding.profile {
        paths.push(profile.clone());
    }
    paths
}

fn artifact_plan(config: &Config) -> Vec<ArtifactPlanEntry> {
    let mut refs = BTreeSet::new();
    for target in config.targets.values() {
        for need in &target.needs {
            if let Some(r) = need.strip_prefix("artifact:") {
                refs.insert(r.to_string());
            }
        }
    }
    for task in config.tasks.values() {
        for need in &task.needs {
            if let Some(r) = need.strip_prefix("artifact:") {
                refs.insert(r.to_string());
            }
        }
    }
    refs.into_iter()
        .map(|r| {
            let producer = r.split('/').next().unwrap_or("target").to_string();
            ArtifactPlanEntry::new(format!("artifact:{r}"), "artifact", producer)
        })
        .collect()
}

fn graph_digest(config: &Config, platform: &str) -> String {
    let payload = json!({
        "platform": platform,
        "targets": config.targets.iter().map(|(id, t)| json!({
            "id": id, "adapter": t.adapter, "manifest": t.manifest,
            "preset": t.preset, "native_target": t.native_target,
            "package": t.package, "profile": t.profile, "features": t.features,
            "all_features": t.all_features, "no_default_features": t.no_default_features,
            "needs": t.needs, "platforms": t.platforms, "platform_set": t.platform_set,
            "actions": t.actions
        })).collect::<Vec<_>>(),
        "tasks": config.tasks.iter().map(|(id, t)| json!({
            "id": id, "kind": t.kind.as_str(), "target": t.target, "verb": t.verb,
            "needs": t.needs, "platforms": t.platforms, "platform_set": t.platform_set,
            "inputs": t.inputs, "outputs": t.effective_outputs(), "script": t.script,
            "command": t.command, "args": t.args, "cwd": t.cwd, "env": t.env,
            "pass_env": t.pass_env, "secrets": t.secrets, "timeout": t.timeout,
            "limits": t.limits, "exclude": t.exclude, "replace": t.replace, "mode": t.mode
        })).collect::<Vec<_>>(),
        "actions": config.actions,
        "bundles": config.bundles,
    });
    digest_json_jcs(&payload)
}

fn plugin_kind(kind: &str) -> Result<PluginKind, PolyError> {
    match kind {
        "adapter" => Ok(PluginKind::Adapter),
        "environment" => Ok(PluginKind::Environment),
        "dependency" => Ok(PluginKind::Dependency),
        "execution" => Ok(PluginKind::Execution),
        other => Err(PolyError::validation(Diagnostic::error(
            "POLYORCH_CONFIG_INVALID_VALUE",
            format!("unsupported plugin kind `{other}`"),
        ))),
    }
}

fn plugin_config(id: &str, plugin: &polyorch_config::Plugin) -> PluginConfig {
    PluginConfig {
        id: id.to_string(),
        kind: plugin.kind.clone(),
        command: plugin.command.clone(),
        env: plugin.env.clone(),
        pass_env: plugin.pass_env.clone(),
        secrets: plugin.secrets.clone(),
    }
}

fn read_local_state(root: &Path) -> Result<Value, PolyError> {
    let Some(map) = polyorch_core::local_state::load(root, "POLYORCH_LOCK_MISMATCH")? else {
        return Err(PolyError::validation(
            Diagnostic::error(
                "POLYORCH_LOCK_MISMATCH",
                "local-state.json is missing; plugin executable digests cannot be verified",
            )
            .with_help("run a default build to record local plugin executable digests"),
        ));
    };
    Ok(Value::Object(map))
}

fn write_local_state_plugins(
    root: &Path,
    platform: &str,
    records: &[Value],
) -> Result<(), PolyError> {
    polyorch_core::local_state::update(root, platform, "POLYORCH_LOCK_MISMATCH", |map| {
        map.insert("plugins".into(), json!(records));
        map.insert("updatedAt".into(), json!(crate::util::now_rfc3339()));
    })
}

fn find_program_on_path(program: &str, path_value: &str) -> Option<PathBuf> {
    for dir in path_value.split(':') {
        if dir.is_empty() {
            continue;
        }
        let candidate = Path::new(dir).join(program);
        if let Ok(meta) = fs::metadata(&candidate) {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
                    return Some(candidate);
                }
            }
            #[cfg(not(unix))]
            {
                if meta.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

pub(crate) fn read_local_state_dep_tool(
    root: &Path,
    provider: &str,
    dep_id: &str,
    toolchain_id: &str,
) -> Option<Value> {
    let map = polyorch_core::local_state::load(root, "POLYORCH_LOCK_MISMATCH")
        .ok()
        .flatten()?;
    map.get("depsTools")?
        .as_array()?
        .iter()
        .find(|record| {
            record.get("provider").and_then(Value::as_str) == Some(provider)
                && record.get("id").and_then(Value::as_str) == Some(dep_id)
                && record.get("toolchain").and_then(Value::as_str) == Some(toolchain_id)
        })
        .cloned()
}

fn write_local_state_dep_tool(root: &Path, platform: &str, record: Value) -> Result<(), PolyError> {
    polyorch_core::local_state::update(root, platform, "POLYORCH_LOCK_MISMATCH", |map| {
        let mut records = map
            .get("depsTools")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let provider = record.get("provider").and_then(Value::as_str).unwrap_or("");
        let id = record.get("id").and_then(Value::as_str).unwrap_or("");
        let toolchain = record
            .get("toolchain")
            .and_then(Value::as_str)
            .unwrap_or("");
        records.retain(|item| {
            !(item.get("provider").and_then(Value::as_str) == Some(provider)
                && item.get("id").and_then(Value::as_str) == Some(id)
                && item.get("toolchain").and_then(Value::as_str) == Some(toolchain))
        });
        records.push(record);
        records.sort_by(|a, b| {
            (
                a.get("provider").and_then(Value::as_str),
                a.get("id").and_then(Value::as_str),
                a.get("toolchain").and_then(Value::as_str),
            )
                .cmp(&(
                    b.get("provider").and_then(Value::as_str),
                    b.get("id").and_then(Value::as_str),
                    b.get("toolchain").and_then(Value::as_str),
                ))
        });
        map.insert("depsTools".into(), Value::Array(records));
        map.insert("updatedAt".into(), json!(crate::util::now_rfc3339()));
    })
}

/// Resolve logical plugin identities (portable lock) and verify local executable digests.
fn plugin_resolution(
    root: &Path,
    config: &Config,
    mode: LockMode,
    platform: &str,
    existing_lock: Option<&Lockfile>,
) -> Result<Option<Vec<PluginIdentity>>, PolyError> {
    if config.plugins.is_empty() {
        return Ok(None);
    }
    let mut identities = Vec::new();
    match mode {
        LockMode::Default => {
            let ambient: BTreeMap<String, String> = env::vars().collect();
            let mut records = Vec::new();
            for (id, plugin) in &config.plugins {
                let kind = plugin_kind(&plugin.kind)?;
                let cfg = plugin_config(id, plugin);
                let mut client = PluginClient::spawn(root, &cfg, &ambient)?;
                client.initialize(Duration::from_millis(DEFAULT_TIMEOUT_MS))?;
                let name = client
                    .server_info
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let version = client
                    .server_info
                    .get("version")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if name.is_empty() || version.is_empty() {
                    let _ = client.shutdown();
                    return Err(PolyError::validation(Diagnostic::error(
                        "POLYORCH_LOCK_MISMATCH",
                        format!("plugin `{id}` initialize returned empty serverInfo name/version"),
                    )));
                }
                let protocol = client.protocol_version.clone();
                let path = client.executable_path.to_string_lossy().into_owned();
                let sha256 = client.executable_digest.clone();
                let cmd_digest = client.command_digest.clone();
                client.shutdown()?;
                identities.push(PluginIdentity {
                    id: id.clone(),
                    kind,
                    name,
                    version,
                    protocol,
                    command_digest: Some(cmd_digest),
                });
                records.push(json!({
                    "id": id,
                    "kind": plugin.kind,
                    "path": path,
                    "sha256": sha256,
                }));
            }
            write_local_state_plugins(root, platform, &records)?;
        }
        LockMode::Locked | LockMode::Frozen => {
            let Some(lock) = existing_lock else {
                return Err(PolyError::validation(Diagnostic::error(
                    "POLYORCH_LOCK_MISSING",
                    "portable lock is required to verify configured plugins",
                )));
            };
            let local_state = read_local_state(root)?;
            let local_plugins = local_state
                .get("plugins")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let lock_plugins = lock
                .platforms
                .get(platform)
                .and_then(|p| p.plugins.clone())
                .unwrap_or_default();
            for (id, plugin) in &config.plugins {
                let kind = plugin_kind(&plugin.kind)?;
                let program = resolve_program(root, &plugin.command[0])?;
                let actual_digest = executable_digest(&program)?;
                let record = local_plugins
                    .iter()
                    .find(|p| p.get("id").and_then(Value::as_str) == Some(id.as_str()))
                    .ok_or_else(|| {
                        PolyError::validation(Diagnostic::error(
                            "POLYORCH_LOCK_MISMATCH",
                            format!("plugin `{id}` is missing from local-state"),
                        ))
                    })?;
                if record.get("kind").and_then(Value::as_str) != Some(plugin.kind.as_str()) {
                    return Err(PolyError::validation(Diagnostic::error(
                        "POLYORCH_LOCK_MISMATCH",
                        format!("plugin `{id}` kind differs from local-state record"),
                    )));
                }
                let recorded = record.get("sha256").and_then(Value::as_str).unwrap_or("");
                protocol_digest_check(Some(recorded), &actual_digest)?;
                let identity = lock_plugins.iter().find(|p| p.id == *id).ok_or_else(|| {
                    PolyError::validation(Diagnostic::error(
                        "POLYORCH_LOCK_MISMATCH",
                        format!("plugin `{id}` is missing from the portable lock"),
                    ))
                })?;
                if identity.kind != kind {
                    return Err(PolyError::validation(Diagnostic::error(
                        "POLYORCH_LOCK_MISMATCH",
                        format!("plugin `{id}` kind differs from the portable lock"),
                    )));
                }
                let expected_cmd = command_digest(&plugin.command);
                match identity.command_digest.as_deref() {
                    Some(digest) if digest == expected_cmd => {}
                    Some(_) => {
                        return Err(PolyError::validation(Diagnostic::error(
                            "POLYORCH_LOCK_MISMATCH",
                            format!("plugin `{id}` command digest differs from the portable lock"),
                        )));
                    }
                    None => {
                        return Err(PolyError::validation(Diagnostic::error(
                            "POLYORCH_LOCK_MISMATCH",
                            format!("plugin `{id}` is missing commandDigest in the portable lock"),
                        )));
                    }
                }
                identities.push(identity.clone());
            }
        }
    }
    Ok(Some(identities))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn expected_lock(
    root: &Path,
    manifest: &Path,
    config: &Config,
    requested_platform: &str,
    adapter_ctx: &AdapterContext,
    mode: LockMode,
    active_env_ids: Option<&BTreeSet<String>>,
    active_dep_ids: Option<&BTreeSet<String>>,
) -> Result<Lockfile, PolyError> {
    let config_text = fs::read_to_string(manifest).unwrap_or_default();
    let config_digest = config_digest(&config_text)?;
    let scripts = scripts_digest(root, config);
    let static_locks = native_lock_files(root, config);
    let existing_lock = if mode.requires_lock_match() {
        let lock_path = root.join("polyorch.lock");
        if lock_path.is_file() {
            Lockfile::read(&lock_path).ok()
        } else {
            None
        }
    } else {
        None
    };
    if let Some(existing) = &existing_lock {
        if existing.input_digests.config != config_digest
            || existing.input_digests.scripts != scripts
            || existing.input_digests.native_locks != static_locks
        {
            return Err(PolyError::validation(Diagnostic::error(
                "POLYORCH_LOCK_INPUT_DIGEST_MISMATCH",
                "input digests differ from the portable lock",
            )));
        }
    }
    validate_providers_readonly(
        root,
        config,
        requested_platform,
        mode,
        active_env_ids,
        active_dep_ids,
    )?;
    let plugins = plugin_resolution(
        root,
        config,
        mode,
        requested_platform,
        existing_lock.as_ref(),
    )?;
    let native_identities = native_identities(root, config, adapter_ctx)?;
    let providers = provider_locks(root, config);
    let artifact_plan = artifact_plan(config);
    let adapters: Vec<AdapterContract> = config
        .targets
        .values()
        .map(|t| t.adapter.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|id| AdapterContract::new(id, "builtin-1"))
        .collect();
    let adapter_ids: Vec<String> = adapters.iter().map(|a| a.id.clone()).collect();
    let tools = vec![ToolIdentity::new(
        "quickjs",
        QUICKJS_VERSION,
        ToolSource::Host,
    )];
    let environment_locked = config.env.values().all(|e| e.provider != "system");
    let target_ids: Vec<String> = config.targets.keys().cloned().collect();
    let platforms = declared_platforms(config, requested_platform);
    let mut platform_map = BTreeMap::new();
    for platform in platforms {
        let mut inputs = LockInputs::new(platform.clone(), config_digest.clone(), scripts.clone());
        inputs.native_identities = native_identities.clone();
        inputs.native_locks = static_locks.clone();
        inputs.target_graph_digest = graph_digest(config, &platform);
        inputs.targets = target_ids.clone();
        inputs.adapters = adapters.clone();
        inputs.providers = providers.clone();
        inputs.tools = tools.clone();
        inputs.script_engine = ScriptEngine::quickjs();
        inputs.snapshot_digest = QUICKJS_SNAPSHOT_DIGEST.to_string();
        inputs.environment_locked = environment_locked;
        inputs.artifact_plan = artifact_plan.clone();
        inputs.plugins = plugins.clone();
        let built = Lockfile::build(inputs);
        platform_map.extend(built.platforms);
    }
    let lock = Lockfile {
        schema_version: LOCK_SCHEMA_VERSION,
        generated_by: GeneratedBy {
            polyorch: env!("CARGO_PKG_VERSION").to_string(),
            adapters: adapter_ids,
        },
        input_digests: InputDigests {
            config: config_digest,
            scripts,
            native_identities,
            native_locks: static_locks,
        },
        platforms: platform_map,
    };
    polyorch_lock::validate_portable(&lock)?;
    Ok(lock)
}

/// Write the lock in default mode, or load+verify it in locked/frozen mode.
pub(crate) fn apply_lock_identity(
    root: &Path,
    mode: LockMode,
    expected: &Lockfile,
) -> Result<bool, PolyError> {
    let path = root.join("polyorch.lock");
    match mode {
        LockMode::Default => {
            polyorch_lock::update_lock_file(&path, expected, LockMode::Default)?;
            let lock = Lockfile::read(&path)?;
            Ok(lock.canonical_identity() == expected.canonical_identity())
        }
        LockMode::Locked | LockMode::Frozen => {
            let lock = Lockfile::read(&path)?;
            polyorch_lock::verify_lock(&lock, expected, mode)?;
            Ok(lock.canonical_identity() == expected.canonical_identity())
        }
    }
}

#[derive(Clone)]
pub(crate) struct ProviderRunResult {
    pub id: String,
    pub logs: String,
    pub env_delta: BTreeMap<String, String>,
    pub prefix: Option<PathBuf>,
    pub activation_digest: Option<String>,
}

fn collect_env_delta(contributions: &[ProviderContribution]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for contribution in contributions {
        if let ProviderContribution::EnvDelta { env, .. } = contribution {
            for (k, v) in env {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    out
}

pub(crate) fn process_providers(
    root: &Path,
    config: &Config,
    platform: &str,
    mode: LockMode,
    only: Option<&[String]>,
    log_sink: Option<&ProviderLogSink>,
) -> Result<Vec<ProviderRunResult>, PolyError> {
    if !mode.is_frozen() {
        let _ = recover_pending_transactions(root)?;
    }
    let mut results = Vec::new();
    for (id, binding) in &config.env {
        if let Some(ids) = only {
            if !ids.iter().any(|x| x == id) {
                continue;
            }
        }
        if mode.is_frozen() && binding.provider == "system" {
            return Err(PolyError::validation(Diagnostic::error(
                "POLYORCH_FROZEN_PROVIDER_NOT_VERIFIABLE",
                "system provider is non-hermetic and rejected under --frozen",
            )));
        }
        let provider = make_provider(binding)?;
        let mut ctx = provider_context(root, platform, mode);
        if let Some(sink) = log_sink {
            ctx = ctx.with_log_sink(sink.clone());
        }
        provider.probe_readonly(&ctx).map_err(provider_to_poly)?;
        let mut logs = String::new();
        let mut prefix = None;
        if provider.id() == "pixi" {
            let env_name = binding
                .environment
                .clone()
                .unwrap_or_else(|| "default".to_string());
            prefix = Some(root.join(".pixi").join("envs").join(env_name));
        } else if provider.id() == "conda" {
            let env_name = binding
                .environment
                .clone()
                .unwrap_or_else(|| "default".to_string());
            prefix = Some(
                root.join(".polyorch")
                    .join("envs")
                    .join("conda")
                    .join(env_name),
            );
        }
        let mut activation_digest: Option<String> = None;
        let env_delta = if provider.id() == "system" {
            match mode {
                LockMode::Frozen => unreachable!("system provider rejected under frozen"),
                LockMode::Default | LockMode::Locked => {
                    let outcome = provider
                        .materialize_locked(&ctx)
                        .map_err(provider_to_poly)?;
                    logs = outcome.logs;
                    if !outcome.success {
                        return Err(PolyError::validation(Diagnostic::error(
                            "POLYORCH_TASK_FAILED",
                            format!("provider {id} materialization failed"),
                        )));
                    }
                    collect_env_delta(&outcome.contributions)
                }
            }
        } else {
            let key = StateRootKey::env(provider.id(), id);
            let fingerprint = provider
                .completion_fingerprint(&ctx)
                .map_err(provider_to_poly)?;
            let roots = provider.state_roots(&ctx);
            let outputs = provider.required_outputs(&ctx);
            for spec in &roots {
                polyorch_core::state_fs::check_no_symlink(root, &spec.path)?;
            }
            for output in &outputs {
                polyorch_core::state_fs::check_no_symlink(root, output)?;
            }
            let live_exists = roots
                .iter()
                .filter(|spec| matches!(spec.role, StateRootRole::Prefix | StateRootRole::Home))
                .any(|spec| fs::symlink_metadata(root.join(&spec.path)).is_ok());
            let marker_ok = marker_owned(root, &key, &roots, &outputs);
            match mode {
                LockMode::Frozen => {
                    if live_exists && !marker_ok {
                        return Err(unrecognized_state_error(provider.id(), id, None, &roots));
                    }
                    if !marker_is_complete(root, &key, &roots, &fingerprint, &outputs)? {
                        let cause = marker_mismatch_cause(root, &key, &fingerprint, &outputs);
                        return Err(frozen_missing_state_error(provider.id(), id, None, cause));
                    }
                    let verified = provider.verify_locked(&ctx).map_err(provider_to_poly)?;
                    if !verified.verified {
                        let code = if provider.id() == "conda" {
                            "POLYORCH_PROVIDER_CONDA_VERIFY_FAILED"
                        } else {
                            "POLYORCH_PROVIDER_PIXI_VERIFY_FAILED"
                        };
                        return Err(PolyError::validation(Diagnostic::error(
                            code,
                            format!("environment {id} failed verification under --frozen"),
                        )));
                    }
                    activation_digest = provider.activation_digest(&ctx);
                    collect_env_delta(&verified.contributions)
                }
                LockMode::Default | LockMode::Locked => {
                    if live_exists && !marker_ok {
                        return Err(unrecognized_state_error(provider.id(), id, None, &roots));
                    }
                    let complete = marker_is_complete(root, &key, &roots, &fingerprint, &outputs)?;
                    let mut reused = false;
                    let mut delta = BTreeMap::new();
                    if complete {
                        if let Ok(verified) = provider.verify_locked(&ctx) {
                            if verified.verified {
                                let digest = provider.activation_digest(&ctx);
                                if digest.is_some() {
                                    logs =
                                        format!("reused complete environment state for `{id}`\n");
                                    delta = collect_env_delta(&verified.contributions);
                                    activation_digest = digest;
                                    reused = true;
                                }
                            }
                        }
                    }
                    if !reused {
                        let code = if provider.id() == "conda" {
                            "POLYORCH_PROVIDER_CONDA_INSTALL_FAILED"
                        } else {
                            "POLYORCH_PROVIDER_PIXI_INSTALL_FAILED"
                        };
                        let mut tx = StateTransaction::prepare(root, key.clone(), &roots, code)?;
                        ensure_provider_roots(root, &roots, false)?;
                        let outcome = match provider.materialize_locked(&ctx) {
                            Ok(outcome) => outcome,
                            Err(error) => {
                                tx.restore()?;
                                return Err(provider_to_poly(error));
                            }
                        };
                        logs = outcome.logs;
                        if !outcome.success {
                            tx.restore()?;
                            return Err(PolyError::validation(Diagnostic::error(
                                code,
                                format!("provider {id} materialization failed"),
                            )));
                        }
                        let verified = match provider.verify_locked(&ctx) {
                            Ok(verified) => verified,
                            Err(error) => {
                                tx.restore()?;
                                return Err(provider_to_poly(error));
                            }
                        };
                        if !verified.verified {
                            tx.restore()?;
                            return Err(PolyError::validation(Diagnostic::error(
                                code,
                                format!(
                                    "environment {id} failed verification after materialization"
                                ),
                            )));
                        }
                        let mut marker = StateEntryMarker::new(
                            &key,
                            fingerprint.clone(),
                            roots.clone(),
                            outputs.clone(),
                        );
                        marker.completed_at = crate::util::now_rfc3339();
                        if let Err(error) =
                            polyorch_providers::state_roots::store_marker(root, &key, &marker, code)
                        {
                            let _ = tx.restore();
                            return Err(provider_to_poly(error));
                        }
                        if let Err(error) = tx.mark_ready_to_commit() {
                            let _ = tx.restore();
                            return Err(error);
                        }
                        tx.commit()?;
                        delta = collect_env_delta(&verified.contributions);
                        activation_digest = provider.activation_digest(&ctx);
                    }
                    delta
                }
            }
        };
        results.push(ProviderRunResult {
            id: id.clone(),
            logs,
            env_delta,
            prefix,
            activation_digest,
        });
    }
    Ok(results)
}

#[allow(dead_code)]
pub(crate) fn process_dependencies(
    root: &Path,
    config: &Config,
    platform: &str,
    mode: LockMode,
    env_results: &[ProviderRunResult],
    toolchain_override: Option<&str>,
    log_sink: Option<&ProviderLogSink>,
) -> Result<Vec<ProviderRunResult>, PolyError> {
    process_dependencies_selected(
        root,
        config,
        platform,
        mode,
        env_results,
        toolchain_override,
        None,
        log_sink,
    )
}

const LOCAL_STATE_UNRECOGNIZED_CODE: &str = "POLYORCH_LOCAL_STATE_UNRECOGNIZED";

fn state_path_exists(root: &Path, rel: &str) -> Result<bool, PolyError> {
    polyorch_core::state_fs::check_no_symlink(root, rel)?;
    Ok(fs::symlink_metadata(root.join(rel)).is_ok())
}

fn read_optional_state_file(root: &Path, rel: &str) -> Result<Option<Vec<u8>>, PolyError> {
    if !state_path_exists(root, rel)? {
        return Ok(None);
    }
    polyorch_core::state_fs::read_private_file(root, rel, 16 * 1024 * 1024).map(Some)
}

fn remove_state_path(root: &Path, rel: &str) -> Result<(), PolyError> {
    match fs::symlink_metadata(root.join(rel)) {
        Ok(meta) if meta.file_type().is_symlink() => Err(PolyError::validation(Diagnostic::error(
            polyorch_core::state_fs::UNSAFE_PATH_CODE,
            format!("refusing to remove symlink state path `{rel}`"),
        ))),
        Ok(meta) if meta.is_dir() => polyorch_core::state_fs::remove_dir_all(root, rel),
        Ok(_) => polyorch_core::state_fs::remove_file_if_exists(root, rel),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(PolyError::io("stat state path", &error)),
    }
}

fn unrecognized_state_error(
    provider: &str,
    binding: &str,
    toolchain: Option<&str>,
    roots: &[polyorch_providers::state_roots::StateRootSpec],
) -> PolyError {
    let paths: Vec<String> = roots.iter().map(|r| r.path.clone()).collect();
    PolyError::validation(
        Diagnostic::error(
            LOCAL_STATE_UNRECOGNIZED_CODE,
            format!(
                "existing local state for provider `{provider}` binding `{binding}` is unrecognized (missing ownership/completion marker)"
            ),
        )
        .with_help(
            "Move or rename the legacy state path(s), then rerun default materialization. Do not delete parent directories that contain current toolchain children.",
        )
        .with_detail(json!({
            "provider": provider,
            "binding": binding,
            "toolchain": toolchain,
            "paths": paths,
        })),
    )
}

fn frozen_missing_state_error(
    provider: &str,
    binding: &str,
    toolchain: Option<&str>,
    cause: &str,
) -> PolyError {
    PolyError::validation(
        Diagnostic::error(
            "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED",
            format!("local state for provider `{provider}` binding `{binding}` is not complete under --frozen ({cause})"),
        )
        .with_detail(json!({
            "provider": provider,
            "binding": binding,
            "toolchain": toolchain,
            "cause": cause,
        })),
    )
}

fn marker_is_complete(
    root: &Path,
    key: &StateRootKey,
    roots: &[StateRootSpec],
    fingerprint: &str,
    outputs: &[String],
) -> Result<bool, PolyError> {
    let Some(marker) = polyorch_providers::state_roots::load_marker(root, key) else {
        return Ok(false);
    };
    if !marker.validate_key(key) || marker.roots != roots {
        return Ok(false);
    }
    if marker.fingerprint != fingerprint {
        return Ok(false);
    }
    if marker.required_outputs != outputs {
        return Ok(false);
    }
    Ok(polyorch_providers::state_roots::required_outputs_present(
        root, outputs,
    ))
}

fn marker_owned(
    root: &Path,
    key: &StateRootKey,
    roots: &[StateRootSpec],
    outputs: &[String],
) -> bool {
    polyorch_providers::state_roots::marker_layout_matches(root, key, roots, outputs)
}

fn ensure_provider_roots(
    root: &Path,
    roots: &[StateRootSpec],
    create_leaves: bool,
) -> Result<(), PolyError> {
    for spec in roots {
        polyorch_core::state_fs::check_no_symlink(root, &spec.path)?;
    }
    for spec in roots {
        if !spec.path.starts_with(".polyorch/") || spec.path.contains(".tmp") {
            continue;
        }
        if let Some(parent) = Path::new(&spec.path).parent() {
            let parent = parent.to_string_lossy();
            if !parent.is_empty() && parent != "." {
                polyorch_core::state_fs::ensure_private_dir(root, &parent)?;
            }
        }
        if create_leaves && !spec.path.starts_with(".polyorch/envs/") {
            polyorch_core::state_fs::ensure_private_dir(root, &spec.path)?;
        }
    }
    Ok(())
}

fn marker_mismatch_cause(
    root: &Path,
    key: &StateRootKey,
    fingerprint: &str,
    outputs: &[String],
) -> &'static str {
    let Some(marker) = polyorch_providers::state_roots::load_marker(root, key) else {
        return "missing-marker";
    };
    if !marker.validate_key(key) {
        return "missing-marker";
    }
    if marker.fingerprint != fingerprint {
        return "fingerprint-mismatch";
    }
    if marker.required_outputs != outputs {
        return "required-output-mismatch";
    }
    if !polyorch_providers::state_roots::required_outputs_present(root, outputs) {
        return "missing-required-output";
    }
    "state-incomplete"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TxRoot {
    role: polyorch_providers::state_roots::StateRootRole,
    path: String,
    backup: Option<String>,
    existed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TxJournal {
    schema_version: u32,
    key: polyorch_providers::state_roots::StateRootKey,
    backup_dir: String,
    roots: Vec<TxRoot>,
    local_state_existed: bool,
    marker_existed: bool,
    phase: String,
}

#[derive(Debug)]
struct StateTransaction {
    root: PathBuf,
    key: polyorch_providers::state_roots::StateRootKey,
    journal: TxJournal,
    active: bool,
}

impl StateTransaction {
    fn prepare(
        root: &Path,
        key: polyorch_providers::state_roots::StateRootKey,
        all_roots: &[polyorch_providers::state_roots::StateRootSpec],
        error_code: &str,
    ) -> Result<Self, PolyError> {
        use polyorch_providers::state_roots::StateRootRole;
        let root = root.to_path_buf();
        let mut roots = Vec::new();
        let mut backup_index = 0usize;
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let suffix = key.toolchain.as_deref().unwrap_or("env");
        let backup_dir = format!(
            ".polyorch/.tmp/state-backup-{}-{}-{suffix}-{}-{nonce}",
            key.provider,
            key.binding,
            std::process::id()
        );
        for spec in all_roots {
            polyorch_core::state_fs::check_no_symlink(&root, &spec.path)?;
            let existed = fs::symlink_metadata(root.join(&spec.path)).is_ok();
            let backupable = matches!(spec.role, StateRootRole::Prefix | StateRootRole::Home);
            let backup = backupable.then(|| {
                let path = format!("{backup_dir}/root-{backup_index}");
                backup_index += 1;
                path
            });
            roots.push(TxRoot {
                role: spec.role,
                path: spec.path.clone(),
                backup,
                existed,
            });
        }
        let local_state_rel = polyorch_core::local_state::LOCAL_STATE_REL;
        let marker_rel = key.marker_rel();
        let local_state_bytes = read_optional_state_file(&root, local_state_rel)?;
        let marker_bytes = read_optional_state_file(&root, &marker_rel)?;
        polyorch_core::state_fs::ensure_private_dir(&root, ".polyorch/.tmp")?;
        polyorch_core::state_fs::ensure_private_dir(&root, &backup_dir)?;
        if let Some(bytes) = &local_state_bytes {
            polyorch_core::state_fs::write_private_file(
                &root,
                &format!("{backup_dir}/local-state.json"),
                bytes,
            )?;
        }
        if let Some(bytes) = &marker_bytes {
            polyorch_core::state_fs::write_private_file(
                &root,
                &format!("{backup_dir}/marker.json"),
                bytes,
            )?;
        }
        let journal = TxJournal {
            schema_version: 1,
            key: key.clone(),
            backup_dir: backup_dir.clone(),
            roots,
            local_state_existed: local_state_bytes.is_some(),
            marker_existed: marker_bytes.is_some(),
            phase: "backing-up".to_string(),
        };
        let mut journal_bytes = serde_json::to_vec_pretty(&journal).map_err(|error| {
            PolyError::validation(Diagnostic::error(
                error_code,
                format!("cannot serialize state transaction journal: {error}"),
            ))
        })?;
        journal_bytes.push(b'\n');
        polyorch_core::state_fs::write_private_file(&root, &key.tx_rel(), &journal_bytes)?;
        if marker_bytes.is_some() {
            polyorch_providers::state_roots::clear_marker(&root, &key);
        }
        let mut tx = Self {
            root,
            key,
            journal,
            active: true,
        };
        for index in 0..tx.journal.roots.len() {
            let Some(backup) = tx.journal.roots[index].backup.clone() else {
                continue;
            };
            if !tx.journal.roots[index].existed {
                continue;
            }
            let path = tx.journal.roots[index].path.clone();
            if let Err(error) = polyorch_core::state_fs::rename(&tx.root, &path, &backup) {
                let restore_result = tx.restore();
                return match restore_result {
                    Ok(()) => Err(error),
                    Err(restore_error) => Err(restore_error),
                };
            }
        }
        Ok(tx)
    }

    fn mark_ready_to_commit(&mut self) -> Result<(), PolyError> {
        self.journal.phase = "awaiting-commit".to_string();
        let mut bytes = serde_json::to_vec_pretty(&self.journal).map_err(|error| {
            PolyError::validation(Diagnostic::error(
                "POLYORCH_INTERNAL_IO_ERROR",
                format!("cannot serialize state transaction journal: {error}"),
            ))
        })?;
        bytes.push(b'\n');
        polyorch_core::state_fs::write_private_file(&self.root, &self.key.tx_rel(), &bytes)
    }

    fn backup_roots(&self) -> Vec<(polyorch_providers::state_roots::StateRootRole, String)> {
        self.journal
            .roots
            .iter()
            .filter_map(|root| {
                if root.existed {
                    root.backup
                        .as_ref()
                        .map(|backup| (root.role, backup.clone()))
                } else {
                    None
                }
            })
            .collect()
    }

    fn restore(&mut self) -> Result<(), PolyError> {
        if !self.active {
            return Ok(());
        }
        let root = self.root.clone();
        for item in &self.journal.roots {
            let Some(backup) = &item.backup else {
                continue;
            };
            if item.existed {
                if state_path_exists(&root, backup)? {
                    if state_path_exists(&root, &item.path)? {
                        remove_state_path(&root, &item.path)?;
                    }
                    polyorch_core::state_fs::rename(&root, backup, &item.path)?;
                }
            } else if state_path_exists(&root, &item.path)? {
                remove_state_path(&root, &item.path)?;
            }
        }
        let backup_dir = &self.journal.backup_dir;
        if self.journal.local_state_existed {
            if let Some(bytes) =
                read_optional_state_file(&root, &format!("{backup_dir}/local-state.json"))?
            {
                polyorch_core::state_fs::write_private_file(
                    &root,
                    polyorch_core::local_state::LOCAL_STATE_REL,
                    &bytes,
                )?;
            }
        } else {
            let _ = polyorch_core::state_fs::remove_file_if_exists(
                &root,
                polyorch_core::local_state::LOCAL_STATE_REL,
            );
        }
        let marker_rel = self.key.marker_rel();
        if self.journal.marker_existed {
            if let Some(bytes) =
                read_optional_state_file(&root, &format!("{backup_dir}/marker.json"))?
            {
                polyorch_core::state_fs::write_private_file(&root, &marker_rel, &bytes)?;
            }
        } else {
            polyorch_providers::state_roots::clear_marker(&root, &self.key);
        }
        let _ = polyorch_core::state_fs::remove_file_if_exists(&root, &self.key.tx_rel());
        if state_path_exists(&root, backup_dir)? {
            polyorch_core::state_fs::remove_dir_all(&root, backup_dir)?;
        }
        self.active = false;
        Ok(())
    }

    fn commit(&mut self) -> Result<(), PolyError> {
        if !self.active {
            return Ok(());
        }
        let root = self.root.clone();
        let backup_dir = self.journal.backup_dir.clone();
        polyorch_core::state_fs::remove_file_if_exists(&root, &self.key.tx_rel())?;
        self.active = false;
        if state_path_exists(&root, &backup_dir)? {
            polyorch_core::state_fs::remove_dir_all(&root, &backup_dir)?;
        }
        Ok(())
    }
}

impl Drop for StateTransaction {
    fn drop(&mut self) {
        if self.active {
            let _ = self.restore();
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct RecoveryOutcome {
    pub provider: String,
    pub binding: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toolchain: Option<String>,
    pub restored: bool,
}

/// Recover interrupted state transactions and reap orphan temp entries.
/// Mutating startup only; read-only commands never call this.
pub(crate) fn recover_pending_transactions(root: &Path) -> Result<Vec<RecoveryOutcome>, PolyError> {
    polyorch_core::state_fs::check_no_symlink(root, ".polyorch")?;
    let tmp_rel = ".polyorch/.tmp";
    if !state_path_exists(root, tmp_rel)? {
        return Ok(Vec::new());
    }
    let tmp = root.join(tmp_rel);
    let mut names: Vec<String> = fs::read_dir(&tmp)
        .map_err(|error| PolyError::io("read state tmp directory", &error))?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let mut outcomes = Vec::new();
    for name in &names {
        if !(name.starts_with("tx-") && name.ends_with(".json")) {
            continue;
        }
        let rel = format!("{tmp_rel}/{name}");
        let bytes = polyorch_core::state_fs::read_private_file(root, &rel, 4 * 1024 * 1024)?;
        let journal: TxJournal = serde_json::from_slice(&bytes).map_err(|error| {
            PolyError::validation(Diagnostic::error(
                "POLYORCH_INTERNAL_IO_ERROR",
                format!("state transaction journal `{rel}` is invalid: {error}"),
            ))
        })?;
        let journal_roots: Vec<polyorch_providers::state_roots::StateRootSpec> = journal
            .roots
            .iter()
            .map(|item| {
                polyorch_providers::state_roots::StateRootSpec::new(item.role, item.path.clone())
            })
            .collect();
        let committed = journal.phase == "awaiting-commit"
            && polyorch_providers::state_roots::load_marker(root, &journal.key).is_some_and(
                |marker| {
                    marker.validate_key(&journal.key)
                        && marker.roots == journal_roots
                        && polyorch_providers::state_roots::required_outputs_present(
                            root,
                            &marker.required_outputs,
                        )
                },
            );
        let key = journal.key.clone();
        let backup_dir = journal.backup_dir.clone();
        if committed {
            let _ = polyorch_core::state_fs::remove_file_if_exists(root, &key.tx_rel());
            if state_path_exists(root, &backup_dir)? {
                polyorch_core::state_fs::remove_dir_all(root, &backup_dir)?;
            }
            outcomes.push(RecoveryOutcome {
                provider: key.provider,
                binding: key.binding,
                toolchain: key.toolchain,
                restored: false,
            });
            continue;
        }
        let mut tx = StateTransaction {
            root: root.to_path_buf(),
            key,
            journal,
            active: true,
        };
        tx.restore()?;
        outcomes.push(RecoveryOutcome {
            provider: tx.key.provider.clone(),
            binding: tx.key.binding.clone(),
            toolchain: tx.key.toolchain.clone(),
            restored: true,
        });
    }
    // Anything left under .polyorch/.tmp is an orphan scratch entry (owner-locked startup).
    if state_path_exists(root, tmp_rel)? {
        let mut leftovers: Vec<String> = fs::read_dir(root.join(tmp_rel))
            .map_err(|error| PolyError::io("read state tmp directory", &error))?
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        leftovers.sort();
        for name in leftovers {
            remove_state_path(root, &format!("{tmp_rel}/{name}"))?;
        }
    }
    Ok(outcomes)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn process_dependencies_selected(
    root: &Path,
    config: &Config,
    platform: &str,
    mode: LockMode,
    env_results: &[ProviderRunResult],
    toolchain_override: Option<&str>,
    only: Option<&[String]>,
    log_sink: Option<&ProviderLogSink>,
) -> Result<Vec<ProviderRunResult>, PolyError> {
    if !mode.is_frozen() {
        let _ = recover_pending_transactions(root)?;
    }
    let mut results = Vec::new();
    for (id, binding) in &config.deps {
        if let Some(ids) = only {
            if !ids.iter().any(|selected| selected == id) {
                continue;
            }
        }
        let toolchain_id = config
            .resolve_dep_toolchain(id, toolchain_override)
            .map_err(config_err)?;
        let tool_source = config
            .resolve_dep_tool_source(id, toolchain_override)
            .map_err(config_err)?;
        let effective_toolchain = toolchain_id.clone().unwrap_or_else(|| "system".to_string());
        let mut ctx =
            provider_context(root, platform, mode).with_toolchain_id(effective_toolchain.clone());
        let mut managed_path: Option<PathBuf> = None;
        if let Some(toolchain) = &toolchain_id {
            let env_result = env_results.iter().find(|r| &r.id == toolchain).ok_or_else(|| {
                PolyError::validation(
                    Diagnostic::error(
                        "POLYORCH_TOOL_MISSING",
                        format!(
                            "dependency `{id}` toolchain env `{toolchain}` was not materialized"
                        ),
                    )
                    .with_help(format!(
                        "Run `polyorch env install --env {toolchain}` or use a toolchain binding that is active for this invocation."
                    ))
                    .with_detail(json!({
                        "provider": binding.provider,
                        "toolchain": toolchain,
                        "reason": "toolchain-env-not-materialized",
                    })),
                )
            })?;
            let env_delta_text = env_result
                .env_delta
                .iter()
                .map(|(key, value)| format!("{key}={value}\n"))
                .collect::<String>();
            let activation_digest = env_result.activation_digest.clone().unwrap_or_default();
            let env_fingerprint = format!("{env_delta_text}activation:{activation_digest}\n");
            ctx = provider_context_with_env(root, platform, mode, &env_result.env_delta)
                .with_toolchain_id(effective_toolchain.clone())
                .with_env_fingerprint(polyorch_core::digest::digest_bytes(
                    env_fingerprint.as_bytes(),
                ));
        }
        if let Some(sink) = log_sink {
            ctx = ctx.with_log_sink(sink.clone());
        }
        match tool_source {
            "system" => ctx = ctx.with_tool_source(ProviderToolSource::System),
            "toolchain" => {
                let Some(toolchain) = &toolchain_id else {
                    return Err(PolyError::validation(Diagnostic::error(
                        "POLYORCH_CONFIG_INVALID_VALUE",
                        format!("deps.{id}.tool = toolchain requires a toolchain env binding"),
                    )));
                };
                ctx = ctx.with_tool_source(ProviderToolSource::Toolchain {
                    binding: toolchain.clone(),
                });
            }
            "managed" => {
                let version = binding.tool_version.as_deref().ok_or_else(|| {
                    PolyError::validation(Diagnostic::error(
                        "POLYORCH_CONFIG_INVALID_VALUE",
                        format!("deps.{id}.tool = managed requires tool_version"),
                    ))
                })?;
                let cache = crate::tool::cache_root()?;
                let catalog = crate::tool::builtin_catalog();
                let tool_mode = match mode {
                    LockMode::Default => crate::tool::ToolMode::Default,
                    LockMode::Locked => crate::tool::ToolMode::Locked,
                    LockMode::Frozen => crate::tool::ToolMode::Frozen,
                };
                let path = crate::tool::ensure_managed_tool(
                    &cache,
                    &catalog,
                    &binding.provider,
                    version,
                    tool_mode,
                )?;
                managed_path = Some(path.clone());
                ctx = ctx.with_tool_source(ProviderToolSource::Managed {
                    path,
                    version: version.to_string(),
                });
            }
            _ => {
                return Err(PolyError::validation(Diagnostic::error(
                    "POLYORCH_CONFIG_INVALID_VALUE",
                    format!("deps.{id}.tool has unsupported source `{tool_source}`"),
                )));
            }
        }
        let provider = make_dependency_provider(id, binding)?;
        let probe = provider.probe_readonly(&ctx).map_err(provider_to_poly)?;
        polyorch_providers::merge_contributions(&probe.contributions).map_err(provider_to_poly)?;
        let key = StateRootKey::deps(&binding.provider, id, &effective_toolchain);
        let fingerprint = provider
            .completion_fingerprint(&ctx)
            .map_err(provider_to_poly)?;
        let roots = provider.state_roots(&ctx);
        let outputs = provider.required_outputs(&ctx);
        for spec in &roots {
            polyorch_core::state_fs::check_no_symlink(root, &spec.path)?;
        }
        for output in &outputs {
            polyorch_core::state_fs::check_no_symlink(root, output)?;
        }
        let live_exists = roots
            .iter()
            .filter(|spec| matches!(spec.role, StateRootRole::Prefix | StateRootRole::Home))
            .any(|spec| fs::symlink_metadata(root.join(&spec.path)).is_ok());
        let marker_ok = marker_owned(root, &key, &roots, &outputs);
        let mut logs = String::new();
        let contributions = match mode {
            LockMode::Frozen => {
                if live_exists && !marker_ok {
                    return Err(unrecognized_state_error(
                        &binding.provider,
                        id,
                        Some(&effective_toolchain),
                        &roots,
                    ));
                }
                if !marker_is_complete(root, &key, &roots, &fingerprint, &outputs)? {
                    let cause = marker_mismatch_cause(root, &key, &fingerprint, &outputs);
                    return Err(frozen_missing_state_error(
                        &binding.provider,
                        id,
                        Some(&effective_toolchain),
                        cause,
                    ));
                }
                let verified = provider.verify_locked(&ctx).map_err(provider_to_poly)?;
                if !verified.verified {
                    return Err(PolyError::validation(Diagnostic::error(
                        "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED",
                        format!("dependency {id} failed verification under --frozen"),
                    )));
                }
                verified.contributions
            }
            LockMode::Default | LockMode::Locked => {
                if live_exists && !marker_ok {
                    return Err(unrecognized_state_error(
                        &binding.provider,
                        id,
                        Some(&effective_toolchain),
                        &roots,
                    ));
                }
                let complete = marker_is_complete(root, &key, &roots, &fingerprint, &outputs)?;
                let mut reused = false;
                let mut contributions = Vec::new();
                if complete {
                    if let Ok(verified) = provider.verify_locked(&ctx) {
                        if verified.verified {
                            logs = format!("reused complete dependency state for `{id}`\n");
                            contributions = verified.contributions;
                            reused = true;
                        }
                    }
                }
                if !reused {
                    provider.preflight_rebuild(&ctx).map_err(provider_to_poly)?;
                    let verify_code = if binding.provider == "vcpkg" {
                        "POLYORCH_PROVIDER_VCPKG_VERIFY_FAILED"
                    } else {
                        "POLYORCH_PROVIDER_CONAN_VERIFY_FAILED"
                    };
                    let mut tx = StateTransaction::prepare(
                        root,
                        key.clone(),
                        &roots,
                        "POLYORCH_INTERNAL_IO_ERROR",
                    )?;
                    if let Err(error) = ensure_provider_roots(root, &roots, true).and_then(|()| {
                        provider
                            .after_state_backup(&ctx, root, &tx.backup_roots())
                            .map_err(provider_to_poly)
                    }) {
                        let _ = tx.restore();
                        return Err(error);
                    }
                    let outcome = match provider.materialize_locked(&ctx) {
                        Ok(outcome) => outcome,
                        Err(error) => {
                            tx.restore()?;
                            return Err(provider_to_poly(error));
                        }
                    };
                    logs = outcome.logs;
                    if !outcome.success {
                        tx.restore()?;
                        return Err(PolyError::validation(Diagnostic::error(
                            "POLYORCH_PROVIDER_NATIVE_FILE_MUTATED",
                            format!("dependency {id} materialization failed"),
                        )));
                    }
                    let verified = match provider.verify_locked(&ctx) {
                        Ok(verified) => verified,
                        Err(error) => {
                            tx.restore()?;
                            return Err(provider_to_poly(error));
                        }
                    };
                    if !verified.verified {
                        tx.restore()?;
                        return Err(PolyError::validation(Diagnostic::error(
                            "POLYORCH_PROVIDER_NATIVE_FILE_MUTATED",
                            format!("dependency {id} failed verification after materialization"),
                        )));
                    }
                    let mut marker = StateEntryMarker::new(
                        &key,
                        fingerprint.clone(),
                        roots.clone(),
                        outputs.clone(),
                    );
                    marker.completed_at = crate::util::now_rfc3339();
                    if let Err(error) = polyorch_providers::state_roots::store_marker(
                        root,
                        &key,
                        &marker,
                        verify_code,
                    ) {
                        let _ = tx.restore();
                        return Err(provider_to_poly(error));
                    }
                    if let Err(error) = tx.mark_ready_to_commit() {
                        let _ = tx.restore();
                        return Err(error);
                    }
                    tx.commit()?;
                    contributions = verified.contributions;
                }
                contributions
            }
        };
        let merged =
            polyorch_providers::merge_contributions(&contributions).map_err(provider_to_poly)?;
        let mut env_delta = merged.env.clone();
        if let Some(toolchain) = merged.toolchain_files.first() {
            env_delta.insert(
                "CMAKE_TOOLCHAIN_FILE".into(),
                root.join(toolchain).to_string_lossy().into_owned(),
            );
        }
        if !merged.prefixes.is_empty() {
            let mut paths: Vec<String> = merged
                .prefixes
                .iter()
                .map(|prefix| root.join(prefix).to_string_lossy().into_owned())
                .collect();
            paths.sort();
            env_delta.insert("CMAKE_PREFIX_PATH".into(), paths.join(";"));
        }
        let prefix = match binding.provider.as_str() {
            "vcpkg" | "conan" => Some(root.join(
                polyorch_providers::dependency::dependency_prefix_rel(
                    &binding.provider,
                    id,
                    &effective_toolchain,
                ),
            )),
            _ => None,
        };
        if mode != LockMode::Frozen {
            let tool_path = if tool_source == "managed" {
                managed_path
            } else if tool_source == "toolchain" {
                ctx.env
                    .get("PATH")
                    .and_then(|path| find_program_on_path(&binding.provider, path))
            } else {
                env::var("PATH")
                    .ok()
                    .and_then(|path| find_program_on_path(&binding.provider, &path))
            };
            let record = json!({
                "id": id,
                "provider": binding.provider,
                "toolSource": tool_source,
                "toolchain": effective_toolchain,
                "toolVersion": binding.tool_version,
                "path": tool_path.map(|path| path.to_string_lossy().into_owned()),
                "updatedAt": crate::util::now_rfc3339(),
            });
            write_local_state_dep_tool(root, platform, record)?;
        }
        results.push(ProviderRunResult {
            id: id.clone(),
            logs,
            env_delta,
            prefix,
            activation_digest: None,
        });
    }
    Ok(results)
}

pub(crate) fn provider_status(
    config: &Config,
    platform: &str,
    mode: LockMode,
    results: &[ProviderRunResult],
    dependency_results: &[ProviderRunResult],
) -> ProviderStatus {
    let mut status = ProviderStatus::default()
        .for_platform(platform)
        .requiring_network(false);
    for (id, binding) in &config.env {
        let Some(result) = results.iter().find(|r| &r.id == id) else {
            continue;
        };
        let locked = binding.provider != "system";
        status = status.with_selection(ProviderSelection::new(
            ProviderKind::Env,
            id.clone(),
            locked,
        ));
        if locked {
            let materialized = if mode.is_frozen() {
                true
            } else {
                result.prefix.as_ref().map(|p| p.is_dir()).unwrap_or(true)
            };
            if materialized {
                let mut availability = EnvironmentAvailability::materialized(id.clone());
                if let Some(prefix) = &result.prefix {
                    availability = availability.with_path(prefix.to_string_lossy().into_owned());
                }
                status = status.with_environment(availability);
            }
        }
    }
    for id in config.deps.keys() {
        let Some(result) = dependency_results.iter().find(|r| &r.id == id) else {
            continue;
        };
        status =
            status.with_selection(ProviderSelection::new(ProviderKind::Deps, id.clone(), true));
        let mut availability = EnvironmentAvailability::materialized(id.clone());
        if let Some(prefix) = &result.prefix {
            availability = availability.with_path(prefix.to_string_lossy().into_owned());
        }
        status = status.with_environment(availability);
    }
    for id in config.exec.keys() {
        status =
            status.with_selection(ProviderSelection::new(ProviderKind::Exec, id.clone(), true));
    }
    status = status.with_tool(
        ToolAvailability::present("quickjs").with_version(polyorch_lock::QUICKJS_VERSION),
    );
    status
}

pub(crate) fn validate_platform(platform: &str) -> Result<(), PolyError> {
    if !is_canonical_platform(platform) {
        return Err(PolyError::validation(Diagnostic::error(
            "POLYORCH_CONFIG_UNKNOWN_PLATFORM",
            format!("unknown platform id {platform:?}"),
        )));
    }
    Ok(())
}

/// Adapter-declared default action prerequisites (same-target edges) from the
/// shared config metadata. Process adapters only receive a default edge when
/// their manifest declares both verbs.
fn adapter_action_dependencies(
    root: &Path,
    target: &polyorch_config::Target,
    verb: &str,
) -> Vec<String> {
    let defaults =
        polyorch_config::action_meta::adapter_default_prerequisites(&target.adapter, verb);
    if defaults.is_empty() {
        return Vec::new();
    }
    if target.adapter == "process" {
        let Ok(manifest) = polyorch_adapters::ProcessManifest::load(&root.join(&target.manifest))
        else {
            return Vec::new();
        };
        let verbs = manifest.verbs();
        return defaults
            .iter()
            .filter(|dep| {
                polyorch_adapters::Verb::parse(dep)
                    .map(|parsed| verbs.contains(&parsed))
                    .unwrap_or(false)
            })
            .map(|dep| (*dep).to_string())
            .collect();
    }
    defaults.iter().map(|dep| (*dep).to_string()).collect()
}

/// Compute same-target prerequisite action ids from config overrides and shared adapter defaults.
pub(crate) fn target_action_dependencies(
    root: &Path,
    config: &Config,
    target_id: &str,
    action: &str,
) -> Vec<String> {
    let Some(target) = config.targets.get(target_id) else {
        return Vec::new();
    };
    let mut deps = Vec::new();
    let binding = target.actions.get(action);
    let decl_id = binding.and_then(|b| b.action.as_deref()).or_else(|| {
        if config.actions.contains_key(action) {
            Some(action)
        } else {
            None
        }
    });
    let overridden = !polyorch_config::action_meta::is_standard_verb(action)
        || binding.and_then(|b| b.action.as_ref()).is_some();
    if overridden {
        if let Some(decl_id) = decl_id {
            if let Some(decl) = config.actions.get(decl_id) {
                deps.extend(decl.requires.iter().cloned());
            }
        }
    } else {
        deps.extend(adapter_action_dependencies(root, target, action));
    }
    if let Some(binding) = binding {
        deps.extend(binding.requires.iter().cloned());
    }
    deps.sort();
    deps.dedup();
    deps
}

/// Build the plan and ensure native tasks carry an explicit target-verb dependency node.
pub(crate) fn build_plan_with_native_deps(
    root: &Path,
    config: &Config,
    platform: &str,
    selector: &str,
) -> Result<polyorch_core::graph::Plan, PolyError> {
    let mut plan = graph::build_plan(config, platform, selector)?;
    // Expand declared action prerequisites (configure/build/test/... edges).
    let mut queue: Vec<(String, String)> = plan
        .nodes
        .iter()
        .filter_map(|node| {
            Some((
                node.target.clone()?,
                node.verb.clone().unwrap_or_else(|| "build".into()),
            ))
        })
        .collect();
    let mut seen: BTreeSet<(String, String)> = queue.iter().cloned().collect();
    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    while let Some((target_id, action)) = queue.pop() {
        let node_id = format!("target:{target_id}#{action}");
        for dep_action in target_action_dependencies(root, config, &target_id, &action) {
            let dep_id = format!("target:{target_id}#{dep_action}");
            edges
                .entry(node_id.clone())
                .or_default()
                .insert(dep_id.clone());
            if !plan.nodes.iter().any(|n| n.id == dep_id)
                && seen.insert((target_id.clone(), dep_action.clone()))
            {
                if let Ok(sub) = graph::build_plan(config, platform, &dep_id) {
                    for sub_node in sub.nodes {
                        if !plan.nodes.iter().any(|n| n.id == sub_node.id) {
                            plan.nodes.push(sub_node);
                        }
                    }
                }
                queue.push((target_id.clone(), dep_action));
            }
        }
    }
    for (node_id, deps) in edges {
        if let Some(node) = plan.nodes.iter_mut().find(|n| n.id == node_id) {
            for dep in deps {
                if !node.dependencies.contains(&dep) {
                    node.dependencies.push(dep);
                }
            }
            node.dependencies.sort();
            node.dependencies.dedup();
        }
    }
    // Collect missing target-verb subplans until fixed point.
    let mut changed = true;
    while changed {
        changed = false;
        let mut additions: Vec<polyorch_core::graph::Plan> = Vec::new();
        let mut extra_deps: Vec<(String, String)> = Vec::new();
        for node in &plan.nodes {
            if node.task.is_none() || node.kind != "native" {
                continue;
            }
            let Some(task_id) = &node.task else { continue };
            let Some(task) = config.tasks.get(task_id) else {
                continue;
            };
            if task.kind != TaskKind::Native {
                continue;
            }
            let (Some(target), Some(verb)) = (task.target.as_deref(), task.verb.as_deref()) else {
                continue;
            };
            let dep_id = format!("target:{target}#{verb}");
            if node.dependencies.iter().any(|d| d == &dep_id)
                || plan.nodes.iter().any(|n| n.id == dep_id)
            {
                continue;
            }
            let sub_selector = dep_id.clone();
            if let Ok(sub) = graph::build_plan(config, platform, &sub_selector) {
                let mut merged_at_least_one = false;
                for sub_node in &sub.nodes {
                    if !plan.nodes.iter().any(|n| n.id == sub_node.id)
                        && !additions.iter().any(|p: &polyorch_core::graph::Plan| {
                            p.nodes.iter().any(|n| n.id == sub_node.id)
                        })
                    {
                        merged_at_least_one = true;
                    }
                }
                if merged_at_least_one || !sub.nodes.is_empty() {
                    additions.push(sub);
                }
                extra_deps.push((node.id.clone(), dep_id));
                changed = true;
            }
        }
        for sub in additions {
            for sub_node in sub.nodes {
                if !plan.nodes.iter().any(|n| n.id == sub_node.id) {
                    plan.nodes.push(sub_node);
                }
            }
        }
        if !extra_deps.is_empty() {
            for (node_id, dep_id) in extra_deps {
                if let Some(node) = plan.nodes.iter_mut().find(|n| n.id == node_id) {
                    if !node.dependencies.contains(&dep_id) {
                        node.dependencies.push(dep_id.clone());
                        node.dependencies.sort();
                        node.dependencies.dedup();
                    }
                }
            }
        }
    }
    // Propagate skipped dependencies and reorder deterministically.
    let skipped_reasons: BTreeMap<String, Option<String>> = plan
        .nodes
        .iter()
        .map(|n| (n.id.clone(), n.skip_reason.clone()))
        .collect();
    for node in &mut plan.nodes {
        if node.skipped {
            continue;
        }
        for dep in &node.dependencies {
            if let Some(Some(reason)) = skipped_reasons.get(dep) {
                node.skipped = true;
                node.skip_reason = Some(format!(
                    "dependency {dep} skipped on platform {platform}: {reason}"
                ));
                break;
            }
        }
    }
    let nodes_by_id: BTreeMap<String, polyorch_core::graph::PlanNode> = plan
        .nodes
        .iter()
        .map(|n| (n.id.clone(), n.clone()))
        .collect();
    let mut indegree: BTreeMap<String, usize> = BTreeMap::new();
    let mut dependents: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, node) in &nodes_by_id {
        indegree.insert(id.clone(), 0);
        for dep in &node.dependencies {
            if nodes_by_id.contains_key(dep) {
                *indegree.get_mut(id).unwrap() += 1;
                dependents.entry(dep.clone()).or_default().push(id.clone());
            }
        }
    }
    let mut ready: BTreeSet<String> = indegree
        .iter()
        .filter(|(_, &deg)| deg == 0)
        .map(|(id, _)| id.clone())
        .collect();
    let mut ordered = Vec::with_capacity(nodes_by_id.len());
    while let Some(id) = ready.iter().next().cloned() {
        ready.remove(&id);
        if let Some(node) = nodes_by_id.get(&id) {
            ordered.push(node.clone());
        }
        if let Some(list) = dependents.get(&id) {
            for dep in list {
                if let Some(deg) = indegree.get_mut(dep) {
                    *deg = deg.saturating_sub(1);
                    if *deg == 0 {
                        ready.insert(dep.clone());
                    }
                }
            }
        }
    }
    if ordered.len() != nodes_by_id.len() {
        return Err(PolyError::validation(Diagnostic::error(
            "POLYORCH_CONFIG_ACTION_CYCLE",
            format!(
                "expanded action prerequisite graph for selector `{selector}` contains a cycle"
            ),
        )));
    }
    plan.nodes = ordered;
    let plan_bytes = serde_json::to_vec(&plan).unwrap_or_default();
    plan.plan_digest = Some(polyorch_core::digest::digest_bytes(&plan_bytes));
    Ok(plan)
}
