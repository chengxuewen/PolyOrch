//! DependencyProvider trait and shared native-tool helpers (vcpkg/Conan).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::{
    absolute_workspace_root, resolve_workspace_rel, validate_workspace_rel, CapabilityCard,
    LockIdentity, MaterializeOutcome, ProviderContribution, ProviderError, ProviderProbe,
    ResolvedTool, RunContext, ToolSource, VerifyOutcome,
};

pub const NATIVE_FILE_MUTATED: &str = "POLYORCH_PROVIDER_NATIVE_FILE_MUTATED";
pub const TOOL_MISSING: &str = "POLYORCH_TOOL_MISSING";

/// Binding+toolchain scoped local materialization prefix for vcpkg/Conan providers.
pub fn dependency_prefix_rel(provider: &str, binding_id: &str, toolchain_id: &str) -> String {
    format!(".polyorch/deps/{provider}/{binding_id}/{toolchain_id}")
}

/// Effective dependency toolchain binding id (host/system when omitted).
pub fn effective_toolchain_id(ctx: &RunContext) -> &str {
    ctx.toolchain_id.as_deref().unwrap_or("system")
}

/// Workspace-local dependency cache root for a provider binding+toolchain.
pub fn dependency_cache_rel(provider: &str, binding_id: &str, toolchain_id: &str) -> String {
    format!(".polyorch/cache/{provider}/{binding_id}/{toolchain_id}")
}

pub(crate) const DEPENDENCY_STATE_LAYOUT_VERSION: u32 = 2;

pub(crate) fn dependency_fingerprint(
    provider: &str,
    binding_id: &str,
    toolchain_id: &str,
    details: Value,
) -> String {
    let input = json!({
        "layoutVersion": DEPENDENCY_STATE_LAYOUT_VERSION,
        "provider": provider,
        "id": binding_id,
        "toolchain": toolchain_id,
        "details": details,
    });
    polyorch_core::digest::digest_bytes(input.to_string().as_bytes())
}

pub(crate) fn current_tool_identity(provider: &str, program: &str, ctx: &RunContext) -> Value {
    let mut identity = context_tool_identity(ctx);
    if let Ok(path) = resolve_tool(provider, program, ctx) {
        identity["path"] = json!(path.to_string_lossy());
        if let Ok(digest) = polyorch_core::plugin::executable_digest(&path) {
            identity["digest"] = json!(digest);
        }
    }
    identity
}

pub(crate) fn context_tool_identity(ctx: &RunContext) -> Value {
    match &ctx.tool_source {
        Some(ToolSource::System) => json!({"source": "system"}),
        Some(ToolSource::Toolchain { binding }) => {
            json!({"source": "toolchain", "binding": binding})
        }
        Some(ToolSource::Managed { path, version }) => json!({
            "source": "managed",
            "version": version,
            "path": path.to_string_lossy(),
        }),
        None => json!({"source": "none"}),
    }
}

pub(crate) fn load_local_state(root: &Path) -> Option<Value> {
    let text = fs::read_to_string(root.join(".polyorch/local-state.json")).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    value.is_object().then_some(value)
}

pub(crate) fn update_local_state(
    root: &Path,
    platform: &str,
    error_code: &str,
    mutate: impl FnOnce(&mut Map<String, Value>),
) -> Result<(), ProviderError> {
    let path = root.join(".polyorch/local-state.json");
    let mut state = if path.is_file() {
        let text = fs::read_to_string(&path).map_err(|error| {
            ProviderError::new(error_code, format!("cannot read local-state.json: {error}"))
        })?;
        let parsed: Value = serde_json::from_str(&text).map_err(|error| {
            ProviderError::new(error_code, format!("local-state.json is invalid: {error}"))
        })?;
        if !parsed.is_object() {
            return Err(ProviderError::new(
                error_code,
                "local-state.json must be a JSON object",
            ));
        }
        parsed
    } else {
        json!({
            "schemaVersion": 1,
            "platform": platform,
            "tools": [],
            "providers": [],
            "plugins": [],
            "updatedAt": "",
        })
    };
    let map = state.as_object_mut().expect("local-state object");
    for key in ["schemaVersion", "platform", "tools", "providers", "plugins"] {
        if key == "schemaVersion" {
            map.insert(key.into(), json!(1));
        } else if key == "platform" {
            map.insert(key.into(), json!(platform));
        } else if !map.contains_key(key) {
            map.insert(key.into(), json!([]));
        }
    }
    mutate(map);
    polyorch_core::provenance::ensure_private_dir(&root.join(".polyorch")).map_err(|error| {
        ProviderError::new(
            error_code,
            format!(
                "cannot create local-state directory: {}",
                error.diagnostic.message
            ),
        )
    })?;
    polyorch_core::provenance::write_private_json(&path, &state).map_err(|error| {
        ProviderError::new(
            error_code,
            format!(
                "cannot write local-state.json: {}",
                error.diagnostic.message
            ),
        )
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_dependency_state(
    root: &Path,
    platform: &str,
    provider: &str,
    binding_id: &str,
    toolchain_id: &str,
    fingerprint: &str,
    details: Value,
    error_code: &str,
) -> Result<(), ProviderError> {
    update_local_state(root, platform, error_code, |map| {
        let mut records = map
            .get("dependencyStates")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        records.retain(|record| {
            !(record.get("provider").and_then(Value::as_str) == Some(provider)
                && record.get("id").and_then(Value::as_str) == Some(binding_id)
                && record.get("toolchain").and_then(Value::as_str) == Some(toolchain_id))
        });
        records.push(json!({
            "provider": provider,
            "id": binding_id,
            "toolchain": toolchain_id,
            "layoutVersion": DEPENDENCY_STATE_LAYOUT_VERSION,
            "fingerprint": fingerprint,
            "details": details,
        }));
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
        map.insert("dependencyStates".into(), Value::Array(records));
    })
}

pub(crate) fn dependency_state_matches(
    root: &Path,
    provider: &str,
    binding_id: &str,
    toolchain_id: &str,
    fingerprint: &str,
) -> bool {
    let Some(state) = load_local_state(root) else {
        return false;
    };
    state
        .get("dependencyStates")
        .and_then(Value::as_array)
        .is_some_and(|records| {
            records.iter().any(|record| {
                record.get("provider").and_then(Value::as_str) == Some(provider)
                    && record.get("id").and_then(Value::as_str) == Some(binding_id)
                    && record.get("toolchain").and_then(Value::as_str) == Some(toolchain_id)
                    && record.get("layoutVersion").and_then(Value::as_u64)
                        == Some(u64::from(DEPENDENCY_STATE_LAYOUT_VERSION))
                    && record.get("fingerprint").and_then(Value::as_str) == Some(fingerprint)
            })
        })
}

pub(crate) fn validate_dependency_binding_id(
    provider: &str,
    binding_id: &str,
) -> Result<(), ProviderError> {
    let mut chars = binding_id.chars();
    let valid = chars.next().is_some_and(|ch| ch.is_ascii_lowercase())
        && chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-');
    if valid {
        Ok(())
    } else {
        Err(ProviderError::new(
            "POLYORCH_CONFIG_INVALID_VALUE",
            format!(
                "provider `{provider}` binding id must match ^[a-z][a-z0-9_-]*$: `{binding_id}`"
            ),
        ))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedDependencies {
    pub provider: String,
    pub locked: bool,
    pub manifest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lockfile: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ResolvedTool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contributions: Vec<ProviderContribution>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderExplanation {
    pub provider: String,
    pub locked: bool,
    pub manifest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lockfile: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ResolvedTool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contributions: Vec<ProviderContribution>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_identity: Option<serde_json::Value>,
}

pub trait DependencyProvider {
    fn id(&self) -> &str;
    fn capability(&self) -> CapabilityCard;
    fn probe_readonly(&self, ctx: &RunContext) -> Result<ProviderProbe, ProviderError>;
    fn resolve(&self, ctx: &RunContext) -> Result<ResolvedDependencies, ProviderError>;
    fn materialize_locked(&self, ctx: &RunContext) -> Result<MaterializeOutcome, ProviderError>;
    fn verify_locked(&self, ctx: &RunContext) -> Result<VerifyOutcome, ProviderError>;
    fn lock_identity(&self, ctx: &RunContext) -> Result<LockIdentity, ProviderError>;
    fn explain(&self, ctx: &RunContext) -> Result<ProviderExplanation, ProviderError>;
}

pub(crate) fn provider_command_env(ctx: &RunContext) -> BTreeMap<String, String> {
    let mut env = ctx.env.clone();
    for key in ["PATH", "HOME", "TMPDIR", "TMP"] {
        if !env.contains_key(key) {
            if let Ok(value) = std::env::var(key) {
                env.insert(key.to_string(), value);
            }
        }
    }
    env
}

fn is_executable(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                meta.permissions().mode() & 0o111 != 0
            }
            #[cfg(not(unix))]
            {
                true
            }
        }
        _ => false,
    }
}

pub(crate) fn resolve_tool(
    provider: &str,
    program: &str,
    ctx: &RunContext,
) -> Result<PathBuf, ProviderError> {
    if program.is_empty() || program.contains('\0') {
        return Err(ProviderError::new(
            "POLYORCH_CONFIG_INVALID_VALUE",
            format!("provider `{provider}` has an invalid program name"),
        ));
    }
    if program.contains('/') {
        let path = Path::new(program);
        let resolved = if path.is_absolute() {
            path.to_path_buf()
        } else {
            absolute_workspace_root(&ctx.workspace_root).join(path)
        };
        if is_executable(&resolved) {
            return Ok(resolved);
        }
        return Err(tool_missing(provider, program, ctx));
    }
    if let Some(ToolSource::Managed { path, .. }) = &ctx.tool_source {
        if is_executable(path) {
            return Ok(path.clone());
        }
        return Err(tool_missing(provider, program, ctx));
    }
    let path_value = match &ctx.tool_source {
        Some(ToolSource::System) => std::env::var("PATH").unwrap_or_default(),
        Some(ToolSource::Toolchain { .. }) => ctx.env.get("PATH").cloned().unwrap_or_default(),
        Some(ToolSource::Managed { .. }) => unreachable!("handled above"),
        None => ctx
            .env
            .get("PATH")
            .cloned()
            .or_else(|| std::env::var("PATH").ok())
            .unwrap_or_default(),
    };
    for dir in path_value.split(':') {
        if dir.is_empty() {
            continue;
        }
        let candidate = Path::new(dir).join(program);
        if is_executable(&candidate) {
            return Ok(candidate);
        }
    }
    Err(tool_missing(provider, program, ctx))
}

fn tool_missing(provider: &str, program: &str, ctx: &RunContext) -> ProviderError {
    if let Some(ToolSource::Managed { path, version }) = &ctx.tool_source {
        return ProviderError::new(
            TOOL_MISSING,
            format!("provider `{provider}` requires managed `{program}@{version}` but it is not installed"),
        )
        .with_help(format!(
            "Run `polyorch tool install {program}@{version}` in default mode; PolyOrch never falls back to host PATH or downloads tools under --locked/--frozen."
        ))
        .with_detail(json!({
            "provider": provider,
            "tool": program,
            "toolSource": "managed",
            "toolVersion": version,
            "path": path,
        }));
    }
    if let Some(ToolSource::Toolchain { binding }) = &ctx.tool_source {
        return ProviderError::new(
            TOOL_MISSING,
            format!(
                "provider `{provider}` requires executable `{program}` in toolchain env `{binding}`"
            ),
        )
        .with_help(format!(
            "Add `{program}` to the selected toolchain env binding `{binding}` or set deps.<id>.tool = \"system\"; PolyOrch never falls back to host PATH or downloads provider tools implicitly."
        ))
        .with_detail(json!({
            "provider": provider,
            "tool": program,
            "toolSource": "toolchain",
            "toolchain": binding,
        }));
    }
    ProviderError::new(
        TOOL_MISSING,
        format!("provider `{provider}` requires executable `{program}` on PATH"),
    )
    .with_help(format!(
        "Install `{program}` or expose it on PATH; PolyOrch never downloads provider tools implicitly."
    ))
    .with_detail(json!({"provider": provider, "tool": program}))
}

pub(crate) fn run_native_tool(
    provider: &str,
    fail_code: &str,
    program: &Path,
    args: &[String],
    ctx: &RunContext,
    cwd: &Path,
) -> Result<std::process::Output, ProviderError> {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(provider_command_env(ctx));
    let output = crate::output_streamed_with_retry(&mut command, ctx).map_err(|error| {
        ProviderError::new(
            fail_code,
            format!("failed to execute provider `{provider}` tool: {error}"),
        )
        .with_detail(json!({"provider": provider, "args": args}))
    })?;
    if !output.status.success() {
        return Err(ProviderError::new(
            fail_code,
            format!("provider `{provider}` native command failed"),
        )
        .with_detail(json!({
            "provider": provider,
            "args": args,
            "exit_code": output.status.code(),
            "stdout": String::from_utf8_lossy(&output.stdout),
            "stderr": String::from_utf8_lossy(&output.stderr),
        })));
    }
    Ok(output)
}

pub(crate) fn snapshot_unchanged(
    root: &Path,
    rel: &str,
    before: &[u8],
    provider: &str,
) -> Result<(), ProviderError> {
    let resolved = resolve_workspace_rel(root, rel, "native file")?;
    let after = fs::read(&resolved).map_err(|error| {
        let _ = fs::write(&resolved, before);
        ProviderError::new(
            NATIVE_FILE_MUTATED,
            format!("provider `{provider}` native file `{rel}` is unreadable after materialization: {error}"),
        )
    })?;
    if after != before {
        let _ = fs::write(&resolved, before);
        return Err(ProviderError::new(
            NATIVE_FILE_MUTATED,
            format!("provider `{provider}` native file `{rel}` changed during materialization"),
        )
        .with_help(format!(
            "Native manifests/locks are authoritative and must not be rewritten by PolyOrch. Restore `{rel}` and update it explicitly with the native tool."
        ))
        .with_detail(json!({"provider": provider, "file": rel})));
    }
    Ok(())
}

pub(crate) fn read_workspace_file(
    root: &Path,
    rel: &str,
    code: &str,
    provider: &str,
    label: &str,
) -> Result<(PathBuf, String), ProviderError> {
    let path = resolve_workspace_rel(root, rel, label)?;
    let bytes = fs::read(&path).map_err(|error| {
        ProviderError::new(
            code,
            format!("provider `{provider}` cannot read {label} `{rel}`: {error}"),
        )
        .with_detail(json!({"provider": provider, "file": rel}))
    })?;
    if bytes.contains(&0) {
        return Err(ProviderError::new(
            code,
            format!("provider `{provider}` {label} `{rel}` contains NUL bytes"),
        )
        .with_detail(json!({"provider": provider, "file": rel})));
    }
    String::from_utf8(bytes)
        .map(|text| (path, text))
        .map_err(|_| {
            ProviderError::new(
                code,
                format!("provider `{provider}` {label} `{rel}` is not valid UTF-8"),
            )
            .with_detail(json!({"provider": provider, "file": rel}))
        })
}

pub(crate) fn validate_optional_triplet(
    provider: &str,
    triplet: Option<&str>,
) -> Result<(), ProviderError> {
    if let Some(value) = triplet {
        if value.is_empty()
            || value
                .chars()
                .any(|ch| !(ch.is_ascii_alphanumeric() || ch == '-' || ch == '_'))
        {
            return Err(ProviderError::new(
                "POLYORCH_CONFIG_INVALID_VALUE",
                format!("provider `{provider}` triplet must be a native identifier: `{value}`"),
            ));
        }
    }
    Ok(())
}

pub(crate) fn validate_dependency_manifest(
    manifest: Option<&str>,
    default_manifest: &str,
) -> Result<String, ProviderError> {
    validate_workspace_rel(manifest.unwrap_or(default_manifest), "manifest")
}
