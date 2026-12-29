//! Provenance JSON builder matching schemas/provenance.schema.json, plus
//! private run-directory and atomic 0600 file helpers.

use crate::diag::{Diagnostic, PolyError, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const QUICKJS_VERSION: &str = "2026-06-04";
pub const QUICKJS_SNAPSHOT: &str =
    "sha256:b376e839b322978313d929fd20663b11ba58b75df5a46c126dd19ea2fa70ad2a";
pub const PROVENANCE_SCHEMA_VERSION: u32 = 1;
pub const CONFIG_SCHEMA_VERSION: u32 = 1;
pub const LOCK_SCHEMA_VERSION: u32 = 1;
pub const MACHINE_SCHEMA_VERSION: u32 = 1;
pub const PROTOCOL_VERSION: &str = "1.0";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Dev,
    Release,
    Unverified,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Origin::Dev => "dev",
            Origin::Release => "release",
            Origin::Unverified => "unverified",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunMode {
    Default,
    Locked,
    Frozen,
}

impl RunMode {
    pub fn as_str(self) -> &'static str {
        match self {
            RunMode::Default => "default",
            RunMode::Locked => "locked",
            RunMode::Frozen => "frozen",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Success,
    SuccessWithSkips,
    Failed,
    Cancelled,
    TimedOut,
    Skipped,
    ValidationFailed,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            RunStatus::Success => "success",
            RunStatus::SuccessWithSkips => "success_with_skips",
            RunStatus::Failed => "failed",
            RunStatus::Cancelled => "cancelled",
            RunStatus::TimedOut => "timed_out",
            RunStatus::Skipped => "skipped",
            RunStatus::ValidationFailed => "validation_failed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskKind {
    Native,
    Copy,
    Link,
    Exec,
    Group,
}

impl TaskKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TaskKind::Native => "native",
            TaskKind::Copy => "copy",
            TaskKind::Link => "link",
            TaskKind::Exec => "exec",
            TaskKind::Group => "group",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArtifactClassification {
    CoreComputed,
    PluginReported,
}

impl ArtifactClassification {
    pub fn as_str(self) -> &'static str {
        match self {
            ArtifactClassification::CoreComputed => "core-computed",
            ArtifactClassification::PluginReported => "plugin-reported",
        }
    }
}

#[derive(Clone, Debug)]
struct SourceInfo {
    commit: Option<String>,
    dirty: bool,
    origin: Origin,
}

#[derive(Clone, Debug)]
struct RunInfo {
    run_id: String,
    command: String,
    mode: RunMode,
    platform: String,
    status: RunStatus,
    exit_code: i32,
    started_at: Option<String>,
    finished_at: Option<String>,
}

#[derive(Clone, Debug)]
struct DeterminismInfo {
    clock: Option<String>,
    seed: Option<String>,
}

/// Builds a schema-valid provenance document.
#[derive(Clone, Debug)]
pub struct ProvenanceBuilder {
    schema_version: u32,
    polyorch_version: String,
    quickjs_version: String,
    quickjs_snapshot: String,
    config_schema: u32,
    lock_schema: u32,
    machine_schema: u32,
    protocol_version: String,
    source: SourceInfo,
    run: RunInfo,
    tasks: Vec<Value>,
    artifacts: Vec<Value>,
    secrets: Vec<String>,
    env_bindings: Vec<String>,
    determinism: Option<DeterminismInfo>,
    gate_results: Vec<Value>,
    parallel: Option<Value>,
}

impl ProvenanceBuilder {
    pub fn new(
        run_id: impl Into<String>,
        command: impl Into<String>,
        mode: RunMode,
        platform: impl Into<String>,
    ) -> Self {
        Self {
            schema_version: PROVENANCE_SCHEMA_VERSION,
            polyorch_version: env!("CARGO_PKG_VERSION").to_string(),
            quickjs_version: QUICKJS_VERSION.to_string(),
            quickjs_snapshot: QUICKJS_SNAPSHOT.to_string(),
            config_schema: CONFIG_SCHEMA_VERSION,
            lock_schema: LOCK_SCHEMA_VERSION,
            machine_schema: MACHINE_SCHEMA_VERSION,
            protocol_version: PROTOCOL_VERSION.to_string(),
            source: SourceInfo {
                commit: None,
                dirty: false,
                origin: Origin::Unverified,
            },
            run: RunInfo {
                run_id: run_id.into(),
                command: command.into(),
                mode,
                platform: platform.into(),
                status: RunStatus::Success,
                exit_code: 0,
                started_at: None,
                finished_at: None,
            },
            tasks: Vec::new(),
            artifacts: Vec::new(),
            secrets: Vec::new(),
            env_bindings: Vec::new(),
            determinism: None,
            gate_results: Vec::new(),
            parallel: None,
        }
    }

    pub fn quickjs(mut self, version: impl Into<String>, snapshot: impl Into<String>) -> Self {
        self.quickjs_version = version.into();
        self.quickjs_snapshot = snapshot.into();
        self
    }

    pub fn contracts(
        mut self,
        config_schema: u32,
        lock_schema: u32,
        machine_schema: u32,
        protocol_version: impl Into<String>,
    ) -> Self {
        self.config_schema = config_schema;
        self.lock_schema = lock_schema;
        self.machine_schema = machine_schema;
        self.protocol_version = protocol_version.into();
        self
    }

    pub fn source(mut self, origin: Origin, dirty: bool, commit: Option<&str>) -> Self {
        self.source = SourceInfo {
            commit: commit.map(str::to_string),
            dirty,
            origin,
        };
        self
    }

    pub fn run_result(
        mut self,
        status: RunStatus,
        exit_code: i32,
        started_at: Option<&str>,
        finished_at: Option<&str>,
    ) -> Result<Self> {
        if !(0..=3).contains(&exit_code) {
            return Err(PolyError::validation(Diagnostic::error(
                "POLYORCH_PROVENANCE_WRITE_FAILED",
                format!("exit code {exit_code} is outside 0..=3"),
            )));
        }
        self.run.status = status;
        self.run.exit_code = exit_code;
        self.run.started_at = started_at.map(str::to_string);
        self.run.finished_at = finished_at.map(str::to_string);
        Ok(self)
    }

    pub fn add_task(mut self, task: Value) -> Self {
        self.tasks.push(task);
        self
    }

    pub fn add_artifact(mut self, artifact: Value) -> Self {
        self.artifacts.push(artifact);
        self
    }

    pub fn secrets<I, S>(mut self, names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut set: std::collections::BTreeSet<String> = self.secrets.into_iter().collect();
        for name in names {
            let name = name.into();
            if !name.is_empty() {
                set.insert(name);
            }
        }
        self.secrets = set.into_iter().collect();
        self
    }

    pub fn env_bindings<I, S>(mut self, names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut set: std::collections::BTreeSet<String> = self.env_bindings.into_iter().collect();
        for name in names {
            let name = name.into();
            if !name.is_empty() {
                set.insert(name);
            }
        }
        self.env_bindings = set.into_iter().collect();
        self
    }

    pub fn determinism(mut self, clock: Option<&str>, seed: Option<&str>) -> Self {
        self.determinism = Some(DeterminismInfo {
            clock: clock.map(str::to_string),
            seed: seed.map(str::to_string),
        });
        self
    }

    pub fn parallel(mut self, value: Value) -> Self {
        self.parallel = Some(value);
        self
    }

    pub fn gate_result(
        mut self,
        name: impl Into<String>,
        status: &str,
        evidence: Option<&str>,
    ) -> Self {
        let mut entry = json!({
            "name": name.into(),
            "status": status,
        });
        if let Some(evidence) = evidence {
            entry["evidence"] = json!(evidence);
        }
        self.gate_results.push(entry);
        self
    }

    pub fn build(self) -> Value {
        let mut source = json!({
            "dirty": self.source.dirty,
            "origin": self.source.origin.as_str(),
        });
        if let Some(commit) = self.source.commit {
            source["commit"] = json!(commit);
        }
        let mut run = json!({
            "runId": self.run.run_id,
            "command": self.run.command,
            "mode": self.run.mode.as_str(),
            "platform": self.run.platform,
            "status": self.run.status.as_str(),
            "exitCode": self.run.exit_code,
        });
        if let Some(started_at) = self.run.started_at {
            run["startedAt"] = json!(started_at);
        }
        if let Some(finished_at) = self.run.finished_at {
            run["finishedAt"] = json!(finished_at);
        }
        if !self.env_bindings.is_empty() {
            run["envBindings"] = json!(self.env_bindings);
        }
        let mut document = json!({
            "schemaVersion": self.schema_version,
            "polyorch": { "version": self.polyorch_version },
            "quickjs": {
                "version": self.quickjs_version,
                "snapshot": self.quickjs_snapshot,
            },
            "contracts": {
                "configSchema": self.config_schema,
                "lockSchema": self.lock_schema,
                "machineSchema": self.machine_schema,
                "protocolVersion": self.protocol_version,
            },
            "source": source,
            "run": run,
            "tasks": self.tasks,
            "artifacts": self.artifacts,
            "secrets": {
                "names": self.secrets,
                "valuesRecorded": false,
            },
        });
        if let Some(determinism) = self.determinism {
            let mut obj = json!({ "timezone": "UTC" });
            if let Some(clock) = determinism.clock {
                obj["clock"] = json!(clock);
            }
            if let Some(seed) = determinism.seed {
                obj["seed"] = json!(seed);
            }
            document["determinism"] = obj;
        }
        if !self.gate_results.is_empty() {
            document["gateResults"] = json!(self.gate_results);
        }
        if let Some(parallel) = self.parallel {
            document["parallel"] = parallel;
        }
        document
    }
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Create a directory (and parents) and force its mode to 0700.
pub fn ensure_private_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(|err| PolyError::io("create private directory", &err))?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
        .map_err(|err| PolyError::io("chmod private directory", &err))
}

/// Atomically write `data` to `path` with 0600 permissions using a same-parent temp file.
pub fn write_private_file(path: &Path, data: &[u8]) -> Result<()> {
    let parent = path.parent().ok_or_else(|| {
        PolyError::validation(Diagnostic::error(
            "POLYORCH_PROVENANCE_WRITE_FAILED",
            format!("path {} has no parent directory", path.display()),
        ))
    })?;
    if !parent.as_os_str().is_empty() && !parent.exists() {
        ensure_private_dir(parent)?;
    }
    let file_name = path
        .file_name()
        .ok_or_else(|| {
            PolyError::validation(Diagnostic::error(
                "POLYORCH_PROVENANCE_WRITE_FAILED",
                format!("path {} has no file name", path.display()),
            ))
        })?
        .to_string_lossy()
        .into_owned();
    let mut last_error = None;
    for _ in 0..32 {
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp_name: OsString =
            format!(".{file_name}.tmp.{}.{counter}", std::process::id()).into();
        let temp_path = parent.join(&temp_name);
        let open = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp_path);
        let mut file = match open {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                last_error = Some(err);
                continue;
            }
            Err(err) => return Err(PolyError::io("create private temp file", &err)),
        };
        let result = (|| -> std::io::Result<()> {
            file.write_all(data)?;
            file.sync_all()?;
            fs::set_permissions(&temp_path, fs::Permissions::from_mode(0o600))?;
            drop(file);
            fs::rename(&temp_path, path)?;
            Ok(())
        })();
        if let Err(err) = result {
            let _ = fs::remove_file(&temp_path);
            return Err(PolyError::io("write private file", &err));
        }
        return Ok(());
    }
    Err(PolyError::io(
        "create private temp file",
        &last_error.unwrap_or_else(|| std::io::Error::other("retries exhausted")),
    ))
}

/// Atomically write pretty JSON with a trailing newline (0600).
pub fn write_private_json(path: &Path, value: &Value) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(|err| {
        PolyError::validation(Diagnostic::error(
            "POLYORCH_PROVENANCE_WRITE_FAILED",
            format!("failed to serialize provenance JSON: {err}"),
        ))
    })?;
    bytes.push(b'\n');
    write_private_file(path, &bytes)
}

/// Compute the private run directory path after validating the run id.
pub fn run_dir_path(workspace_root: &Path, run_id: &str) -> Result<PathBuf> {
    let valid = !run_id.is_empty()
        && run_id.len() <= 128
        && !run_id.contains("..")
        && !run_id.starts_with('.')
        && !run_id.ends_with('.')
        && run_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    if !valid {
        return Err(PolyError::validation(Diagnostic::error(
            "POLYORCH_PROVENANCE_WRITE_FAILED",
            format!("invalid run id {run_id:?}"),
        )));
    }
    Ok(workspace_root.join(".polyorch").join("runs").join(run_id))
}

/// Create `.polyorch/runs/<run-id>/` with 0700 permissions and no symlink components.
pub fn create_run_dir(workspace_root: &Path, run_id: &str) -> Result<PathBuf> {
    let path = run_dir_path(workspace_root, run_id)?;
    if !workspace_root.exists() {
        fs::create_dir_all(workspace_root)
            .map_err(|error| PolyError::io("create workspace root", &error))?;
    }
    let rel = format!(".polyorch/runs/{run_id}");
    crate::state_fs::ensure_private_dir(workspace_root, ".polyorch")?;
    crate::state_fs::ensure_private_dir(workspace_root, ".polyorch/runs")?;
    crate::state_fs::ensure_private_dir(workspace_root, &rel)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn builder_emits_required_schema_fields_and_permissions() {
        let value = ProvenanceBuilder::new("r1", "build", RunMode::Frozen, "linux-x64")
            .source(Origin::Dev, true, Some("abc123"))
            .secrets(["TOKEN"])
            .determinism(Some("2026-12-21T00:00:00Z"), Some("42"))
            .gate_result("unit", "pass", Some("cargo test"))
            .build();
        assert_eq!(value["schemaVersion"], 1);
        assert_eq!(value["polyorch"]["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(value["quickjs"]["version"], QUICKJS_VERSION);
        assert!(value["quickjs"]["snapshot"]
            .as_str()
            .unwrap()
            .starts_with("sha256:"));
        assert_eq!(value["contracts"]["protocolVersion"], "1.0");
        assert_eq!(value["source"]["origin"], "dev");
        assert_eq!(value["run"]["status"], "success");
        assert_eq!(value["secrets"]["valuesRecorded"], false);
        assert_eq!(value["secrets"]["names"], json!(["TOKEN"]));
        assert_eq!(value["determinism"]["timezone"], "UTC");
        assert!(value.get("gateResults").is_some());

        let dir = std::env::temp_dir().join(format!("polyorch-prov-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let run_dir = create_run_dir(&dir, "r1").unwrap();
        assert_eq!(
            fs::metadata(&run_dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let file = run_dir.join("provenance.json");
        write_private_json(&file, &value).unwrap();
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let parsed: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(parsed, value);
        assert!(run_dir_path(&dir, "../evil").is_err());
        assert!(run_dir_path(&dir, ".").is_err());
        assert!(run_dir_path(&dir, ".hidden").is_err());
        assert!(run_dir_path(&dir, "trail.").is_err());
        fs::remove_dir_all(&dir).ok();
    }
}
