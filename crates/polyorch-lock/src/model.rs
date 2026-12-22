//! Typed portable lock model, canonical identity, atomic serialization, and builder.

use crate::error::{codes, lock_error};
use crate::jcs::jcs;
use crate::mode::Mode;
use crate::portable::validate_portable;
use crate::portable::validate_portable_json_value;
use polyorch_core::diag::{PolyError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

pub const LOCK_SCHEMA_VERSION: u32 = 1;

pub const QUICKJS_ENGINE_NAME: &str = "quickjs";
pub const QUICKJS_VERSION: &str = "2026-06-04";
pub const QUICKJS_SNAPSHOT_SHA256: &str =
    "b376e839b322978313d929fd20663b11ba58b75df5a46c126dd19ea2fa70ad2a";
pub const QUICKJS_SNAPSHOT_DIGEST: &str =
    "sha256:b376e839b322978313d929fd20663b11ba58b75df5a46c126dd19ea2fa70ad2a";

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Portable lock document (`schemas/polyorch-lock.schema.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lockfile {
    pub schema_version: u32,
    pub generated_by: GeneratedBy,
    pub input_digests: InputDigests,
    pub platforms: BTreeMap<String, PlatformLock>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedBy {
    pub polyorch: String,
    pub adapters: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputDigests {
    pub config: String,
    pub scripts: String,
    pub native_identities: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub native_locks: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformLock {
    pub target_graph_digest: String,
    pub targets: Vec<String>,
    pub adapters: Vec<AdapterContract>,
    pub providers: Providers,
    pub tools: Vec<ToolIdentity>,
    pub environment: EnvironmentLock,
    pub artifact_plan: Vec<ArtifactPlanEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugins: Option<Vec<PluginIdentity>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterContract {
    pub id: String,
    pub contract: String,
}

impl AdapterContract {
    pub fn new(id: impl Into<String>, contract: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            contract: contract.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Providers {
    pub env: Vec<ProviderLock>,
    pub deps: Vec<ProviderLock>,
    pub exec: Vec<ProviderLock>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderLock {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock_digest: Option<String>,
    pub locked: bool,
}

impl ProviderLock {
    pub fn new(id: impl Into<String>, locked: bool) -> Self {
        Self {
            id: id.into(),
            version: None,
            protocol: None,
            lock_path: None,
            lock_digest: None,
            locked,
        }
    }

    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        self.version = Some(version.into());
        self
    }

    pub fn with_protocol(mut self, protocol: impl Into<String>) -> Self {
        self.protocol = Some(protocol.into());
        self
    }

    pub fn with_lock(mut self, path: impl Into<String>, digest: impl Into<String>) -> Self {
        self.lock_path = Some(path.into());
        self.lock_digest = Some(digest.into());
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolIdentity {
    pub name: String,
    pub version: String,
    pub source: ToolSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolSource {
    Host,
    Managed,
}

impl ToolIdentity {
    pub fn new(name: impl Into<String>, version: impl Into<String>, source: ToolSource) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
            source,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentLock {
    pub script_engine: ScriptEngine,
    pub snapshot_digest: String,
    pub locked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptEngine {
    pub name: String,
    pub version: String,
    pub snapshot: String,
}

impl ScriptEngine {
    pub fn quickjs() -> Self {
        Self {
            name: QUICKJS_ENGINE_NAME.to_string(),
            version: QUICKJS_VERSION.to_string(),
            snapshot: QUICKJS_SNAPSHOT_DIGEST.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactPlanEntry {
    pub id: String,
    pub kind: String,
    pub target: String,
}

impl ArtifactPlanEntry {
    pub fn new(id: impl Into<String>, kind: impl Into<String>, target: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind: kind.into(),
            target: target.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginIdentity {
    pub id: String,
    pub kind: PluginKind,
    pub name: String,
    pub version: String,
    pub protocol: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_digest: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginKind {
    Adapter,
    Environment,
    Dependency,
    Execution,
}

/// Flexible builder input; the CLI constructs this from config/planner outputs.
#[derive(Debug, Clone)]
pub struct LockInputs {
    pub platform: String,
    pub config_digest: String,
    pub scripts_digest: String,
    pub native_identities: BTreeMap<String, String>,
    pub native_locks: BTreeMap<String, String>,
    pub target_graph_digest: String,
    pub targets: Vec<String>,
    pub adapters: Vec<AdapterContract>,
    pub providers: Providers,
    pub tools: Vec<ToolIdentity>,
    pub script_engine: ScriptEngine,
    pub snapshot_digest: String,
    pub environment_locked: bool,
    pub artifact_plan: Vec<ArtifactPlanEntry>,
    pub plugins: Option<Vec<PluginIdentity>>,
    pub generated_by: Option<GeneratedBy>,
}

impl LockInputs {
    pub fn new(
        platform: impl Into<String>,
        config_digest: impl Into<String>,
        scripts_digest: impl Into<String>,
    ) -> Self {
        Self {
            platform: platform.into(),
            config_digest: config_digest.into(),
            scripts_digest: scripts_digest.into(),
            native_identities: BTreeMap::new(),
            native_locks: BTreeMap::new(),
            target_graph_digest: String::new(),
            targets: Vec::new(),
            adapters: Vec::new(),
            providers: Providers::default(),
            tools: Vec::new(),
            script_engine: ScriptEngine::quickjs(),
            snapshot_digest: String::new(),
            environment_locked: false,
            artifact_plan: Vec::new(),
            plugins: None,
            generated_by: None,
        }
    }
}

impl Lockfile {
    pub fn build(inputs: LockInputs) -> Self {
        let generated_by = inputs.generated_by.unwrap_or_else(|| GeneratedBy {
            polyorch: env!("CARGO_PKG_VERSION").to_string(),
            adapters: inputs
                .adapters
                .iter()
                .map(|adapter| adapter.id.clone())
                .collect(),
        });
        let platform = PlatformLock {
            target_graph_digest: inputs.target_graph_digest,
            targets: inputs.targets,
            adapters: inputs.adapters,
            providers: inputs.providers,
            tools: inputs.tools,
            environment: EnvironmentLock {
                script_engine: inputs.script_engine,
                snapshot_digest: inputs.snapshot_digest,
                locked: inputs.environment_locked,
            },
            artifact_plan: inputs.artifact_plan,
            plugins: inputs.plugins.filter(|plugins| !plugins.is_empty()),
        };
        let mut platforms = BTreeMap::new();
        platforms.insert(inputs.platform, platform);
        Self {
            schema_version: LOCK_SCHEMA_VERSION,
            generated_by,
            input_digests: InputDigests {
                config: inputs.config_digest,
                scripts: inputs.scripts_digest,
                native_identities: inputs.native_identities,
                native_locks: inputs.native_locks,
            },
            platforms,
        }
    }

    /// Resolution projection: the lock document minus top-level `generatedBy`.
    pub fn resolution_projection(&self) -> Value {
        let mut value = serde_json::to_value(self).expect("lockfile serializes to JSON");
        if let Value::Object(map) = &mut value {
            map.remove("generatedBy");
        }
        value
    }

    /// Canonical RFC 8785 JCS identity over the resolution projection.
    pub fn canonical_identity(&self) -> String {
        crate::canonical_identity(self)
    }

    pub fn from_json(text: &str) -> Result<Self> {
        let value: Value = serde_json::from_str(text).map_err(|err| {
            lock_error(
                codes::LOCK_MISMATCH,
                format!("invalid lockfile JSON: {err}"),
            )
        })?;
        validate_portable_json_value(&value)?;
        let lock: Lockfile = serde_json::from_value(value).map_err(|err| {
            lock_error(
                codes::LOCK_MISMATCH,
                format!("invalid lockfile schema: {err}"),
            )
        })?;
        validate_portable(&lock)?;
        Ok(lock)
    }

    pub fn read(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let text = fs::read_to_string(path).map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                lock_error(
                    codes::LOCK_MISSING,
                    format!("portable lockfile {} is missing", path.display()),
                )
            } else {
                PolyError::io("read portable lockfile", &err)
            }
        })?;
        Self::from_json(&text)
    }

    /// Pretty 2-space JSON with a trailing newline.
    pub fn to_json_pretty(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).expect("lockfile serializes to JSON");
        text.push('\n');
        text
    }

    /// Validate portability, then write via temp file + fsync + atomic rename.
    pub fn write_atomic(&self, path: impl AsRef<Path>) -> Result<()> {
        validate_portable(self)?;
        write_atomic_bytes(path.as_ref(), self.to_json_pretty().as_bytes())
    }
}

/// Write a lockfile only in default mode; locked/frozen never modify the lock.
pub fn update_lock_file(path: impl AsRef<Path>, lock: &Lockfile, mode: Mode) -> Result<()> {
    if !mode.allows_lock_write() {
        return Err(crate::error::lock_error_help(
            codes::LOCK_MISMATCH,
            "portable lockfile update is refused in --locked/--frozen mode",
            "Regenerate polyorch.lock in default mode (locked/frozen never rewrite locks).",
        ));
    }
    lock.write_atomic(path)
}

fn write_atomic_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path.file_name().ok_or_else(|| {
        lock_error(
            codes::LOCK_MISMATCH,
            format!("lockfile path {} has no file name", path.display()),
        )
    })?;
    let mut last_error: Option<std::io::Error> = None;
    for _ in 0..100 {
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp_name = format!(
            ".{}.tmp.{}.{}",
            file_name.to_string_lossy(),
            std::process::id(),
            counter
        );
        let temp_path = parent.join(temp_name);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
        {
            Ok(mut file) => {
                if let Err(err) = file.write_all(bytes).and_then(|_| file.sync_all()) {
                    let _ = fs::remove_file(&temp_path);
                    return Err(PolyError::io("write temporary lockfile", &err));
                }
                drop(file);
                if let Err(err) = fs::rename(&temp_path, path) {
                    let _ = fs::remove_file(&temp_path);
                    return Err(PolyError::io("rename lockfile atomically", &err));
                }
                if let Ok(directory) = File::open(parent) {
                    let _ = directory.sync_all();
                }
                return Ok(());
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                last_error = Some(err);
            }
            Err(err) => return Err(PolyError::io("create temporary lockfile", &err)),
        }
    }
    Err(PolyError::io(
        "create temporary lockfile",
        &last_error.unwrap_or_else(|| std::io::Error::other("temporary name collision")),
    ))
}

/// SHA-256 digest of a string in `sha256:<64 lowercase hex>` form.
pub fn digest_sha256(text: &str) -> String {
    digest_sha256_bytes(text.as_bytes())
}

pub fn digest_sha256_bytes(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(7 + 64);
    out.push_str("sha256:");
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// SHA-256 digest of the RFC 8785 canonicalization of a JSON value.
pub fn digest_json_jcs(value: &Value) -> String {
    digest_sha256(&jcs(value))
}

/// True for `sha256:` followed by exactly 64 lowercase hex digits.
pub fn is_sha256_digest(value: &str) -> bool {
    match value.strip_prefix("sha256:") {
        Some(hex) => {
            hex.len() == 64
                && hex
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        }
        None => false,
    }
}
