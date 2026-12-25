//! Locked/frozen mode policies, dev-override detection types, and lock checks.

use crate::error::{codes, lock_error};
use crate::jcs::jcs;
use crate::model::{Lockfile, PlatformLock, ProviderLock, Providers};
use crate::portable::validate_portable;
use polyorch_core::diag::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

/// Honest execution tiers from DESIGN §4.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Mode {
    #[default]
    Default,
    Locked,
    Frozen,
}

impl Mode {
    pub const fn is_locked(self) -> bool {
        matches!(self, Self::Locked | Self::Frozen)
    }

    pub const fn is_frozen(self) -> bool {
        matches!(self, Self::Frozen)
    }

    pub const fn requires_lock_match(self) -> bool {
        self.is_locked()
    }

    /// Only default mode may write or refresh `polyorch.lock`.
    pub const fn allows_lock_write(self) -> bool {
        matches!(self, Self::Default)
    }

    /// Default and locked may materialize locked environments; frozen never does.
    pub const fn allows_materialize(self) -> bool {
        matches!(self, Self::Default | Self::Locked)
    }

    /// Frozen forbids all network access; locked may download locked packages via providers.
    pub const fn allows_network(self) -> bool {
        matches!(self, Self::Default | Self::Locked)
    }

    /// No implicit tool-binary download/install under locked/frozen.
    pub const fn allows_tool_install(self) -> bool {
        matches!(self, Self::Default)
    }

    pub const fn allows_dev_override(self) -> bool {
        matches!(self, Self::Default)
    }
}

/// Where a dev override came from (precedence: CLI > env > local file).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DevOverrideSource {
    Cli,
    Env,
    LocalFile,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevOverride {
    pub source: DevOverrideSource,
    pub path: String,
}

impl DevOverride {
    pub fn new(source: DevOverrideSource, path: impl Into<String>) -> Self {
        Self {
            source,
            path: path.into(),
        }
    }

    pub fn cli(path: impl Into<String>) -> Self {
        Self::new(DevOverrideSource::Cli, path)
    }

    pub fn env(path: impl Into<String>) -> Self {
        Self::new(DevOverrideSource::Env, path)
    }

    pub fn local_file(path: impl Into<String>) -> Self {
        Self::new(DevOverrideSource::LocalFile, path)
    }
}

/// Resolve dev override precedence without reading files (caller parses local TOML).
pub fn resolve_dev_override(
    cli: Option<&str>,
    env: Option<&str>,
    local_file: Option<&str>,
) -> Option<DevOverride> {
    if let Some(path) = cli.filter(|value| !value.is_empty()) {
        return Some(DevOverride::cli(path));
    }
    if let Some(path) = env.filter(|value| !value.is_empty()) {
        return Some(DevOverride::env(path));
    }
    local_file
        .filter(|value| !value.is_empty())
        .map(DevOverride::local_file)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    Env,
    Deps,
    Exec,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderSelection {
    pub kind: ProviderKind,
    pub id: String,
    pub locked: bool,
}

impl ProviderSelection {
    pub fn new(kind: ProviderKind, id: impl Into<String>, locked: bool) -> Self {
        Self {
            kind,
            id: id.into(),
            locked,
        }
    }
}

/// Local host observation for a tool (never stored in the portable lock).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolAvailability {
    pub name: String,
    pub present: bool,
    pub verified: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl ToolAvailability {
    pub fn present(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            present: true,
            verified: true,
            version: None,
            path: None,
        }
    }

    pub fn missing(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            present: false,
            verified: false,
            version: None,
            path: None,
        }
    }

    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        self.version = Some(version.into());
        self
    }

    pub fn with_path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }
}

/// Local materialization observation for an environment (never in the portable lock).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvironmentAvailability {
    pub id: String,
    pub materialized: bool,
    pub verified: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl EnvironmentAvailability {
    pub fn materialized(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            materialized: true,
            verified: true,
            path: None,
        }
    }

    pub fn missing(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            materialized: false,
            verified: false,
            path: None,
        }
    }

    pub fn with_path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }
}

/// Runtime provider/tool/environment observations supplied by the CLI/providers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderStatus {
    /// Selected platform slice; when absent all slices in the lock are checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default)]
    pub selections: Vec<ProviderSelection>,
    #[serde(default)]
    pub tools: Vec<ToolAvailability>,
    #[serde(default)]
    pub environments: Vec<EnvironmentAvailability>,
    #[serde(default)]
    pub network_required: bool,
    #[serde(default)]
    pub system_substitution: bool,
}

impl ProviderStatus {
    pub fn for_platform(mut self, platform: impl Into<String>) -> Self {
        self.platform = Some(platform.into());
        self
    }

    pub fn with_selection(mut self, selection: ProviderSelection) -> Self {
        self.selections.push(selection);
        self
    }

    pub fn with_tool(mut self, tool: ToolAvailability) -> Self {
        self.tools.push(tool);
        self
    }

    pub fn with_environment(mut self, environment: EnvironmentAvailability) -> Self {
        self.environments.push(environment);
        self
    }

    pub fn requiring_network(mut self, required: bool) -> Self {
        self.network_required = required;
        self
    }

    pub fn with_system_substitution(mut self) -> Self {
        self.system_substitution = true;
        self
    }
}

/// A type that can yield a resolution projection (a `Lockfile` or raw JSON value).
pub trait ProjectionSource {
    fn projection_value(&self) -> Value;
}

impl ProjectionSource for Lockfile {
    fn projection_value(&self) -> Value {
        self.resolution_projection()
    }
}

impl ProjectionSource for Value {
    fn projection_value(&self) -> Value {
        strip_generated_by(self.clone())
    }
}

fn strip_generated_by(mut value: Value) -> Value {
    if let Value::Object(map) = &mut value {
        map.remove("generatedBy");
    }
    value
}

/// Canonical identity of a raw lock/projection value (ignoring top-level generatedBy).
pub fn canonical_identity_of_projection(value: &Value) -> String {
    jcs(&strip_generated_by(value.clone()))
}

fn compare_expected<E: ProjectionSource + ?Sized>(
    lock: &Lockfile,
    expected_projection: &E,
) -> Result<()> {
    let actual = lock.resolution_projection();
    let expected = expected_projection.projection_value();
    if jcs(&actual) == jcs(&expected) {
        return Ok(());
    }
    compare_projection_fields(&actual, &expected)
}

/// Strictly compare the lock's resolution projection with expected, granular diagnostics.
pub fn verify_projection<E: ProjectionSource + ?Sized>(
    lock: &Lockfile,
    expected_projection: &E,
) -> Result<()> {
    validate_portable(lock)?;
    compare_expected(lock, expected_projection)
}

/// Verify lock identity: default validates portability only (may rewrite); locked/frozen
/// require the resolution projection to match exactly.
pub fn verify_lock<E: ProjectionSource + ?Sized>(
    lock: &Lockfile,
    expected_projection: &E,
    mode: Mode,
) -> Result<()> {
    validate_portable(lock)?;
    if mode.requires_lock_match() {
        compare_expected(lock, expected_projection)?;
    }
    Ok(())
}

/// Check mode rules: default allows drift/writes/dev overrides; locked enforces lock match
/// and rejects system substitution/dev overrides; frozen additionally rejects network,
/// non-verifiable providers, missing tools, and unmaterialized environments.
pub fn check_mode<E: ProjectionSource + ?Sized>(
    lock: &Lockfile,
    expected_projection: &E,
    mode: Mode,
    provider_status: &ProviderStatus,
    dev_override: Option<&DevOverride>,
) -> Result<()> {
    validate_portable(lock)?;
    if !mode.requires_lock_match() {
        return Ok(());
    }
    if let Some(dev_override) = dev_override {
        return Err(lock_error(
            codes::FROZEN_DEV_OVERRIDE_REJECTED,
            format!(
                "dev override ({:?}) from {:?} is not allowed under --locked/--frozen",
                dev_override.path, dev_override.source
            ),
        ));
    }
    compare_expected(lock, expected_projection)?;
    check_provider_mode(lock, mode, provider_status)
}

fn check_provider_mode(lock: &Lockfile, mode: Mode, status: &ProviderStatus) -> Result<()> {
    if status.system_substitution {
        return Err(system_substitution_error(
            "provider status reports a system provider substitution",
        ));
    }
    let selected: Vec<(&String, &PlatformLock)> = match &status.platform {
        Some(platform_id) => {
            let platform = lock.platforms.get(platform_id).ok_or_else(|| {
                lock_error(
                    codes::LOCK_MISMATCH,
                    format!("lockfile has no platform slice {platform_id:?}"),
                )
            })?;
            vec![(platform_id, platform)]
        }
        None => lock.platforms.iter().collect(),
    };
    for (platform_id, platform) in selected {
        check_selections(platform_id, platform, status)?;
        if mode.is_frozen() {
            if status.network_required {
                return Err(lock_error(
                    codes::FROZEN_NETWORK_FORBIDDEN,
                    "operation requires network access under --frozen",
                ));
            }
            check_frozen_providers(platform_id, platform, status)?;
            check_frozen_tools(platform_id, platform, status)?;
            check_frozen_environments(platform_id, platform, status)?;
        }
    }
    Ok(())
}

fn check_selections(
    platform_id: &str,
    platform: &PlatformLock,
    status: &ProviderStatus,
) -> Result<()> {
    for selection in &status.selections {
        let providers = providers_for(&platform.providers, selection.kind);
        match providers
            .iter()
            .find(|provider| provider.id == selection.id)
        {
            Some(locked) => {
                if locked.locked != selection.locked {
                    if selection.id == "system" && locked.locked && !selection.locked {
                        return Err(system_substitution_error(format!(
                            "platform {platform_id} silently substituted system for locked provider {} ({:?})",
                            selection.id, selection.kind
                        )));
                    }
                    return Err(lock_error(
                        codes::LOCK_PROVIDER_MISMATCH,
                        format!(
                            "platform {platform_id} provider {} ({:?}) locked state differs from lock",
                            selection.id, selection.kind
                        ),
                    ));
                }
            }
            None => {
                if selection.id == "system"
                    || providers.iter().any(|provider| provider.locked)
                    || !selection.locked
                {
                    return Err(system_substitution_error(format!(
                        "platform {platform_id} selected provider {} ({:?}) is not in the portable lock",
                        selection.id, selection.kind
                    )));
                }
                return Err(lock_error(
                    codes::LOCK_PROVIDER_MISMATCH,
                    format!(
                        "platform {platform_id} selected provider {} ({:?}) is not in the portable lock",
                        selection.id, selection.kind
                    ),
                ));
            }
        }
    }
    Ok(())
}

fn check_frozen_providers(
    platform_id: &str,
    platform: &PlatformLock,
    status: &ProviderStatus,
) -> Result<()> {
    for (kind, providers) in [
        ("env", &platform.providers.env),
        ("deps", &platform.providers.deps),
        ("exec", &platform.providers.exec),
    ] {
        for provider in providers {
            if matches!(kind, "env" | "deps") && !env_selected(status, kind, &provider.id) {
                continue;
            }
            if provider.id == "system" || !provider.locked {
                return Err(lock_error(
                    codes::FROZEN_PROVIDER_NOT_VERIFIABLE,
                    format!(
                        "platform {platform_id} provider {} ({kind}) has no verifiable locked identity under --frozen",
                        provider.id
                    ),
                ));
            }
        }
    }
    Ok(())
}

fn env_selected(status: &ProviderStatus, kind: &str, id: &str) -> bool {
    let kind = match kind {
        "env" => ProviderKind::Env,
        "deps" => ProviderKind::Deps,
        _ => return true,
    };
    status
        .selections
        .iter()
        .any(|selection| selection.kind == kind && selection.id == id)
}

fn check_frozen_tools(
    platform_id: &str,
    platform: &PlatformLock,
    status: &ProviderStatus,
) -> Result<()> {
    for tool in &platform.tools {
        let Some(observed) = status.tools.iter().find(|item| item.name == tool.name) else {
            return Err(lock_error(
                codes::FROZEN_TOOL_MISSING,
                format!(
                    "platform {platform_id} locked tool {} {} is not present on this host",
                    tool.name, tool.version
                ),
            ));
        };
        if !observed.present || !observed.verified {
            return Err(lock_error(
                codes::FROZEN_TOOL_MISSING,
                format!(
                    "platform {platform_id} locked tool {} {} is missing or failed verification",
                    tool.name, tool.version
                ),
            ));
        }
        if let Some(version) = &observed.version {
            if version != &tool.version {
                return Err(lock_error(
                    codes::TOOL_VERSION_MISMATCH,
                    format!(
                        "platform {platform_id} tool {} version {version} does not match locked version {}",
                        tool.name, tool.version
                    ),
                ));
            }
        }
    }
    Ok(())
}

fn check_frozen_environments(
    platform_id: &str,
    platform: &PlatformLock,
    status: &ProviderStatus,
) -> Result<()> {
    for (kind, providers) in [
        ("env", &platform.providers.env),
        ("deps", &platform.providers.deps),
    ] {
        for provider in providers {
            if !env_selected(status, kind, &provider.id) {
                continue;
            }
            if !provider.locked {
                continue;
            }
            match status
                .environments
                .iter()
                .find(|environment| environment.id == provider.id)
            {
                None => {
                    return Err(lock_error(
                        codes::FROZEN_ENVIRONMENT_NOT_MATERIALIZED,
                        format!(
                            "platform {platform_id} locked {kind} environment {} is not materialized under --frozen",
                            provider.id
                        ),
                    ));
                }
                Some(environment) if !environment.materialized => {
                    return Err(lock_error(
                        codes::FROZEN_ENVIRONMENT_NOT_MATERIALIZED,
                        format!(
                            "platform {platform_id} locked {kind} environment {} is not materialized under --frozen",
                            provider.id
                        ),
                    ));
                }
                Some(environment) if !environment.verified => {
                    return Err(lock_error(
                        codes::FROZEN_PROVIDER_NOT_VERIFIABLE,
                        format!(
                            "platform {platform_id} locked {kind} environment {} failed verification under --frozen",
                            provider.id
                        ),
                    ));
                }
                Some(_) => {}
            }
        }
    }
    Ok(())
}

fn providers_for(providers: &Providers, kind: ProviderKind) -> &[ProviderLock] {
    match kind {
        ProviderKind::Env => &providers.env,
        ProviderKind::Deps => &providers.deps,
        ProviderKind::Exec => &providers.exec,
    }
}

fn system_substitution_error(message: impl Into<String>) -> polyorch_core::diag::PolyError {
    lock_error(codes::FROZEN_SYSTEM_SUBSTITUTION_REJECTED, message)
}

fn compare_projection_fields(actual: &Value, expected: &Value) -> Result<()> {
    if actual.get("schemaVersion") != expected.get("schemaVersion") {
        return Err(lock_error(
            codes::LOCK_MISMATCH,
            "lock schemaVersion differs from the resolved workspace",
        ));
    }
    if actual.get("inputDigests") != expected.get("inputDigests") {
        return Err(lock_error(
            codes::LOCK_INPUT_DIGEST_MISMATCH,
            "input digests differ from the portable lock",
        ));
    }
    let actual_platforms = actual.get("platforms").and_then(Value::as_object);
    let expected_platforms = expected.get("platforms").and_then(Value::as_object);
    let (Some(actual_platforms), Some(expected_platforms)) = (actual_platforms, expected_platforms)
    else {
        return Err(lock_error(
            codes::LOCK_MISMATCH,
            "lock platforms object differs from the resolved workspace",
        ));
    };
    let keys: BTreeSet<&String> = actual_platforms
        .keys()
        .chain(expected_platforms.keys())
        .collect();
    for key in keys {
        let (Some(actual_slice), Some(expected_slice)) =
            (actual_platforms.get(key), expected_platforms.get(key))
        else {
            return Err(lock_error(
                codes::LOCK_MISMATCH,
                format!("platform slice {key:?} differs from the resolved workspace"),
            ));
        };
        compare_platform_slice(key, actual_slice, expected_slice)?;
    }
    Err(lock_error(
        codes::LOCK_MISMATCH,
        "portable lock does not match the resolved workspace",
    ))
}

fn compare_platform_slice(platform_id: &str, actual: &Value, expected: &Value) -> Result<()> {
    if field(actual, "targetGraphDigest") != field(expected, "targetGraphDigest")
        || field(actual, "targets") != field(expected, "targets")
    {
        return Err(lock_error(
            codes::LOCK_TARGET_GRAPH_MISMATCH,
            format!("platform {platform_id} target graph differs from the portable lock"),
        ));
    }
    if field(actual, "adapters") != field(expected, "adapters") {
        return Err(lock_error(
            codes::LOCK_ADAPTER_CONTRACT_MISMATCH,
            format!("platform {platform_id} adapter contract differs from the portable lock"),
        ));
    }
    let actual_engine = field(actual, "environment").and_then(|env| field(env, "scriptEngine"));
    let expected_engine = field(expected, "environment").and_then(|env| field(env, "scriptEngine"));
    if field_opt(actual_engine, "name") != field_opt(expected_engine, "name")
        || field_opt(actual_engine, "version") != field_opt(expected_engine, "version")
    {
        return Err(lock_error(
            codes::LOCK_QUICKJS_VERSION_MISMATCH,
            format!(
                "platform {platform_id} embedded script engine version differs from the portable lock"
            ),
        ));
    }
    if field_opt(actual_engine, "snapshot") != field_opt(expected_engine, "snapshot") {
        return Err(lock_error(
            codes::LOCK_QUICKJS_SNAPSHOT_MISMATCH,
            format!(
                "platform {platform_id} embedded script engine snapshot differs from the portable lock"
            ),
        ));
    }
    let actual_providers = field(actual, "providers");
    let expected_providers = field(expected, "providers");
    if actual_providers != expected_providers {
        if is_system_substitution(actual_providers, expected_providers) {
            return Err(system_substitution_error(format!(
                "platform {platform_id} silently substitutes a system provider for a locked provider"
            )));
        }
        return Err(lock_error(
            codes::LOCK_PROVIDER_MISMATCH,
            format!("platform {platform_id} providers differ from the portable lock"),
        ));
    }
    if field(actual, "tools") != field(expected, "tools") {
        return Err(lock_error(
            codes::LOCK_PROVIDER_MISMATCH,
            format!("platform {platform_id} tools differ from the portable lock"),
        ));
    }
    if field(actual, "environment") != field(expected, "environment") {
        return Err(lock_error(
            codes::LOCK_MISMATCH,
            format!("platform {platform_id} environment differs from the portable lock"),
        ));
    }
    if field(actual, "artifactPlan") != field(expected, "artifactPlan") {
        return Err(lock_error(
            codes::LOCK_MISMATCH,
            format!("platform {platform_id} artifact plan differs from the portable lock"),
        ));
    }
    if field(actual, "plugins") != field(expected, "plugins") {
        return Err(lock_error(
            codes::LOCK_MISMATCH,
            format!("platform {platform_id} plugins differ from the portable lock"),
        ));
    }
    if actual != expected {
        return Err(lock_error(
            codes::LOCK_MISMATCH,
            format!("platform {platform_id} differs from the portable lock"),
        ));
    }
    Ok(())
}

fn field<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    value.as_object().and_then(|object| object.get(name))
}

fn field_opt<'a>(value: Option<&'a Value>, name: &str) -> Option<&'a Value> {
    value.and_then(|value| field(value, name))
}

fn is_system_substitution(actual: Option<&Value>, expected: Option<&Value>) -> bool {
    let (Some(actual), Some(expected)) = (actual, expected) else {
        return false;
    };
    for kind in ["env", "deps", "exec"] {
        let actual_list = field(actual, kind).and_then(Value::as_array);
        let expected_list = field(expected, kind).and_then(Value::as_array);
        let (Some(actual_list), Some(expected_list)) = (actual_list, expected_list) else {
            continue;
        };
        let actual_locked = actual_list.iter().any(|provider| {
            provider.get("id").and_then(Value::as_str) != Some("system")
                && provider.get("locked").and_then(Value::as_bool) == Some(true)
        });
        let expected_system = expected_list
            .iter()
            .any(|provider| provider.get("id").and_then(Value::as_str) == Some("system"));
        if actual_locked && expected_system {
            return true;
        }
    }
    false
}
