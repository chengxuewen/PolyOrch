//! Portability validation and host-observation guards for portable locks.

use crate::error::{codes, lock_error};
use crate::model::{
    ArtifactPlanEntry, Lockfile, PlatformLock, PluginIdentity, ProviderLock, ScriptEngine,
};
use polyorch_core::diag::Result;
use serde_json::Value;

const CANONICAL_PLATFORMS: [&str; 7] = [
    "linux-x64",
    "linux-arm64",
    "macos-x64",
    "macos-arm64",
    "windows-x64",
    "android-arm64",
    "ios-arm64",
];

/// Validate lock schema version, field formats, and portability guards.
pub fn validate_portable(lock: &Lockfile) -> Result<()> {
    if lock.schema_version != crate::LOCK_SCHEMA_VERSION {
        return Err(lock_error(
            codes::LOCK_MISMATCH,
            format!(
                "unsupported lock schemaVersion {} (expected {})",
                lock.schema_version,
                crate::LOCK_SCHEMA_VERSION
            ),
        ));
    }
    check_lock_host_observations(lock)?;
    validate_polyorch_version(&lock.generated_by.polyorch)?;
    for adapter in &lock.generated_by.adapters {
        validate_id(adapter, "generatedBy.adapters")?;
    }
    validate_digest(
        &lock.input_digests.config,
        "inputDigests.config",
        codes::LOCK_INPUT_DIGEST_MISMATCH,
    )?;
    validate_digest(
        &lock.input_digests.scripts,
        "inputDigests.scripts",
        codes::LOCK_INPUT_DIGEST_MISMATCH,
    )?;
    for (key, value) in &lock.input_digests.native_identities {
        check_plain_string(key, "inputDigests.nativeIdentities key")?;
        check_plain_string(value, "inputDigests.nativeIdentities value")?;
    }
    for (path, value) in &lock.input_digests.native_locks {
        validate_relative_path(path, "inputDigests.nativeLocks")?;
        check_plain_string(value, "inputDigests.nativeLocks value")?;
    }
    for (platform_id, platform) in &lock.platforms {
        if !CANONICAL_PLATFORMS.contains(&platform_id.as_str()) {
            return Err(lock_error(
                codes::LOCK_MISMATCH,
                format!("unknown platform id {platform_id:?}"),
            ));
        }
        validate_platform(platform_id, platform)?;
    }
    Ok(())
}

fn validate_platform(platform_id: &str, platform: &PlatformLock) -> Result<()> {
    validate_digest(
        &platform.target_graph_digest,
        &format!("platforms.{platform_id}.targetGraphDigest"),
        codes::LOCK_TARGET_GRAPH_MISMATCH,
    )?;
    for target in &platform.targets {
        validate_id(target, &format!("platforms.{platform_id}.targets"))?;
    }
    for adapter in &platform.adapters {
        validate_id(&adapter.id, &format!("platforms.{platform_id}.adapters.id"))?;
        check_plain_string(
            &adapter.contract,
            &format!("platforms.{platform_id}.adapters.contract"),
        )?;
    }
    for (kind, providers) in [
        ("env", &platform.providers.env),
        ("deps", &platform.providers.deps),
        ("exec", &platform.providers.exec),
    ] {
        for provider in providers {
            validate_provider(platform_id, kind, provider)?;
        }
    }
    for tool in &platform.tools {
        check_plain_string(&tool.name, &format!("platforms.{platform_id}.tools.name"))?;
        check_plain_string(
            &tool.version,
            &format!("platforms.{platform_id}.tools.version"),
        )?;
    }
    validate_script_engine(platform_id, &platform.environment.script_engine)?;
    validate_digest(
        &platform.environment.snapshot_digest,
        &format!("platforms.{platform_id}.environment.snapshotDigest"),
        codes::LOCK_MISMATCH,
    )?;
    for artifact in &platform.artifact_plan {
        validate_artifact(platform_id, artifact)?;
    }
    if let Some(plugins) = &platform.plugins {
        for plugin in plugins {
            validate_plugin(platform_id, plugin)?;
        }
    }
    Ok(())
}

fn validate_provider(platform_id: &str, kind: &str, provider: &ProviderLock) -> Result<()> {
    validate_id(
        &provider.id,
        &format!("platforms.{platform_id}.providers.{kind}.id"),
    )?;
    if let Some(version) = &provider.version {
        check_plain_string(
            version,
            &format!("platforms.{platform_id}.providers.{kind}.version"),
        )?;
    }
    if let Some(protocol) = &provider.protocol {
        check_plain_string(
            protocol,
            &format!("platforms.{platform_id}.providers.{kind}.protocol"),
        )?;
    }
    if let Some(lock_path) = &provider.lock_path {
        validate_relative_path(
            lock_path,
            &format!("platforms.{platform_id}.providers.{kind}.lockPath"),
        )?;
    }
    if let Some(lock_digest) = &provider.lock_digest {
        validate_digest(
            lock_digest,
            &format!("platforms.{platform_id}.providers.{kind}.lockDigest"),
            codes::LOCK_PROVIDER_MISMATCH,
        )?;
    }
    Ok(())
}

fn validate_script_engine(platform_id: &str, engine: &ScriptEngine) -> Result<()> {
    check_plain_string(
        &engine.name,
        &format!("platforms.{platform_id}.environment.scriptEngine.name"),
    )?;
    check_plain_string(
        &engine.version,
        &format!("platforms.{platform_id}.environment.scriptEngine.version"),
    )?;
    validate_digest(
        &engine.snapshot,
        &format!("platforms.{platform_id}.environment.scriptEngine.snapshot"),
        codes::LOCK_QUICKJS_SNAPSHOT_MISMATCH,
    )
}

fn validate_artifact(platform_id: &str, artifact: &ArtifactPlanEntry) -> Result<()> {
    validate_artifact_ref(&artifact.id)?;
    validate_id(
        &artifact.kind,
        &format!("platforms.{platform_id}.artifactPlan.kind"),
    )?;
    validate_id(
        &artifact.target,
        &format!("platforms.{platform_id}.artifactPlan.target"),
    )
}

fn validate_plugin(platform_id: &str, plugin: &PluginIdentity) -> Result<()> {
    validate_id(&plugin.id, &format!("platforms.{platform_id}.plugins.id"))?;
    if plugin.name.is_empty() {
        return Err(lock_error(
            codes::LOCK_MISMATCH,
            format!("platforms.{platform_id}.plugins.name must not be empty"),
        ));
    }
    if plugin.version.is_empty() {
        return Err(lock_error(
            codes::LOCK_MISMATCH,
            format!("platforms.{platform_id}.plugins.version must not be empty"),
        ));
    }
    if !is_protocol_version(&plugin.protocol) {
        return Err(lock_error(
            codes::LOCK_MISMATCH,
            format!(
                "platforms.{platform_id}.plugins.protocol {:?} must match <major>.<minor>",
                plugin.protocol
            ),
        ));
    }
    if let Some(digest) = &plugin.command_digest {
        validate_digest(
            digest,
            &format!("platforms.{platform_id}.plugins.commandDigest"),
            codes::LOCK_MISMATCH,
        )?;
    }
    Ok(())
}

fn validate_digest(value: &str, field: &str, code: &'static str) -> Result<()> {
    if crate::is_sha256_digest(value) {
        Ok(())
    } else {
        Err(lock_error(
            code,
            format!("{field} must be sha256:<64 lowercase hex>, got {value:?}"),
        ))
    }
}

fn validate_polyorch_version(value: &str) -> Result<()> {
    let suffix_at = value.find(['-', '+']);
    let (core, suffix) = match suffix_at {
        Some(index) => (&value[..index], Some(&value[index..])),
        None => (value, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    let core_ok = (1..=3).contains(&parts.len())
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    let suffix_ok = match suffix {
        Some(suffix) => {
            suffix.len() > 1
                && (suffix.starts_with('-') || suffix.starts_with('+'))
                && suffix[1..]
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
        }
        None => true,
    };
    if core_ok && suffix_ok {
        Ok(())
    } else {
        Err(lock_error(
            codes::LOCK_MISMATCH,
            format!("generatedBy.polyorch {value:?} is not a valid version"),
        ))
    }
}

fn validate_id(value: &str, field: &str) -> Result<()> {
    let mut bytes = value.bytes();
    let first_ok = matches!(bytes.next(), Some(byte) if byte.is_ascii_lowercase());
    let rest_ok = bytes.all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
    });
    if first_ok && rest_ok {
        Ok(())
    } else {
        Err(lock_error(
            codes::LOCK_MISMATCH,
            format!("{field} {value:?} is not a valid identifier"),
        ))
    }
}

fn validate_artifact_ref(value: &str) -> Result<()> {
    let Some(rest) = value.strip_prefix("artifact:") else {
        return Err(invalid_artifact_ref(value));
    };
    if value.contains("..") {
        return Err(invalid_artifact_ref(value));
    }
    let Some((target, artifact_path)) = rest.split_once('/') else {
        return Err(invalid_artifact_ref(value));
    };
    if !is_valid_id(target) {
        return Err(invalid_artifact_ref(value));
    }
    let segments: Vec<&str> = artifact_path.split('/').collect();
    let segments_ok = !segments.is_empty()
        && segments.iter().all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        });
    if segments_ok {
        Ok(())
    } else {
        Err(invalid_artifact_ref(value))
    }
}

fn invalid_artifact_ref(value: &str) -> polyorch_core::diag::PolyError {
    lock_error(
        codes::LOCK_MISMATCH,
        format!("invalid canonical artifact reference {value:?}"),
    )
}

fn is_valid_id(value: &str) -> bool {
    let mut bytes = value.bytes();
    matches!(bytes.next(), Some(byte) if byte.is_ascii_lowercase())
        && bytes.all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
        })
}

fn is_protocol_version(value: &str) -> bool {
    let Some((major, minor)) = value.split_once('.') else {
        return false;
    };
    !major.is_empty()
        && !minor.is_empty()
        && !minor.contains('.')
        && major.bytes().all(|byte| byte.is_ascii_digit())
        && minor.bytes().all(|byte| byte.is_ascii_digit())
}

fn validate_relative_path(value: &str, field: &str) -> Result<()> {
    if value.is_empty() {
        return Err(lock_error(
            codes::LOCK_MISMATCH,
            format!("{field} must not be empty"),
        ));
    }
    if looks_like_host_path(value) || has_parent_segment(value) {
        return Err(lock_error(
            codes::LOCK_HOST_PATH_FORBIDDEN,
            format!("{field} {value:?} is absolute or escapes the workspace"),
        ));
    }
    Ok(())
}

/// Typed guard: no host paths (lock paths are relative) in a parsed lock.
pub fn contains_host_observations(lock: &Lockfile) -> bool {
    check_lock_host_observations(lock).is_err()
}

/// Raw JSON guard, including unknown fields (host paths/executable/output digests).
pub fn contains_host_observations_json(value: &Value) -> bool {
    scan_host_and_digest_fields(value).is_err()
}

/// Validate a raw lock JSON value: raw guards, schema parse, and portability checks.
pub fn validate_portable_json(value: &Value) -> Result<()> {
    scan_host_and_digest_fields(value)?;
    let lock: Lockfile = serde_json::from_value(value.clone()).map_err(|err| {
        lock_error(
            codes::LOCK_MISMATCH,
            format!("invalid lockfile schema: {err}"),
        )
    })?;
    validate_portable(&lock)
}

pub(crate) fn validate_portable_json_value(value: &Value) -> Result<()> {
    scan_host_and_digest_fields(value)
}

pub(crate) fn scan_host_and_digest_fields(value: &Value) -> Result<()> {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                scan_key(key)?;
                scan_host_and_digest_fields(child)?;
            }
            Ok(())
        }
        Value::Array(items) => {
            for item in items {
                scan_host_and_digest_fields(item)?;
            }
            Ok(())
        }
        Value::String(text) => {
            if looks_like_host_path(text) {
                return Err(lock_error(
                    codes::LOCK_HOST_PATH_FORBIDDEN,
                    format!("portable lock contains host-specific path {text:?}"),
                ));
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn scan_key(key: &str) -> Result<()> {
    let lower = key.to_ascii_lowercase();
    if is_forbidden_output_digest_key(&lower) {
        return Err(lock_error(
            codes::LOCK_OUTPUT_DIGEST_FORBIDDEN,
            format!("portable lock contains forbidden content/executable digest field {key:?}"),
        ));
    }
    if is_forbidden_host_key(&lower) || looks_like_host_path(key) {
        return Err(lock_error(
            codes::LOCK_HOST_PATH_FORBIDDEN,
            format!("portable lock contains forbidden host path field {key:?}"),
        ));
    }
    Ok(())
}

fn is_forbidden_output_digest_key(lower: &str) -> bool {
    let digest_like = lower.contains("digest")
        || lower.contains("sha256")
        || lower.contains("hash")
        || lower.contains("checksum");
    if !digest_like {
        return false;
    }
    if matches!(
        lower,
        "targetgraphdigest" | "lockdigest" | "snapshotdigest" | "commanddigest"
    ) {
        return false;
    }
    lower.contains("output")
        || lower.contains("artifact")
        || lower.contains("executable")
        || lower.contains("binary")
        || lower.contains("tool")
        || lower.contains("content")
        || lower.contains("host")
        || matches!(lower, "digest" | "sha256" | "hash" | "checksum")
}

fn is_forbidden_host_key(lower: &str) -> bool {
    if lower == "lockpath" {
        return false;
    }
    lower.contains("executable")
        || lower.contains("hostpath")
        || lower == "path"
        || lower == "abspath"
        || (lower.contains("path")
            && (lower.contains("host")
                || lower.contains("exec")
                || lower.contains("tool")
                || lower.contains("binary")
                || lower.contains("install")
                || lower.contains("abs")
                || lower.contains("real")
                || lower.contains("canonical")
                || lower.contains("file")))
}

fn check_lock_host_observations(lock: &Lockfile) -> Result<()> {
    check_plain_string(&lock.generated_by.polyorch, "generatedBy.polyorch")?;
    for adapter in &lock.generated_by.adapters {
        check_plain_string(adapter, "generatedBy.adapters")?;
    }
    check_plain_string(&lock.input_digests.config, "inputDigests.config")?;
    check_plain_string(&lock.input_digests.scripts, "inputDigests.scripts")?;
    for (key, value) in &lock.input_digests.native_identities {
        check_plain_string(key, "inputDigests.nativeIdentities key")?;
        check_plain_string(value, "inputDigests.nativeIdentities value")?;
    }
    for (path, value) in &lock.input_digests.native_locks {
        if looks_like_host_path(path) || has_parent_segment(path) {
            return Err(lock_error(
                codes::LOCK_HOST_PATH_FORBIDDEN,
                format!("inputDigests.nativeLocks path {path:?} is not portable"),
            ));
        }
        check_plain_string(value, "inputDigests.nativeLocks value")?;
    }
    for (platform_id, platform) in &lock.platforms {
        check_plain_string(platform_id, "platforms key")?;
        check_plain_string(
            &platform.target_graph_digest,
            &format!("platforms.{platform_id}.targetGraphDigest"),
        )?;
        for target in &platform.targets {
            check_plain_string(target, &format!("platforms.{platform_id}.targets"))?;
        }
        for adapter in &platform.adapters {
            check_plain_string(&adapter.id, "adapters.id")?;
            check_plain_string(&adapter.contract, "adapters.contract")?;
        }
        for providers in [
            &platform.providers.env,
            &platform.providers.deps,
            &platform.providers.exec,
        ] {
            for provider in providers {
                check_plain_string(&provider.id, "providers.id")?;
                if let Some(version) = &provider.version {
                    check_plain_string(version, "providers.version")?;
                }
                if let Some(protocol) = &provider.protocol {
                    check_plain_string(protocol, "providers.protocol")?;
                }
                if let Some(lock_path) = &provider.lock_path {
                    if looks_like_host_path(lock_path) || has_parent_segment(lock_path) {
                        return Err(lock_error(
                            codes::LOCK_HOST_PATH_FORBIDDEN,
                            format!("provider lockPath {lock_path:?} is not portable"),
                        ));
                    }
                }
                if let Some(lock_digest) = &provider.lock_digest {
                    check_plain_string(lock_digest, "providers.lockDigest")?;
                }
            }
        }
        for tool in &platform.tools {
            check_plain_string(&tool.name, "tools.name")?;
            check_plain_string(&tool.version, "tools.version")?;
        }
        check_plain_string(
            &platform.environment.script_engine.name,
            "scriptEngine.name",
        )?;
        check_plain_string(
            &platform.environment.script_engine.version,
            "scriptEngine.version",
        )?;
        check_plain_string(
            &platform.environment.script_engine.snapshot,
            "scriptEngine.snapshot",
        )?;
        check_plain_string(
            &platform.environment.snapshot_digest,
            "environment.snapshotDigest",
        )?;
        for artifact in &platform.artifact_plan {
            check_plain_string(&artifact.id, "artifactPlan.id")?;
            check_plain_string(&artifact.kind, "artifactPlan.kind")?;
            check_plain_string(&artifact.target, "artifactPlan.target")?;
        }
        if let Some(plugins) = &platform.plugins {
            for plugin in plugins {
                check_plain_string(&plugin.id, "plugins.id")?;
                check_plain_string(&plugin.name, "plugins.name")?;
                check_plain_string(&plugin.version, "plugins.version")?;
                check_plain_string(&plugin.protocol, "plugins.protocol")?;
                if let Some(digest) = &plugin.command_digest {
                    check_plain_string(digest, "plugins.commandDigest")?;
                }
            }
        }
    }
    Ok(())
}

fn check_plain_string(value: &str, field: &str) -> Result<()> {
    if value.contains('\0') || looks_like_host_path(value) {
        return Err(lock_error(
            codes::LOCK_HOST_PATH_FORBIDDEN,
            format!("{field} contains a host-specific path: {value:?}"),
        ));
    }
    Ok(())
}

fn has_parent_segment(value: &str) -> bool {
    value.split(['/', '\\']).any(|segment| segment == "..")
}

fn looks_like_host_path(value: &str) -> bool {
    if value.contains('\0') {
        return true;
    }
    if value.starts_with('/')
        || value.starts_with('\\')
        || value.starts_with("~/")
        || value.starts_with("~\\")
    {
        return true;
    }
    let bytes = value.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\')
}
