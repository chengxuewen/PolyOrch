//! DependencyProvider trait and shared native-tool helpers (vcpkg/Conan).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    absolute_workspace_root, resolve_workspace_rel, validate_workspace_rel, CapabilityCard,
    LockIdentity, MaterializeOutcome, ProviderContribution, ProviderError, ProviderProbe,
    ResolvedTool, RunContext, ToolSource, VerifyOutcome,
};

pub const NATIVE_FILE_MUTATED: &str = "POLYORCH_PROVIDER_NATIVE_FILE_MUTATED";
pub const TOOL_MISSING: &str = "POLYORCH_TOOL_MISSING";

/// Binding-scoped local materialization prefix for vcpkg/Conan providers.
pub fn dependency_prefix_rel(provider: &str, binding_id: &str) -> String {
    format!(".polyorch/deps/{provider}/{binding_id}")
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
