//! Closed static `polyorch.toml` schema v1 parser and validator.

use serde::de::Error as DeError;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::path::Path;

const CANONICAL_PLATFORMS: [&str; 7] = [
    "linux-x64",
    "linux-arm64",
    "macos-x64",
    "macos-arm64",
    "windows-x64",
    "android-arm64",
    "ios-arm64",
];
/// Shared action/verb metadata consumed by the config validator, adapters,
/// CLI planner, and TUI. This is the single source for the standard verb set
/// and adapter-declared default action prerequisites.
pub mod action_meta {
    pub const STANDARD_VERBS: [&str; 8] = [
        "configure",
        "build",
        "test",
        "pack",
        "clean",
        "run",
        "install",
        "deploy",
    ];

    pub fn is_standard_verb(value: &str) -> bool {
        STANDARD_VERBS.contains(&value)
    }

    /// Default same-target prerequisite edges for built-in adapters.
    pub fn adapter_default_prerequisites(adapter: &str, verb: &str) -> &'static [&'static str] {
        match (adapter, verb) {
            ("cmake", "build") => &["configure"],
            ("cmake", "test" | "pack" | "run") => &["build"],
            ("cmake", "install") => &["pack"],
            ("process", "deploy") => &["pack"],
            _ => &[],
        }
    }
}

const VERBS: [&str; 8] = action_meta::STANDARD_VERBS;
const ACTION_PERMISSIONS: [&str; 1] = ["process"];
const PLUGIN_KINDS: [&str; 4] = ["adapter", "environment", "dependency", "execution"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    pub code: String,
    pub message: String,
}

impl ConfigError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for ConfigError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workspace {
    pub name: String,
    pub schema: u32,
    pub polyorch: String,
    #[serde(default)]
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Defaults {
    #[serde(default)]
    pub env: Option<String>,
    #[serde(default)]
    pub exec: Option<String>,
    #[serde(default)]
    pub deps: Option<String>,
    #[serde(default)]
    pub toolchain: Option<String>,
    #[serde(default)]
    pub platform_set: Option<String>,
}

/// Parsed value of a `[parallel]` setting: `"auto"` or an explicit job/worker count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ParallelSetting {
    #[default]
    Auto,
    Fixed(u32),
}

impl Serialize for ParallelSetting {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Auto => serializer.serialize_str("auto"),
            Self::Fixed(n) => serializer.serialize_u32(*n),
        }
    }
}

impl<'de> Deserialize<'de> for ParallelSetting {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SettingVisitor;
        impl<'de> serde::de::Visitor<'de> for SettingVisitor {
            type Value = ParallelSetting;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("\"auto\" or an integer 1..=256")
            }
            fn visit_str<E: DeError>(self, value: &str) -> Result<Self::Value, E> {
                if value == "auto" {
                    Ok(ParallelSetting::Auto)
                } else {
                    Err(E::custom(format!(
                        "POLYORCH_CONFIG_INVALID_VALUE: parallel setting must be \"auto\" or an integer 1..=256 (got {value:?})"
                    )))
                }
            }
            fn visit_u64<E: DeError>(self, value: u64) -> Result<Self::Value, E> {
                if (1..=256).contains(&value) {
                    Ok(ParallelSetting::Fixed(value as u32))
                } else {
                    Err(E::custom(format!(
                        "POLYORCH_CONFIG_INVALID_VALUE: parallel setting must be 1..=256 (got {value})"
                    )))
                }
            }
            fn visit_i64<E: DeError>(self, value: i64) -> Result<Self::Value, E> {
                if (1..=256).contains(&value) {
                    Ok(ParallelSetting::Fixed(value as u32))
                } else {
                    Err(E::custom(format!(
                        "POLYORCH_CONFIG_INVALID_VALUE: parallel setting must be 1..=256 (got {value})"
                    )))
                }
            }
        }
        deserializer.deserialize_any(SettingVisitor)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parallel {
    #[serde(default)]
    pub jobs: ParallelSetting,
    #[serde(default)]
    pub workers: ParallelSetting,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct PrerequisiteDistroConstraint {
    pub id: String,
    #[serde(default)]
    pub version_min: Option<String>,
    #[serde(default)]
    pub version_max: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct PlatformPrerequisites {
    #[serde(default)]
    pub libc: Option<String>,
    #[serde(default)]
    pub glibc_min: Option<String>,
    #[serde(default)]
    pub libstdcxx_min: Option<String>,
    #[serde(default)]
    pub linux_kernel_min: Option<String>,
    #[serde(default)]
    pub distro_constraint: Option<PrerequisiteDistroConstraint>,
}

impl PlatformPrerequisites {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if let Some(libc) = &self.libc {
            if !matches!(libc.as_str(), "glibc" | "musl" | "static") {
                return Err(invalid_value(format!(
                    "prerequisite libc must be glibc, musl, or static (got {libc:?})"
                )));
            }
        }
        if let Some(glibc) = &self.glibc_min {
            if !is_short_version(glibc) {
                return Err(invalid_value(format!(
                    "prerequisite glibc_min must be <major>.<minor>[.<patch>] (got {glibc:?})"
                )));
            }
        }
        if let Some(libstdcxx) = &self.libstdcxx_min {
            let (prefix, version) = libstdcxx.split_once('_').ok_or_else(|| {
                invalid_value(format!(
                    "prerequisite libstdcxx_min must be GLIBCXX_<v> or CXXABI_<v> (got {libstdcxx:?})"
                ))
            })?;
            if !matches!(prefix, "GLIBCXX" | "CXXABI") || !is_short_version(version) {
                return Err(invalid_value(format!(
                    "prerequisite libstdcxx_min must be GLIBCXX_<v> or CXXABI_<v> (got {libstdcxx:?})"
                )));
            }
        }
        if let Some(kernel) = &self.linux_kernel_min {
            if !is_short_version(kernel) {
                return Err(invalid_value(format!(
                    "prerequisite linux_kernel_min must be <major>.<minor>[.<patch>] (got {kernel:?})"
                )));
            }
        }
        if let Some(distro) = &self.distro_constraint {
            if !is_prereq_distro_id(&distro.id) {
                return Err(invalid_value(format!(
                    "prerequisite distro_constraint.id is invalid (got {:?})",
                    distro.id
                )));
            }
            for (field, value) in [
                ("version_min", &distro.version_min),
                ("version_max", &distro.version_max),
            ] {
                if let Some(value) = value {
                    if !is_prereq_distro_version(value) {
                        return Err(invalid_value(format!(
                            "prerequisite distro_constraint.{field} is invalid (got {value:?})"
                        )));
                    }
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceSelectorMatch {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub api_level: Option<u32>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub runtime: Option<String>,
    #[serde(default)]
    pub os_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceSelector {
    #[serde(default)]
    pub avd: Option<String>,
    #[serde(default)]
    pub serial: Option<String>,
    #[serde(default)]
    pub udid: Option<String>,
    #[serde(default, rename = "match")]
    pub match_: Option<DeviceSelectorMatch>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceProvision {
    #[serde(default)]
    pub device: Option<String>,
    #[serde(default)]
    pub system_image: Option<String>,
    #[serde(default)]
    pub device_type: Option<String>,
    #[serde(default)]
    pub runtime: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceProfile {
    pub provider: String,
    pub kind: String,
    pub selector: DeviceSelector,
    #[serde(default)]
    pub env: Option<String>,
    #[serde(default)]
    pub boot_args: Vec<String>,
    #[serde(default)]
    pub timeout_secs: Option<u32>,
    #[serde(default)]
    pub requires_host: Option<String>,
    #[serde(default)]
    pub sdk_root: Option<String>,
    #[serde(default)]
    pub developer_dir: Option<String>,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub provision: Option<DeviceProvision>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceArtifactBinding {
    pub kind: String,
    pub verb: String,
    #[serde(rename = "ref")]
    pub ref_: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetDeviceBinding {
    #[serde(default)]
    pub device: Option<String>,
    pub artifact: DeviceArtifactBinding,
    pub app_id: String,
    #[serde(default)]
    pub activity: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub adapter: String,
    pub manifest: String,
    #[serde(default)]
    pub preset: Option<String>,
    #[serde(default)]
    pub native_target: Option<String>,
    #[serde(default)]
    pub package: Option<String>,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub all_features: Option<bool>,
    #[serde(default)]
    pub no_default_features: Option<bool>,
    #[serde(default)]
    pub env: Option<String>,
    #[serde(default)]
    pub exec: Option<String>,
    #[serde(default)]
    pub deps: Option<String>,
    #[serde(default)]
    pub package_manager: Option<String>,
    #[serde(default)]
    pub needs: Vec<String>,
    #[serde(default)]
    pub platforms: Vec<String>,
    #[serde(default)]
    pub platform_set: Option<String>,
    #[serde(default)]
    pub requires_host: Option<String>,
    #[serde(default)]
    pub prerequisites: Option<PlatformPrerequisites>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub actions: BTreeMap<String, TargetActionBinding>,
    #[serde(default)]
    pub device: Option<TargetDeviceBinding>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetActionBinding {
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub out_dir: Option<String>,
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default)]
    pub destination: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub pass_env: Vec<String>,
    #[serde(default)]
    pub secrets: Vec<String>,
    #[serde(default)]
    pub timeout: Option<String>,
    #[serde(default)]
    pub requires: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionDecl {
    pub runtime: String,
    pub script: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub inputs: Vec<String>,
    #[serde(default)]
    pub outputs: Vec<String>,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub pass_env: Vec<String>,
    #[serde(default)]
    pub secrets: Vec<String>,
    #[serde(default)]
    pub timeout: Option<String>,
    #[serde(default)]
    pub limits: Option<Limits>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BundleLayout {
    #[default]
    Auto,
    Merged,
    Isolated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleMember {
    pub target: String,
    #[serde(default)]
    pub slot: Option<String>,
    #[serde(default)]
    pub dest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    pub members: Vec<BundleMember>,
    #[serde(default)]
    pub layout: BundleLayout,
    #[serde(default)]
    pub out_dir: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlatformSet {
    pub platforms: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvBinding {
    pub provider: String,
    #[serde(default)]
    pub manifest: Option<String>,
    #[serde(default)]
    pub lockfile: Option<String>,
    #[serde(default)]
    pub environment: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DepBinding {
    pub provider: String,
    #[serde(default)]
    pub manifest: Option<String>,
    #[serde(default)]
    pub lockfile: Option<String>,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub triplet: Option<String>,
    #[serde(default)]
    pub toolchain: Option<String>,
    #[serde(default)]
    pub tool: Option<String>,
    #[serde(default)]
    pub tool_version: Option<String>,
    #[serde(default)]
    pub conan_home: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecBinding {
    pub provider: String,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub digest: Option<String>,
    #[serde(default)]
    pub uid: Option<u32>,
    #[serde(default)]
    pub gid: Option<u32>,
    #[serde(default)]
    pub network: Option<String>,
    #[serde(default)]
    pub mounts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plugin {
    pub kind: String,
    pub command: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub pass_env: Vec<String>,
    #[serde(default)]
    pub secrets: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    #[serde(default)]
    pub time: Option<String>,
    #[serde(default)]
    pub memory: Option<String>,
    #[serde(default)]
    pub stack: Option<String>,
    #[serde(default)]
    pub ticks: Option<u64>,
    #[serde(default)]
    pub log_buffer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Task {
    pub kind: TaskKind,
    pub target: Option<String>,
    pub verb: Option<String>,
    pub from: Vec<String>,
    pub to: Option<String>,
    pub exclude: Vec<String>,
    pub replace: bool,
    pub mode: Option<String>,
    pub command: Vec<String>,
    pub script: Option<String>,
    pub runtime: Option<String>,
    pub args: Vec<String>,
    pub needs: Vec<String>,
    pub platforms: Vec<String>,
    pub platform_set: Option<String>,
    pub prerequisites: Option<PlatformPrerequisites>,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub cwd: Option<String>,
    pub env: BTreeMap<String, String>,
    pub pass_env: Vec<String>,
    pub secrets: Vec<String>,
    pub timeout: Option<String>,
    pub exclusive: bool,
    pub limits: Option<Limits>,
    pub env_binding: Option<String>,
    pub exec_binding: Option<String>,
    pub deps_binding: Option<String>,
}

impl Task {
    pub fn needs(&self) -> &[String] {
        &self.needs
    }

    pub fn platforms(&self) -> &[String] {
        &self.platforms
    }

    pub fn inputs(&self) -> &[String] {
        &self.inputs
    }

    pub fn outputs(&self) -> &[String] {
        &self.outputs
    }

    pub fn pass_env(&self) -> &[String] {
        &self.pass_env
    }

    pub fn secrets(&self) -> &[String] {
        &self.secrets
    }

    pub fn env(&self) -> &BTreeMap<String, String> {
        &self.env
    }

    /// Declared outputs including the implicit `to` output for copy/link tasks.
    pub fn effective_outputs(&self) -> Vec<String> {
        match self.kind {
            TaskKind::Copy | TaskKind::Link => self.to.iter().cloned().collect(),
            _ => self.outputs.clone(),
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum FromSpec {
    One(String),
    Many(Vec<String>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTask {
    kind: TaskKind,
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    verb: Option<String>,
    #[serde(default)]
    from: Option<FromSpec>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    exclude: Option<Vec<String>>,
    #[serde(default)]
    replace: Option<bool>,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    command: Option<Vec<String>>,
    #[serde(default)]
    script: Option<String>,
    #[serde(default)]
    runtime: Option<String>,
    #[serde(default)]
    args: Option<Vec<String>>,
    #[serde(default)]
    needs: Option<Vec<String>>,
    #[serde(default)]
    platforms: Option<Vec<String>>,
    #[serde(default)]
    platform_set: Option<String>,
    #[serde(default)]
    prerequisites: Option<PlatformPrerequisites>,
    #[serde(default)]
    inputs: Option<Vec<String>>,
    #[serde(default)]
    outputs: Option<Vec<String>>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    env: Option<BTreeMap<String, String>>,
    #[serde(default)]
    pass_env: Option<Vec<String>>,
    #[serde(default)]
    secrets: Option<Vec<String>>,
    #[serde(default)]
    timeout: Option<String>,
    #[serde(default)]
    exclusive: Option<bool>,
    #[serde(default)]
    limits: Option<Limits>,
    #[serde(default)]
    env_binding: Option<String>,
    #[serde(default)]
    exec_binding: Option<String>,
    #[serde(default)]
    deps_binding: Option<String>,
}

impl<'de> Deserialize<'de> for Task {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawTask::deserialize(deserializer)?;
        Task::from_raw(raw).map_err(D::Error::custom)
    }
}

fn missing_key(field: &str, kind: &str) -> String {
    format!("POLYORCH_CONFIG_MISSING_KEY: `{kind}` task requires `{field}`")
}

fn task_invalid(message: impl Into<String>) -> String {
    format!("POLYORCH_CONFIG_INVALID_VALUE: {}", message.into())
}

impl Task {
    fn from_raw(raw: RawTask) -> Result<Self, String> {
        let kind = raw.kind;
        let kind_name = kind.as_str();
        let from_present = raw.from.is_some();
        let from_is_many = matches!(raw.from, Some(FromSpec::Many(_)));
        let command_present = raw.command.is_some();
        let script_present = raw.script.is_some();
        let runtime_present = raw.runtime.is_some();
        let args_present = raw.args.is_some();
        let needs_present = raw.needs.is_some();
        let present = [
            ("target", raw.target.is_some()),
            ("verb", raw.verb.is_some()),
            ("from", from_present),
            ("to", raw.to.is_some()),
            ("exclude", raw.exclude.is_some()),
            ("replace", raw.replace.is_some()),
            ("mode", raw.mode.is_some()),
            ("command", command_present),
            ("script", script_present),
            ("runtime", runtime_present),
            ("args", args_present),
            ("inputs", raw.inputs.is_some()),
            ("outputs", raw.outputs.is_some()),
            ("cwd", raw.cwd.is_some()),
            ("env", raw.env.is_some()),
            ("pass_env", raw.pass_env.is_some()),
            ("secrets", raw.secrets.is_some()),
            ("timeout", raw.timeout.is_some()),
            ("exclusive", raw.exclusive.is_some()),
            ("limits", raw.limits.is_some()),
            ("prerequisites", raw.prerequisites.is_some()),
        ];
        let allowed: &[&str] = match kind {
            TaskKind::Native => &[
                "target",
                "verb",
                "inputs",
                "outputs",
                "cwd",
                "env",
                "pass_env",
                "secrets",
                "timeout",
                "exclusive",
                "limits",
                "prerequisites",
            ],
            TaskKind::Copy => &[
                "from",
                "to",
                "exclude",
                "replace",
                "timeout",
                "exclusive",
                "prerequisites",
            ],
            TaskKind::Link => &[
                "from",
                "to",
                "replace",
                "mode",
                "timeout",
                "exclusive",
                "prerequisites",
            ],
            TaskKind::Exec => &[
                "command",
                "script",
                "runtime",
                "args",
                "inputs",
                "outputs",
                "cwd",
                "env",
                "pass_env",
                "secrets",
                "timeout",
                "exclusive",
                "limits",
                "prerequisites",
            ],
            TaskKind::Group => &["prerequisites"],
        };
        for (field, is_present) in present {
            if is_present && !allowed.contains(&field) {
                return Err(task_invalid(format!(
                    "field `{field}` is not allowed for task kind `{kind_name}`"
                )));
            }
        }

        let from = match raw.from {
            Some(FromSpec::One(s)) => vec![s],
            Some(FromSpec::Many(list)) => list,
            None => Vec::new(),
        };
        let task = Task {
            kind,
            target: raw.target,
            verb: raw.verb,
            from,
            to: raw.to,
            exclude: raw.exclude.unwrap_or_default(),
            replace: raw.replace.unwrap_or(false),
            mode: raw.mode,
            command: raw.command.unwrap_or_default(),
            script: raw.script,
            runtime: raw.runtime,
            args: raw.args.unwrap_or_default(),
            needs: raw.needs.unwrap_or_default(),
            platforms: raw.platforms.unwrap_or_default(),
            platform_set: raw.platform_set,
            prerequisites: raw.prerequisites,
            inputs: raw.inputs.unwrap_or_default(),
            outputs: raw.outputs.unwrap_or_default(),
            cwd: raw.cwd,
            env: raw.env.unwrap_or_default(),
            pass_env: raw.pass_env.unwrap_or_default(),
            secrets: raw.secrets.unwrap_or_default(),
            timeout: raw.timeout,
            exclusive: raw.exclusive.unwrap_or(false),
            limits: raw.limits,
            env_binding: raw.env_binding,
            exec_binding: raw.exec_binding,
            deps_binding: raw.deps_binding,
        };

        match kind {
            TaskKind::Native => {
                if task.target.is_none() {
                    return Err(missing_key("target", kind_name));
                }
                if task.verb.is_none() {
                    return Err(missing_key("verb", kind_name));
                }
            }
            TaskKind::Copy => {
                if !from_present {
                    return Err(missing_key("from", kind_name));
                }
                if task.from.is_empty() {
                    return Err(task_invalid("copy `from` must not be empty"));
                }
                if task.to.is_none() {
                    return Err(missing_key("to", kind_name));
                }
            }
            TaskKind::Link => {
                if task.mode.is_none() {
                    return Err(missing_key("mode", kind_name));
                }
                if !from_present {
                    return Err(missing_key("from", kind_name));
                }
                if from_is_many {
                    return Err(task_invalid("link `from` must be a single string"));
                }
                if task.to.is_none() {
                    return Err(missing_key("to", kind_name));
                }
            }
            TaskKind::Exec => {
                if !command_present && !script_present {
                    return Err(missing_key("command or script", kind_name));
                }
                if command_present && task.command.is_empty() {
                    return Err(task_invalid("exec `command` must not be empty"));
                }
                if command_present && (script_present || runtime_present || args_present) {
                    return Err(task_invalid(
                        "exec must specify either `command` or `script`+`runtime`, not both",
                    ));
                }
                if command_present && task.command.iter().any(String::is_empty) {
                    return Err(task_invalid("exec `command` entries must be non-empty"));
                }
                if script_present {
                    match task.runtime.as_deref() {
                        Some("js") => {}
                        Some(other) => {
                            return Err(task_invalid(format!(
                                "exec `runtime` must be `js`, got `{other}`"
                            )))
                        }
                        None => return Err(missing_key("runtime", kind_name)),
                    }
                } else if runtime_present || args_present {
                    return Err(task_invalid("exec `runtime`/`args` require `script`"));
                }
            }
            TaskKind::Group => {
                if !needs_present {
                    return Err(missing_key("needs", kind_name));
                }
            }
        }
        Ok(task)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub workspace: Workspace,
    #[serde(default)]
    pub defaults: Defaults,
    #[serde(default)]
    pub parallel: Parallel,
    #[serde(default)]
    pub targets: BTreeMap<String, Target>,
    #[serde(default)]
    pub tasks: BTreeMap<String, Task>,
    #[serde(default)]
    pub env: BTreeMap<String, EnvBinding>,
    #[serde(default)]
    pub deps: BTreeMap<String, DepBinding>,
    #[serde(default)]
    pub exec: BTreeMap<String, ExecBinding>,
    #[serde(default)]
    pub platform_sets: BTreeMap<String, PlatformSet>,
    #[serde(default)]
    pub plugins: BTreeMap<String, Plugin>,
    #[serde(default)]
    pub actions: BTreeMap<String, ActionDecl>,
    #[serde(default)]
    pub bundles: BTreeMap<String, Bundle>,
    #[serde(default)]
    pub devices: BTreeMap<String, DeviceProfile>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SelectorKind {
    Target,
    Task,
    Artifact,
    Bundle,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selector {
    pub kind: SelectorKind,
    pub id: String,
    pub target: Option<String>,
    pub artifact: Option<String>,
    pub verb: Option<String>,
}

fn invalid_value(message: impl Into<String>) -> ConfigError {
    ConfigError::new("POLYORCH_CONFIG_INVALID_VALUE", message)
}

fn unknown_env_binding(message: impl Into<String>) -> ConfigError {
    ConfigError::new("POLYORCH_CONFIG_UNKNOWN_ENV_BINDING", message)
}

fn unknown_ref(message: impl Into<String>) -> ConfigError {
    ConfigError::new("POLYORCH_CONFIG_UNKNOWN_REF", message)
}

fn invalid_path(message: impl Into<String>) -> ConfigError {
    ConfigError::new("POLYORCH_CONFIG_INVALID_PATH", message)
}

fn glob_escape(message: impl Into<String>) -> ConfigError {
    ConfigError::new("POLYORCH_TASK_GLOB_ESCAPE", message)
}

fn glob_invalid(message: impl Into<String>) -> ConfigError {
    ConfigError::new("POLYORCH_TASK_GLOB_INVALID", message)
}

fn is_short_version(value: &str) -> bool {
    let parts: Vec<&str> = value.split('.').collect();
    (parts.len() == 2 || parts.len() == 3)
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()))
}

fn is_prereq_distro_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.bytes().enumerate().all(|(index, b)| {
            if index == 0 {
                b.is_ascii_lowercase() || b.is_ascii_digit()
            } else {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
            }
        })
}

fn is_prereq_distro_version(value: &str) -> bool {
    !value.is_empty()
        && value.as_bytes()[0].is_ascii_digit()
        && value.bytes().all(|b| {
            b.is_ascii_digit() || b.is_ascii_alphabetic() || matches!(b, b'.' | b'_' | b'-')
        })
}

fn is_id(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

fn is_env_var(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_secret_name(s: &str) -> bool {
    if s.is_empty() || s.len() > 128 {
        return false;
    }
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_uppercase() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

fn is_workspace_relative(s: &str) -> bool {
    if s.is_empty() || s.contains('\0') || s.starts_with('/') {
        return false;
    }
    !s.split('/').any(|segment| segment == "..")
}

fn validate_path(field: &str, value: &str) -> Result<(), ConfigError> {
    if is_workspace_relative(value) {
        Ok(())
    } else {
        Err(invalid_path(format!(
            "`{field}` must be a workspace-relative path without `..`: `{value}`"
        )))
    }
}

fn validate_glob(field: &str, value: &str) -> Result<(), ConfigError> {
    if value.is_empty() || value.starts_with('/') || value.split('/').any(|s| s == "..") {
        return Err(glob_escape(format!(
            "`{field}` glob escapes the workspace: `{value}`"
        )));
    }
    if value.contains('\0') || value.contains('{') || value.contains('}') {
        return Err(glob_invalid(format!(
            "`{field}` uses unsupported glob syntax: `{value}`"
        )));
    }
    let mut in_class = false;
    let mut class_open = false;
    let bytes = value.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        match ch {
            '[' => {
                if in_class {
                    return Err(glob_invalid(format!(
                        "`{field}` has nested character classes: `{value}`"
                    )));
                }
                in_class = true;
                class_open = true;
            }
            ']' => {
                if !in_class || !class_open {
                    return Err(glob_invalid(format!(
                        "`{field}` has an unbalanced `]`: `{value}`"
                    )));
                }
                in_class = false;
            }
            '@' | '!' | '+' | '?' | '*' if i + 1 < bytes.len() && bytes[i + 1] == b'(' => {
                return Err(glob_invalid(format!(
                    "`{field}` uses unsupported extglob syntax: `{value}`"
                )));
            }
            _ => {}
        }
        i += 1;
    }
    if class_open {
        return Err(glob_invalid(format!(
            "`{field}` has an unterminated character class: `{value}`"
        )));
    }
    Ok(())
}

fn is_duration(s: &str) -> bool {
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return false;
    }
    matches!(&s[digits..], "ms" | "s" | "m" | "h")
}

fn is_size(s: &str) -> bool {
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return false;
    }
    matches!(&s[digits..], "B" | "KiB" | "MiB" | "GiB")
}

fn is_platform(s: &str) -> bool {
    CANONICAL_PLATFORMS.contains(&s)
}

fn is_verb(s: &str) -> bool {
    VERBS.contains(&s)
}

fn is_target_action(config: &Config, target_id: &str, action: &str) -> bool {
    if is_verb(action) {
        return true;
    }
    config
        .targets
        .get(target_id)
        .map(|target| target.actions.contains_key(action))
        .unwrap_or(false)
}

fn is_artifact_id(s: &str) -> bool {
    if s.is_empty() || s.contains("..") {
        return false;
    }
    s.split('/').all(|seg| {
        !seg.is_empty()
            && seg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-')
    })
}

fn is_native_name(s: &str) -> bool {
    if s.is_empty() || s.starts_with('-') {
        return false;
    }
    s.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+' | b'/' | b':' | b'@')
    })
}

fn is_version_literal(s: &str) -> bool {
    // ^[0-9]+(\.[0-9]+){0,2}([-+][0-9A-Za-z.-]+)?$
    let mut parts = s.splitn(2, ['-', '+']);
    let core = parts.next().unwrap_or("");
    let suffix = parts.next();
    let segments: Vec<&str> = core.split('.').collect();
    if segments.is_empty() || segments.len() > 3 {
        return false;
    }
    if !segments
        .iter()
        .all(|seg| !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    match suffix {
        None => true,
        Some(suf) => {
            !suf.is_empty()
                && suf
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        }
    }
}

/// Parse a version core (`X[.Y[.Z]]`) into a padded triple.
fn version_core(s: &str) -> Option<(u64, u64, u64, usize)> {
    let core = s.split_once(['-', '+']).map(|(c, _)| c).unwrap_or(s);
    let parts: Vec<&str> = core.split('.').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let mut nums = [0u64; 3];
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        nums[i] = part.parse().ok()?;
    }
    Some((nums[0], nums[1], nums[2], parts.len()))
}

fn cmp_triple(a: (u64, u64, u64), b: (u64, u64, u64)) -> std::cmp::Ordering {
    a.cmp(&b)
}

fn clause_satisfied(version: (u64, u64, u64), clause: &str) -> Option<bool> {
    let clause = clause.trim();
    if clause.is_empty() {
        return None;
    }
    let (op, rest) = if let Some(r) = clause.strip_prefix(">=") {
        (">=", r)
    } else if let Some(r) = clause.strip_prefix("<=") {
        ("<=", r)
    } else if let Some(r) = clause.strip_prefix('>') {
        (">", r)
    } else if let Some(r) = clause.strip_prefix('<') {
        ("<", r)
    } else if let Some(r) = clause.strip_prefix('=') {
        ("=", r)
    } else if let Some(r) = clause.strip_prefix('^') {
        ("^", r)
    } else if let Some(r) = clause.strip_prefix('~') {
        ("~", r)
    } else {
        ("", clause)
    };
    let (maj, min, pat, len) = version_core(rest)?;
    let v = (maj, min, pat);
    let order = cmp_triple(version, v);
    match op {
        ">=" => Some(order != std::cmp::Ordering::Less),
        "<=" => Some(order != std::cmp::Ordering::Greater),
        ">" => Some(order == std::cmp::Ordering::Greater),
        "<" => Some(order == std::cmp::Ordering::Less),
        "=" => Some(order == std::cmp::Ordering::Equal),
        "^" => {
            let upper = if maj > 0 {
                (maj + 1, 0, 0)
            } else if len >= 2 && min > 0 {
                (0, min + 1, 0)
            } else if len >= 3 {
                (0, 0, pat + 1)
            } else {
                (1, 0, 0)
            };
            Some(
                order != std::cmp::Ordering::Less
                    && cmp_triple(version, upper) == std::cmp::Ordering::Less,
            )
        }
        "~" => {
            let upper = (maj, min + 1, 0);
            Some(
                order != std::cmp::Ordering::Less
                    && cmp_triple(version, upper) == std::cmp::Ordering::Less,
            )
        }
        "" if len < 3 => {
            // Shorthand `0.1` => `>=0.1.0,<0.2.0`; `1` => `>=1.0.0,<2.0.0`.
            let upper = if len == 1 {
                (maj + 1, 0, 0)
            } else {
                (maj, min + 1, 0)
            };
            Some(
                order != std::cmp::Ordering::Less
                    && cmp_triple(version, upper) == std::cmp::Ordering::Less,
            )
        }
        "" => Some(order == std::cmp::Ordering::Equal),
        _ => None,
    }
}

/// Evaluate a workspace `polyorch` semver requirement against the running CLI version.
pub fn version_satisfies(version: &str, requirement: &str) -> bool {
    let Some((maj, min, pat, _)) = version_core(version) else {
        return false;
    };
    let v = (maj, min, pat);
    let mut saw_clause = false;
    for clause in requirement.split(',') {
        match clause_satisfied(v, clause) {
            Some(true) => saw_clause = true,
            _ => return false,
        }
    }
    saw_clause
}

fn is_version_req(s: &str) -> bool {
    // ^(>=|<=|>|<|=|\^|~)?[0-9]+(\.[0-9]+){0,2}(,[<>=^~]+[0-9]+(\.[0-9]+){0,2})*$
    fn parse_core(s: &str) -> Option<&str> {
        let digits = s.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        let mut rest = &s[digits..];
        for _ in 0..2 {
            if let Some(after) = rest.strip_prefix('.') {
                let d = after.bytes().take_while(u8::is_ascii_digit).count();
                if d == 0 {
                    return None;
                }
                rest = &after[d..];
            } else {
                break;
            }
        }
        Some(rest)
    }
    let rest = s
        .strip_prefix(">=")
        .or_else(|| s.strip_prefix("<="))
        .or_else(|| s.strip_prefix('>'))
        .or_else(|| s.strip_prefix('<'))
        .or_else(|| s.strip_prefix('='))
        .or_else(|| s.strip_prefix('^'))
        .or_else(|| s.strip_prefix('~'))
        .unwrap_or(s);
    let Some(mut rest) = parse_core(rest) else {
        return false;
    };
    while let Some(after_comma) = rest.strip_prefix(',') {
        let ops = after_comma
            .bytes()
            .take_while(|b| matches!(b, b'<' | b'>' | b'=' | b'^' | b'~'))
            .count();
        if ops == 0 {
            return false;
        }
        let Some(next) = parse_core(&after_comma[ops..]) else {
            return false;
        };
        rest = next;
    }
    rest.is_empty()
}

fn validate_id(field: &str, value: &str) -> Result<(), ConfigError> {
    if is_id(value) {
        Ok(())
    } else {
        Err(invalid_value(format!(
            "`{field}` must match ^[a-z][a-z0-9_-]*$: `{value}`"
        )))
    }
}

fn validate_limits(limits: &Limits) -> Result<(), ConfigError> {
    if let Some(time) = &limits.time {
        if !is_duration(time) {
            return Err(invalid_value(format!(
                "limits.time is not a valid duration: `{time}`"
            )));
        }
    }
    for (name, value) in [
        ("memory", limits.memory.as_deref()),
        ("stack", limits.stack.as_deref()),
        ("log_buffer", limits.log_buffer.as_deref()),
    ] {
        if let Some(v) = value {
            if !is_size(v) {
                return Err(invalid_value(format!(
                    "limits.{name} is not a valid size: `{v}`"
                )));
            }
        }
    }
    if let Some(ticks) = limits.ticks {
        if ticks < 1 {
            return Err(invalid_value("limits.ticks must be a positive integer"));
        }
    }
    Ok(())
}

fn validate_pass_env(field: &str, values: &[String]) -> Result<(), ConfigError> {
    for value in values {
        if !is_env_var(value) {
            return Err(invalid_value(format!(
                "`{field}` entry is not a valid environment variable name: `{value}`"
            )));
        }
    }
    Ok(())
}

fn validate_secrets(field: &str, values: &[String]) -> Result<(), ConfigError> {
    for value in values {
        if !is_secret_name(value) {
            return Err(invalid_value(format!(
                "`{field}` entry is not a valid secret name: `{value}`"
            )));
        }
    }
    Ok(())
}

fn validate_platform_list(field: &str, values: &[String]) -> Result<(), ConfigError> {
    for value in values {
        if !is_platform(value) {
            return Err(ConfigError::new(
                "POLYORCH_CONFIG_UNKNOWN_PLATFORM",
                format!("`{field}` contains unknown platform: `{value}`"),
            ));
        }
    }
    Ok(())
}

impl Config {
    pub fn parse(src: &str) -> Result<Config, ConfigError> {
        let table: toml::Table = toml::from_str(src).map_err(classify_toml_syntax)?;
        precheck_table(&table)?;
        let config: Config = toml::Value::Table(table)
            .try_into()
            .map_err(classify_toml_de_error)?;
        config.validate_semantics()?;
        Ok(config)
    }

    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        let src = std::fs::read_to_string(path).map_err(|err| {
            ConfigError::new(
                "POLYORCH_USAGE_MANIFEST_NOT_FOUND",
                format!("cannot read config `{}`: {err}", path.display()),
            )
        })?;
        Config::parse(&src)
    }

    pub fn resolve_dep_toolchain(
        &self,
        dep_id: &str,
        override_id: Option<&str>,
    ) -> Result<Option<String>, ConfigError> {
        let binding = self
            .deps
            .get(dep_id)
            .ok_or_else(|| unknown_ref(format!("unknown deps binding `{dep_id}`")))?;
        let selected = override_id
            .or(binding.toolchain.as_deref())
            .or(self.defaults.toolchain.as_deref());
        if let Some(id) = selected {
            validate_id("toolchain", id)?;
            if !self.env.contains_key(id) {
                return Err(unknown_env_binding(format!(
                    "toolchain references unknown env binding `{id}`"
                )));
            }
        }
        Ok(selected.map(str::to_string))
    }

    pub fn dep_tool_source(&self, dep_id: &str) -> Result<&'static str, ConfigError> {
        self.resolve_dep_tool_source(dep_id, None)
    }

    pub fn resolve_dep_tool_source(
        &self,
        dep_id: &str,
        override_id: Option<&str>,
    ) -> Result<&'static str, ConfigError> {
        let binding = self
            .deps
            .get(dep_id)
            .ok_or_else(|| unknown_ref(format!("unknown deps binding `{dep_id}`")))?;
        if let Some(tool) = binding.tool.as_deref() {
            return Ok(match tool {
                "managed" => "managed",
                "toolchain" => "toolchain",
                _ => "system",
            });
        }
        match self.resolve_dep_toolchain(dep_id, override_id)? {
            Some(_) => Ok("toolchain"),
            None => Ok("system"),
        }
    }

    pub fn validate_semantics(&self) -> Result<(), ConfigError> {
        validate_workspace(&self.workspace)?;

        for id in self.targets.keys() {
            validate_id("targets id", id)?;
        }
        for id in self.tasks.keys() {
            validate_id("tasks id", id)?;
        }
        for id in self.env.keys() {
            validate_id("env id", id)?;
        }
        for id in self.deps.keys() {
            validate_id("deps id", id)?;
        }
        for id in self.exec.keys() {
            validate_id("exec id", id)?;
        }
        for id in self.platform_sets.keys() {
            validate_id("platform_sets id", id)?;
        }
        for id in self.plugins.keys() {
            validate_id("plugins id", id)?;
        }
        for id in self.actions.keys() {
            validate_id("actions id", id)?;
        }
        for id in self.bundles.keys() {
            validate_id("bundles id", id)?;
        }
        for id in self.devices.keys() {
            validate_id("devices id", id)?;
        }

        validate_defaults(self)?;
        validate_parallel(&self.parallel)?;
        validate_bindings(self)?;
        validate_devices(self)?;
        validate_platform_sets(self)?;
        validate_plugins(self)?;
        validate_actions(self)?;
        validate_bundles(self)?;

        let mut edges: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (id, target) in &self.targets {
            let node = format!("target:{id}");
            let deps = validate_target(self, target, &node)?;
            edges.insert(node, deps);
            self.resolve_target_bindings(target)?;
        }
        for (id, task) in &self.tasks {
            let node = format!("task:{id}");
            let deps = validate_task(self, task, id, &node)?;
            edges.insert(node, deps);
            self.resolve_task_bindings(task)?;
        }
        detect_cycles(&edges)?;
        Ok(())
    }

    pub fn resolve_target_bindings(
        &self,
        t: &Target,
    ) -> Result<(String, String, Option<String>), ConfigError> {
        let env = resolve_required_binding(
            "env",
            t.env.as_deref(),
            self.defaults.env.as_deref(),
            &self.env,
        )?;
        let exec = resolve_required_binding(
            "exec",
            t.exec.as_deref(),
            self.defaults.exec.as_deref(),
            &self.exec,
        )?;
        let deps = resolve_optional_binding(
            "deps",
            t.deps.as_deref(),
            self.defaults.deps.as_deref(),
            &self.deps,
        )?;
        Ok((env, exec, deps))
    }

    pub fn resolve_task_bindings(
        &self,
        t: &Task,
    ) -> Result<(String, String, Option<String>), ConfigError> {
        let env = resolve_required_binding(
            "env_binding",
            t.env_binding.as_deref(),
            self.defaults.env.as_deref(),
            &self.env,
        )?;
        let exec = resolve_required_binding(
            "exec_binding",
            t.exec_binding.as_deref(),
            self.defaults.exec.as_deref(),
            &self.exec,
        )?;
        let deps = resolve_optional_binding(
            "deps_binding",
            t.deps_binding.as_deref(),
            self.defaults.deps.as_deref(),
            &self.deps,
        )?;
        Ok((env, exec, deps))
    }

    pub fn resolve_selector(&self, s: &str) -> Result<Selector, ConfigError> {
        resolve_selector_impl(self, s)
    }

    pub fn cache_key_descriptor(&self) -> Value {
        let mut tasks = Map::new();
        for (id, task) in &self.tasks {
            let mut params = Map::new();
            match task.kind {
                TaskKind::Native => {
                    params.insert("target".into(), json!(task.target));
                    params.insert("verb".into(), json!(task.verb));
                }
                TaskKind::Copy => {
                    params.insert("from".into(), json!(task.from));
                    params.insert("to".into(), json!(task.to));
                    params.insert("exclude".into(), json!(task.exclude));
                    params.insert("replace".into(), json!(task.replace));
                }
                TaskKind::Link => {
                    params.insert("mode".into(), json!(task.mode));
                    params.insert("from".into(), json!(task.from));
                    params.insert("to".into(), json!(task.to));
                    params.insert("replace".into(), json!(task.replace));
                }
                TaskKind::Exec => {
                    params.insert("command".into(), json!(task.command));
                    params.insert("script".into(), json!(task.script));
                    params.insert("runtime".into(), json!(task.runtime));
                    params.insert("args".into(), json!(task.args));
                }
                TaskKind::Group => {}
            }
            let descriptor = json!({
                "kind": task.kind.as_str(),
                "needs": task.needs,
                "platforms": task.platforms,
                "platformSet": task.platform_set,
                "inputs": task.inputs,
                "outputs": task.effective_outputs(),
                "cwd": task.cwd,
                "env": task.env,
                "passEnv": task.pass_env,
                "secrets": task.secrets,
                "timeout": task.timeout,
                "exclusive": task.exclusive,
                "limits": task.limits,
                "params": Value::Object(params),
            });
            tasks.insert(id.clone(), descriptor);
        }
        json!({
            "cacheKeyVersion": 1,
            "tasks": Value::Object(tasks),
        })
    }
}

fn classify_toml_syntax(err: toml::de::Error) -> ConfigError {
    let message = err.to_string();
    if message.to_ascii_lowercase().contains("duplicate") {
        ConfigError::new("POLYORCH_CONFIG_DUPLICATE_ID", message)
    } else {
        ConfigError::new("POLYORCH_CONFIG_INVALID_SYNTAX", message)
    }
}

fn classify_toml_de_error(err: toml::de::Error) -> ConfigError {
    let message = err.to_string();
    if let Some(pos) = message.find("POLYORCH_") {
        let tail = &message[pos..];
        let end = tail
            .find(|c: char| !(c.is_ascii_uppercase() || c == '_'))
            .unwrap_or(tail.len());
        let code = tail[..end].to_string();
        return ConfigError::new(&code, message);
    }
    let code = if message.contains("unknown field") {
        "POLYORCH_CONFIG_UNKNOWN_KEY"
    } else if message.contains("missing field") {
        "POLYORCH_CONFIG_MISSING_KEY"
    } else if message.contains("invalid value") || message.contains("unknown variant") {
        "POLYORCH_CONFIG_INVALID_VALUE"
    } else if message.contains("did not match any variant") || message.contains("invalid type") {
        "POLYORCH_CONFIG_INVALID_TYPE"
    } else if message.contains("duplicate") {
        "POLYORCH_CONFIG_DUPLICATE_ID"
    } else {
        "POLYORCH_CONFIG_INVALID_VALUE"
    };
    ConfigError::new(code, message)
}

fn precheck_table(table: &toml::Table) -> Result<(), ConfigError> {
    for section in ["env", "deps", "exec"] {
        if let Some(toml::Value::Table(entries)) = table.get(section) {
            for (id, entry) in entries {
                if let Some(fields) = entry.as_table() {
                    if matches!(fields.get("provider"), Some(toml::Value::Array(_))) {
                        return Err(ConfigError::new(
                            "POLYORCH_CONFIG_PROVIDER_FALLBACK_FORBIDDEN",
                            format!(
                                "`{section}.{id}.provider` must be a single string, not a list"
                            ),
                        ));
                    }
                }
            }
        }
    }
    if let Some(toml::Value::Table(targets)) = table.get("targets") {
        for (id, entry) in targets {
            if let Some(fields) = entry.as_table() {
                if matches!(fields.get("adapter"), Some(toml::Value::Array(_))) {
                    return Err(ConfigError::new(
                        "POLYORCH_CONFIG_MULTIPLE_PRIMARY_ADAPTER",
                        format!("`targets.{id}` must declare exactly one primary adapter"),
                    ));
                }
                if fields.contains_key("platforms") && fields.contains_key("platform_set") {
                    return Err(invalid_value(format!(
                        "target `{id}` cannot set both `platforms` and `platform_set`"
                    )));
                }
            }
        }
    }
    if let Some(toml::Value::Table(tasks)) = table.get("tasks") {
        for (id, entry) in tasks {
            if let Some(fields) = entry.as_table() {
                if fields.contains_key("platforms") && fields.contains_key("platform_set") {
                    return Err(invalid_value(format!(
                        "task `{id}` cannot set both `platforms` and `platform_set`"
                    )));
                }
            }
        }
    }
    Ok(())
}

fn validate_workspace(workspace: &Workspace) -> Result<(), ConfigError> {
    if workspace.name.is_empty() {
        return Err(invalid_value("workspace.name must not be empty"));
    }
    if workspace.schema != 1 {
        return Err(ConfigError::new(
            "POLYORCH_CONFIG_UNSUPPORTED_SCHEMA",
            format!("workspace.schema must be 1, got {}", workspace.schema),
        ));
    }
    if !is_version_req(&workspace.polyorch) {
        return Err(invalid_value(format!(
            "workspace.polyorch is not a valid version requirement: `{}`",
            workspace.polyorch
        )));
    }
    if let Some(version) = &workspace.version {
        if !is_version_literal(version) {
            return Err(invalid_value(format!(
                "workspace.version is not a valid version: `{version}`"
            )));
        }
    }
    Ok(())
}

fn validate_parallel(parallel: &Parallel) -> Result<(), ConfigError> {
    for (name, value) in [("jobs", parallel.jobs), ("workers", parallel.workers)] {
        if let ParallelSetting::Fixed(count) = value {
            if !(1..=256).contains(&count) {
                return Err(invalid_value(format!(
                    "parallel.{name} must be 1..=256 (got {count})"
                )));
            }
        }
    }
    if let (ParallelSetting::Fixed(jobs), ParallelSetting::Fixed(workers)) =
        (parallel.jobs, parallel.workers)
    {
        if workers > jobs {
            return Err(invalid_value(format!(
                "parallel.workers must be <= parallel.jobs (got {workers} > {jobs})"
            )));
        }
    }
    Ok(())
}

fn validate_defaults(config: &Config) -> Result<(), ConfigError> {
    let d = &config.defaults;
    if let Some(id) = &d.env {
        validate_id("defaults.env", id)?;
        if !config.env.contains_key(id) {
            return Err(unknown_ref(format!(
                "defaults.env references unknown env `{id}`"
            )));
        }
    }
    if let Some(id) = &d.exec {
        validate_id("defaults.exec", id)?;
        if !config.exec.contains_key(id) {
            return Err(unknown_ref(format!(
                "defaults.exec references unknown exec `{id}`"
            )));
        }
    }
    if let Some(id) = &d.deps {
        validate_id("defaults.deps", id)?;
        if !config.deps.contains_key(id) {
            return Err(unknown_ref(format!(
                "defaults.deps references unknown deps `{id}`"
            )));
        }
    }
    if let Some(id) = &d.toolchain {
        validate_id("defaults.toolchain", id)?;
        if !config.env.contains_key(id) {
            return Err(unknown_env_binding(format!(
                "defaults.toolchain references unknown env binding `{id}`"
            )));
        }
    }
    if let Some(id) = &d.platform_set {
        validate_id("defaults.platform_set", id)?;
        if !config.platform_sets.contains_key(id) {
            return Err(unknown_ref(format!(
                "defaults.platform_set references unknown platform_set `{id}`"
            )));
        }
    }
    Ok(())
}

const DEVICE_BOOT_ARGS_ALLOWLIST: [&str; 6] = [
    "-no-window",
    "-no-boot-anim",
    "-no-snapshot",
    "-no-snapshot-save",
    "-no-snapshot-load",
    "-no-audio",
];

fn is_device_avd(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    s.len() <= 64
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn is_android_serial(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    s.len() <= 64
        && chars.all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '[' | ']' | '-')
        })
}

fn is_uuid(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 36 {
        return false;
    }
    for (i, ch) in b.iter().enumerate() {
        if matches!(i, 8 | 13 | 18 | 23) {
            if *ch != b'-' {
                return false;
            }
        } else if !ch.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

fn is_device_name(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    s.len() <= 128
        && chars.all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ' ' | '+' | '(' | ')' | '-')
        })
}

fn is_runtime_id(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    s.len() <= 128 && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn is_os_version(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    s.len() <= 32 && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn is_android_app_id(s: &str) -> bool {
    if s.is_empty() || s.len() > 255 {
        return false;
    }
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() < 2 {
        return false;
    }
    parts.iter().all(|part| {
        let mut chars = part.chars();
        match chars.next() {
            Some(c) if c.is_ascii_alphabetic() => {}
            _ => return false,
        }
        chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

fn is_android_activity(app_id: &str, s: &str) -> bool {
    if s.is_empty() || s.len() > 255 {
        return false;
    }
    let component_ok = |part: &str| {
        !part.is_empty()
            && part.split('.').all(|seg| {
                let mut chars = seg.chars();
                match chars.next() {
                    Some(c) if c.is_ascii_alphabetic() || c == '_' || c == '$' => {}
                    _ => return false,
                }
                chars.all(|c| {
                    c.is_ascii_alphanumeric() || c == '_' || c == '$'
                })
            })
    };
    if let Some(rest) = s.strip_prefix('.') {
        return component_ok(rest);
    }
    match s.split_once('/') {
        Some((pkg, component)) => pkg == app_id && component_ok(component),
        None => false,
    }
}

fn is_device_artifact_ref(target_id: &str, s: &str) -> bool {
    let artifact = match s.strip_prefix("artifact:") {
        Some(rest) => match rest.split_once('/') {
            Some((target, id)) => {
                if target != target_id {
                    return false;
                }
                id
            }
            None => return false,
        },
        None => s,
    };
    if artifact.is_empty() {
        return false;
    }
    artifact.split('/').all(|seg| {
        !seg.is_empty()
            && seg != "."
            && seg != ".."
            && !seg.starts_with('-')
            && seg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    })
}

fn validate_abs_host_path(field: &str, value: &str) -> Result<(), ConfigError> {
    if value.is_empty()
        || value.len() > 4096
        || !value.starts_with('/')
        || value
            .chars()
            .any(|c| c.is_control() || c == '\0')
        || value.split('/').any(|seg| seg == "..")
    {
        return Err(invalid_path(format!(
            "`{field}` must be an absolute host path without `..` or control characters: `{value}`"
        )));
    }
    Ok(())
}

fn is_host_port(s: &str) -> bool {
    if s.is_empty() || s.len() > 255 || s.starts_with('-') || s.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let (host, port) = match s.rsplit_once(':') {
        Some((h, p)) => (h, p),
        None => return false,
    };
    if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let Ok(port_num) = port.parse::<u32>() else { return false };
    if !(1..=65535).contains(&port_num) || host.is_empty() || host.starts_with('-') {
        return false;
    }
    host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'[' | b']' | b':'))
}

fn is_provision_device(s: &str) -> bool {
    let mut c = s.chars();
    match c.next() { Some(ch) if ch.is_ascii_alphanumeric() => {}, _ => return false }
    s.len() <= 64 && c.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}

fn is_provision_image(s: &str) -> bool {
    let mut c = s.chars();
    match c.next() { Some(ch) if ch.is_ascii_alphanumeric() => {}, _ => return false }
    s.len() <= 128 && c.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | ';' | ':' | '-'))
}

fn validate_device_selector(
    profile: &DeviceProfile,
    field: &str,
) -> Result<(), ConfigError> {
    let sel = &profile.selector;
    let exact = sel.avd.is_some() as u8
        + sel.serial.is_some() as u8
        + sel.udid.is_some() as u8
        + sel.match_.is_some() as u8;
    if exact != 1 {
        return Err(invalid_value(format!(
            "{field}.selector must declare exactly one of avd/serial/udid/match"
        )));
    }
    let allowed_match = match (profile.provider.as_str(), profile.kind.as_str()) {
        ("android", "emulator") => {
            if let Some(avd) = &sel.avd {
                if !is_device_avd(avd) {
                    return Err(invalid_value(format!(
                        "{field}.selector.avd is invalid: `{avd}`"
                    )));
                }
            } else {
                return Err(invalid_value(format!(
                    "{field}.selector for android emulator must use avd"
                )));
            }
            None
        }
        ("android", "physical") => {
            if let Some(serial) = &sel.serial {
                if !is_android_serial(serial) {
                    return Err(invalid_value(format!(
                        "{field}.selector.serial is invalid: `{serial}`"
                    )));
                }
            }
            Some(("model", "api_level"))
        }
        ("ios", "simulator") => {
            if let Some(udid) = &sel.udid {
                if !is_uuid(udid) {
                    return Err(invalid_value(format!(
                        "{field}.selector.udid is not a UUID: `{udid}`"
                    )));
                }
            }
            Some(("name", "runtime"))
        }
        ("ios", "physical") => {
            if let Some(udid) = &sel.udid {
                if !is_uuid(udid) {
                    return Err(invalid_value(format!(
                        "{field}.selector.udid is not a UUID: `{udid}`"
                    )));
                }
            }
            Some(("name", "os_version"))
        }
        _ => {
            return Err(invalid_value(format!(
                "{field} has unsupported provider/kind pair `{}/{}`",
                profile.provider, profile.kind
            )))
        }
    };
    if let Some(m) = &sel.match_ {
        if sel.avd.is_some() || sel.serial.is_some() || sel.udid.is_some() {
            return Err(invalid_value(format!(
                "{field}.selector cannot mix exact fields with match"
            )));
        }
        let allowed = allowed_match.ok_or_else(|| {
            invalid_value(format!(
                "{field}.selector.match is not allowed for {}/{}",
                profile.provider, profile.kind
            ))
        })?;
        let has_any = m.model.is_some()
            || m.api_level.is_some()
            || m.name.is_some()
            || m.runtime.is_some()
            || m.os_version.is_some();
        if !has_any {
            return Err(invalid_value(format!(
                "{field}.selector.match must contain at least one field"
            )));
        }
        let field_allowed = |name: &str| allowed.0 == name || allowed.1 == name;
        if (m.model.is_some() && !field_allowed("model"))
            || (m.api_level.is_some() && !field_allowed("api_level"))
            || (m.name.is_some() && !field_allowed("name"))
            || (m.runtime.is_some() && !field_allowed("runtime"))
            || (m.os_version.is_some() && !field_allowed("os_version"))
        {
            return Err(invalid_value(format!(
                "{field}.selector.match has a field not allowed for {}/{}",
                profile.provider, profile.kind
            )));
        }
        if let Some(model) = &m.model {
            if !is_device_name(model) {
                return Err(invalid_value(format!(
                    "{field}.selector.match.model is invalid: `{model}`"
                )));
            }
        }
        if let Some(api) = m.api_level {
            if !(1..=100).contains(&api) {
                return Err(invalid_value(format!(
                    "{field}.selector.match.api_level must be 1..=100"
                )));
            }
        }
        if let Some(name) = &m.name {
            if !is_device_name(name) {
                return Err(invalid_value(format!(
                    "{field}.selector.match.name is invalid: `{name}`"
                )));
            }
        }
        if let Some(runtime) = &m.runtime {
            if !is_runtime_id(runtime) {
                return Err(invalid_value(format!(
                    "{field}.selector.match.runtime is invalid: `{runtime}`"
                )));
            }
        }
        if let Some(os) = &m.os_version {
            if !is_os_version(os) {
                return Err(invalid_value(format!(
                    "{field}.selector.match.os_version is invalid: `{os}`"
                )));
            }
        }
    }
    Ok(())
}

fn validate_devices(config: &Config) -> Result<(), ConfigError> {
    for (id, profile) in &config.devices {
        let field = format!("devices.{id}");
        if !matches!(profile.provider.as_str(), "android" | "ios") {
            return Err(invalid_value(format!(
                "{field}.provider must be `android` or `ios`, got `{}`",
                profile.provider
            )));
        }
        validate_device_selector(profile, &field)?;
        resolve_required_binding(
            &format!("{field}.env"),
            profile.env.as_deref(),
            config.defaults.env.as_deref(),
            &config.env,
        )?;
        if let Some(host) = &profile.requires_host {
            if !is_platform(host) {
                return Err(ConfigError::new(
                    "POLYORCH_CONFIG_UNKNOWN_PLATFORM",
                    format!("{field}.requires_host is not canonical: `{host}`"),
                ));
            }
        }
        if let Some(timeout) = profile.timeout_secs {
            if !(1..=3600).contains(&timeout) {
                return Err(invalid_value(format!(
                    "{field}.timeout_secs must be 1..=3600"
                )));
            }
        }
        if let Some(root) = &profile.sdk_root {
            if profile.provider != "android" {
                return Err(invalid_value(format!(
                    "{field}.sdk_root is only allowed for android profiles"
                )));
            }
            validate_abs_host_path(&format!("{field}.sdk_root"), root)?;
        }
        if let Some(dir) = &profile.developer_dir {
            if profile.provider != "ios" {
                return Err(invalid_value(format!(
                    "{field}.developer_dir is only allowed for ios profiles"
                )));
            }
            validate_abs_host_path(&format!("{field}.developer_dir"), dir)?;
        }
        if let Some(addr) = &profile.address {
            if profile.provider != "android" || profile.kind != "physical" {
                return Err(invalid_value(format!(
                    "{field}.address is only allowed for android physical profiles"
                )));
            }
            if !is_host_port(addr) {
                return Err(invalid_value(format!(
                    "{field}.address must be host:port, got `{addr}`"
                )));
            }
        }
        if let Some(prov) = &profile.provision {
            let (provider, kind) = (profile.provider.as_str(), profile.kind.as_str());
            let valid = match (provider, kind) {
                ("android", "emulator") => {
                    prov.device.is_some()
                        && prov.system_image.is_some()
                        && prov.device_type.is_none()
                        && prov.runtime.is_none()
                        && prov
                            .device
                            .as_deref()
                            .map(is_provision_device)
                            .unwrap_or(false)
                        && prov
                            .system_image
                            .as_deref()
                            .map(is_provision_image)
                            .unwrap_or(false)
                }
                ("ios", "simulator") => {
                    prov.device_type.is_some()
                        && prov.runtime.is_some()
                        && prov.device.is_none()
                        && prov.system_image.is_none()
                        && prov
                            .device_type
                            .as_deref()
                            .map(is_device_name)
                            .unwrap_or(false)
                        && prov
                            .runtime
                            .as_deref()
                            .map(is_runtime_id)
                            .unwrap_or(false)
                }
                _ => false,
            };
            if !valid {
                return Err(invalid_value(format!(
                    "{field}.provision is invalid for {provider}/{kind}"
                )));
            }
        }
        if !profile.boot_args.is_empty() {
            if !(profile.provider == "android" && profile.kind == "emulator") {
                return Err(invalid_value(format!(
                    "{field}.boot_args is only allowed for android emulator profiles"
                )));
            }
            if profile.boot_args.len() > 8 {
                return Err(invalid_value(format!(
                    "{field}.boot_args allows at most 8 entries"
                )));
            }
            let mut seen = BTreeSet::new();
            for arg in &profile.boot_args {
                if !DEVICE_BOOT_ARGS_ALLOWLIST.contains(&arg.as_str()) {
                    return Err(invalid_value(format!(
                        "{field}.boot_args contains unsupported flag: `{arg}`"
                    )));
                }
                if !seen.insert(arg) {
                    return Err(invalid_value(format!(
                        "{field}.boot_args contains duplicate flag: `{arg}`"
                    )));
                }
            }
        }
    }
    Ok(())
}

fn validate_target_device(
    config: &Config,
    target_id: &str,
    binding: &TargetDeviceBinding,
) -> Result<(), ConfigError> {
    let field = format!("targets.{target_id}.device");
    if let Some(device_id) = &binding.device {
        validate_id(&format!("{field}.device"), device_id)?;
        if !config.devices.contains_key(device_id) {
            return Err(unknown_ref(format!(
                "{field}.device references unknown device `{device_id}`"
            )));
        }
    }
    if !matches!(binding.artifact.kind.as_str(), "apk" | "app") {
        return Err(invalid_value(format!(
            "{field}.artifact.kind must be `apk` or `app`"
        )));
    }
    if !matches!(binding.artifact.verb.as_str(), "build" | "pack") {
        return Err(invalid_value(format!(
            "{field}.artifact.verb must be `build` or `pack`"
        )));
    }
    if !is_device_artifact_ref(target_id, &binding.artifact.ref_) {
        return Err(invalid_value(format!(
            "{field}.artifact.ref is invalid: `{}`",
            binding.artifact.ref_
        )));
    }
    if !is_android_app_id(&binding.app_id) {
        return Err(invalid_value(format!(
            "{field}.app_id is invalid: `{}`",
            binding.app_id
        )));
    }
    if let Some(activity) = &binding.activity {
        if !is_android_activity(&binding.app_id, activity) {
            return Err(invalid_value(format!(
                "{field}.activity is invalid: `{activity}`"
            )));
        }
    }
    if let Some(device_id) = &binding.device {
        if let Some(profile) = config.devices.get(device_id) {
            let compatible = (binding.artifact.kind == "apk" && profile.provider == "android")
                || (binding.artifact.kind == "app" && profile.provider == "ios");
            if !compatible {
                return Err(invalid_value(format!(
                    "{field}.artifact.kind `{}` is incompatible with device `{device_id}` provider `{}`",
                    binding.artifact.kind, profile.provider
                )));
            }
            if profile.provider == "ios" && binding.activity.is_some() {
                return Err(invalid_value(format!(
                    "{field}.activity is only valid for Android devices"
                )));
            }
        }
    }
    Ok(())
}

fn validate_bindings(config: &Config) -> Result<(), ConfigError> {
    for (id, binding) in &config.env {
        validate_id(&format!("env.{id}.provider"), &binding.provider)?;
        if let Some(path) = &binding.manifest {
            validate_path(&format!("env.{id}.manifest"), path)?;
        }
        if let Some(path) = &binding.lockfile {
            validate_path(&format!("env.{id}.lockfile"), path)?;
        }
    }
    for (id, binding) in &config.deps {
        validate_id(&format!("deps.{id}.provider"), &binding.provider)?;
        if let Some(path) = &binding.manifest {
            validate_path(&format!("deps.{id}.manifest"), path)?;
        }
        if let Some(path) = &binding.lockfile {
            validate_path(&format!("deps.{id}.lockfile"), path)?;
        }
        if let Some(path) = &binding.profile {
            validate_path(&format!("deps.{id}.profile"), path)?;
        }
        if let Some(triplet) = &binding.triplet {
            if triplet.is_empty()
                || triplet
                    .chars()
                    .any(|ch| !(ch.is_ascii_alphanumeric() || ch == '-' || ch == '_'))
            {
                return Err(invalid_value(format!(
                    "deps.{id}.triplet must be a native triplet identifier: `{triplet}`"
                )));
            }
        }
        if let Some(toolchain) = &binding.toolchain {
            validate_id(&format!("deps.{id}.toolchain"), toolchain)?;
            if !config.env.contains_key(toolchain) {
                return Err(unknown_env_binding(format!(
                    "deps.{id}.toolchain references unknown env binding `{toolchain}`"
                )));
            }
        }
        if let Some(tool) = &binding.tool {
            if !matches!(tool.as_str(), "system" | "toolchain" | "managed") {
                return Err(invalid_value(format!(
                    "deps.{id}.tool must be system, toolchain, or managed (got `{tool}`)"
                )));
            }
            if tool == "managed" && binding.provider == "conan" {
                return Err(invalid_value(format!(
                    "deps.{id}.tool = managed is not supported for conan; use system or a pixi toolchain env"
                )));
            }
            if tool == "toolchain"
                && binding.toolchain.is_none()
                && config.defaults.toolchain.is_none()
            {
                return Err(invalid_value(format!(
                    "deps.{id}.tool = toolchain requires a toolchain env binding"
                )));
            }
        }
        match (binding.tool.as_deref(), &binding.tool_version) {
            (Some("managed"), Some(version)) => {
                if version.is_empty()
                    || version == "latest"
                    || version.chars().any(char::is_whitespace)
                {
                    return Err(invalid_value(format!(
                        "deps.{id}.tool_version must be an exact non-latest version: `{version}`"
                    )));
                }
            }
            (Some("managed"), None) => {
                return Err(invalid_value(format!(
                    "deps.{id}.tool = managed requires tool_version"
                )));
            }
            (_, Some(_)) => {
                return Err(invalid_value(format!(
                    "deps.{id}.tool_version is only allowed with tool = managed"
                )));
            }
            _ => {}
        }
        if let Some(home) = &binding.conan_home {
            if binding.provider != "conan" {
                return Err(invalid_value(format!(
                    "deps.{id}.conan_home is only supported for conan"
                )));
            }
            validate_path(&format!("deps.{id}.conan_home"), home)?;
        }
    }
    for (id, binding) in &config.exec {
        validate_id(&format!("exec.{id}.provider"), &binding.provider)?;
        for mount in &binding.mounts {
            validate_path(&format!("exec.{id}.mounts"), mount)?;
        }
    }
    Ok(())
}

fn validate_platform_sets(config: &Config) -> Result<(), ConfigError> {
    for (id, set) in &config.platform_sets {
        if set.platforms.is_empty() {
            return Err(invalid_value(format!(
                "platform_sets.{id}.platforms must not be empty"
            )));
        }
        validate_platform_list(&format!("platform_sets.{id}.platforms"), &set.platforms)?;
    }
    Ok(())
}

fn validate_plugins(config: &Config) -> Result<(), ConfigError> {
    for (id, plugin) in &config.plugins {
        if !PLUGIN_KINDS.contains(&plugin.kind.as_str()) {
            return Err(invalid_value(format!(
                "plugins.{id}.kind must be adapter|environment|dependency|execution: `{}`",
                plugin.kind
            )));
        }
        if plugin.command.is_empty() {
            return Err(invalid_value(format!(
                "plugins.{id}.command must not be empty"
            )));
        }
        if plugin.command.iter().any(String::is_empty) {
            return Err(invalid_value(format!(
                "plugins.{id}.command entries must be non-empty"
            )));
        }
        if plugin
            .command
            .iter()
            .any(|arg| arg.contains('\0') || arg.contains('\n') || arg.contains('\r'))
        {
            return Err(invalid_value(format!(
                "plugins.{id}.command entries must not contain NUL or newlines"
            )));
        }
        for (key, value) in &plugin.env {
            if !is_env_var(key) {
                return Err(invalid_value(format!(
                    "plugins.{id}.env key is not a valid environment variable name: `{key}`"
                )));
            }
            if value.contains('\0') || value.contains('\n') || value.contains('\r') {
                return Err(invalid_value(format!(
                    "plugins.{id}.env values must not contain NUL or newlines"
                )));
            }
        }
        validate_pass_env(&format!("plugins.{id}.pass_env"), &plugin.pass_env)?;
        validate_secrets(&format!("plugins.{id}.secrets"), &plugin.secrets)?;
    }
    Ok(())
}

fn validate_target(
    config: &Config,
    target: &Target,
    node: &str,
) -> Result<Vec<String>, ConfigError> {
    validate_id("targets.adapter", &target.adapter)?;
    validate_path("targets.manifest", &target.manifest)?;

    for (field, value) in [
        ("preset", target.preset.as_deref()),
        ("native_target", target.native_target.as_deref()),
        ("package", target.package.as_deref()),
        ("profile", target.profile.as_deref()),
    ] {
        if let Some(v) = value {
            if !is_native_name(v) {
                return Err(ConfigError::new(
                    "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID",
                    format!("target `{node}` selector `{field}` is not a native name: `{v}`"),
                ));
            }
        }
    }
    for feature in &target.features {
        if !is_native_name(feature) {
            return Err(ConfigError::new(
                "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID",
                format!("target `{node}` feature is not a native name: `{feature}`"),
            ));
        }
    }

    let has_cmake_selectors = target.preset.is_some() || target.native_target.is_some();
    let has_cargo_selectors = target.package.is_some()
        || target.profile.is_some()
        || !target.features.is_empty()
        || target.all_features.is_some()
        || target.no_default_features.is_some();
    let has_other_selectors = target.preset.is_some()
        || !target.features.is_empty()
        || target.all_features.is_some()
        || target.no_default_features.is_some();
    if let Some(manager) = &target.package_manager {
        if target.adapter != "node" {
            return Err(invalid_value(format!(
                "target `{node}` package_manager is only valid for the node adapter"
            )));
        }
        if !matches!(manager.as_str(), "pnpm" | "npm" | "yarn") {
            return Err(invalid_value(format!(
                "target `{node}` package_manager must be pnpm|npm|yarn: `{manager}`"
            )));
        }
    }
    let reject_selector = |message: String| {
        Err(ConfigError::new(
            "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID",
            message,
        ))
    };
    match target.adapter.as_str() {
        "cmake" if has_cargo_selectors => {
            return reject_selector(format!(
                "target `{node}` cmake adapter cannot use cargo selectors"
            ));
        }
        "cargo" if has_cmake_selectors => {
            return reject_selector(format!(
                "target `{node}` cargo adapter cannot use cmake selectors"
            ));
        }
        "process" if has_cmake_selectors || has_cargo_selectors => {
            return reject_selector(format!(
                "target `{node}` process adapter accepts only manifest"
            ));
        }
        "python" | "node" | "gradle"
            if has_other_selectors
                || target.native_target.is_some()
                || target.profile.is_some() =>
        {
            return reject_selector(format!(
                "target `{node}` {} adapter accepts only package selector",
                target.adapter
            ));
        }
        "dotnet" if has_other_selectors || target.package.is_some() => {
            return reject_selector(format!(
                "target `{node}` dotnet adapter accepts only profile/native_target selectors"
            ));
        }
        "flutter" | "swiftpm" if has_other_selectors => {
            return reject_selector(format!(
                "target `{node}` {} adapter accepts only package/profile/native_target selectors",
                target.adapter
            ));
        }
        "colcon" if has_other_selectors || target.native_target.is_some() => {
            return reject_selector(format!(
                "target `{node}` colcon adapter accepts only package/profile selectors"
            ));
        }
        _ => {}
    }

    for (field, value) in [
        ("env", target.env.as_deref()),
        ("exec", target.exec.as_deref()),
        ("deps", target.deps.as_deref()),
    ] {
        if let Some(v) = value {
            validate_id(&format!("targets.{node}.{field}"), v)?;
        }
    }

    if !target.platforms.is_empty() && target.platform_set.is_some() {
        return Err(invalid_value(format!(
            "target `{node}` cannot set both `platforms` and `platform_set`"
        )));
    }
    if !target.platforms.is_empty() {
        validate_platform_list(&format!("target {node} platforms"), &target.platforms)?;
    }
    if let Some(set) = &target.platform_set {
        validate_id(&format!("target {node} platform_set"), set)?;
        if !config.platform_sets.contains_key(set) {
            return Err(unknown_ref(format!(
                "target `{node}` references unknown platform_set `{set}`"
            )));
        }
    }
    if let Some(host) = &target.requires_host {
        if !is_platform(host) {
            return Err(ConfigError::new(
                "POLYORCH_CONFIG_UNKNOWN_PLATFORM",
                format!("target `{node}` requires_host is not canonical: `{host}`"),
            ));
        }
    }
    if let Some(prerequisites) = &target.prerequisites {
        prerequisites.validate()?;
    }

    for (verb, binding) in &target.actions {
        if !is_verb(verb) && !config.actions.contains_key(verb) && binding.action.is_none() {
            return Err(invalid_value(format!(
                "target `{node}` action binding `{verb}` must be a standard verb or a declared action id"
            )));
        }
        if let Some(action) = &binding.action {
            validate_id(&format!("targets.{node}.actions.{verb}.action"), action)?;
            if !config.actions.contains_key(action) {
                return Err(unknown_ref(format!(
                    "target `{node}` action `{verb}` references unknown action `{action}`"
                )));
            }
        } else if !is_verb(verb) && !config.actions.contains_key(verb) {
            return Err(unknown_ref(format!(
                "target `{node}` custom action `{verb}` has no declaration"
            )));
        }
        for field in [
            ("out_dir", binding.out_dir.as_deref()),
            ("prefix", binding.prefix.as_deref()),
        ] {
            if let Some(path) = field.1 {
                validate_path(&format!("targets.{node}.actions.{verb}.{}", field.0), path)?;
            }
        }
        if let Some(dest) = &binding.destination {
            if dest.is_empty() || dest.contains('\0') || dest.contains('\n') || dest.contains('\r')
            {
                return Err(invalid_value(format!(
                    "target `{node}` action `{verb}` destination must be non-empty and single-line"
                )));
            }
        }
        for name in &binding.pass_env {
            if !is_env_var(name) {
                return Err(invalid_value(format!(
                    "target `{node}` action `{verb}` pass_env entry is invalid: `{name}`"
                )));
            }
        }
        validate_secrets(
            &format!("targets.{node}.actions.{verb}.secrets"),
            &binding.secrets,
        )?;
        if let Some(timeout) = &binding.timeout {
            if !is_duration(timeout) {
                return Err(invalid_value(format!(
                    "target `{node}` action `{verb}` timeout is invalid: `{timeout}`"
                )));
            }
        }
        for key in binding.env.keys() {
            if !is_env_var(key) {
                return Err(invalid_value(format!(
                    "target `{node}` action `{verb}` env key is invalid: `{key}`"
                )));
            }
        }
        for value in binding.env.values() {
            if value.contains('\0') || value.contains('\n') || value.contains('\r') {
                return Err(invalid_value(format!(
                    "target `{node}` action `{verb}` env values must be single-line"
                )));
            }
        }
    }
    validate_target_action_cycles(config, target, node)?;

    if let Some(binding) = &target.device {
        let target_id = node.strip_prefix("target:").unwrap_or(node);
        validate_target_device(config, target_id, binding)?;
    }

    validate_needs(config, &target.needs, &format!("target `{node}`"))
}

fn validate_target_action_cycles(
    config: &Config,
    target: &Target,
    node: &str,
) -> Result<(), ConfigError> {
    let mut edges: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut keys: BTreeSet<String> = action_meta::STANDARD_VERBS
        .iter()
        .map(|verb| (*verb).to_string())
        .collect();
    keys.extend(target.actions.keys().cloned());
    for key in &keys {
        let binding = target.actions.get(key);
        let decl_id = binding.and_then(|b| b.action.as_deref()).or_else(|| {
            if config.actions.contains_key(key) {
                Some(key.as_str())
            } else {
                None
            }
        });
        let overridden = !is_verb(key)
            || binding
                .and_then(|binding| binding.action.as_ref())
                .is_some();
        let mut deps = Vec::new();
        if overridden {
            if let Some(id) = decl_id {
                if let Some(decl) = config.actions.get(id) {
                    deps.extend(decl.requires.iter().cloned());
                }
            }
        } else {
            deps.extend(
                action_meta::adapter_default_prerequisites(&target.adapter, key)
                    .iter()
                    .map(|dep| (*dep).to_string()),
            );
        }
        if let Some(binding) = binding {
            deps.extend(binding.requires.iter().cloned());
        }
        for dep in &deps {
            if !is_verb(dep) && !target.actions.contains_key(dep) {
                return Err(unknown_ref(format!(
                    "target `{node}` action `{key}` requires unknown action `{dep}`"
                )));
            }
        }
        deps.sort();
        deps.dedup();
        edges.insert(key.clone(), deps);
    }
    for (key, binding) in &target.actions {
        if !is_verb(key) && !config.actions.contains_key(key) && binding.action.is_none() {
            return Err(unknown_ref(format!(
                "target `{node}` binds unknown custom action `{key}`"
            )));
        }
    }
    detect_action_cycles(&edges, node)
}

fn detect_action_cycles(
    edges: &BTreeMap<String, Vec<String>>,
    node: &str,
) -> Result<(), ConfigError> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Mark {
        Unseen,
        Visiting,
        Done,
    }
    fn visit(
        id: &str,
        edges: &BTreeMap<String, Vec<String>>,
        marks: &mut BTreeMap<String, Mark>,
    ) -> bool {
        match marks.get(id).copied().unwrap_or(Mark::Unseen) {
            Mark::Done => return false,
            Mark::Visiting => return true,
            Mark::Unseen => {}
        }
        marks.insert(id.to_string(), Mark::Visiting);
        if let Some(deps) = edges.get(id) {
            for dep in deps {
                if visit(dep, edges, marks) {
                    return true;
                }
            }
        }
        marks.insert(id.to_string(), Mark::Done);
        false
    }
    let mut marks = BTreeMap::new();
    for id in edges.keys() {
        if visit(id, edges, &mut marks) {
            return Err(ConfigError::new(
                "POLYORCH_CONFIG_ACTION_CYCLE",
                format!("target `{node}` action prerequisites contain a cycle"),
            ));
        }
    }
    Ok(())
}

fn validate_actions(config: &Config) -> Result<(), ConfigError> {
    for (id, action) in &config.actions {
        if action.runtime != "js" {
            return Err(invalid_value(format!(
                "actions.{id}.runtime must be `js`, got `{}`",
                action.runtime
            )));
        }
        validate_path(&format!("actions.{id}.script"), &action.script)?;
        let script = action.script.as_str();
        if !(script.ends_with(".js") || script.ends_with(".mjs")) {
            return Err(invalid_value(format!(
                "actions.{id}.script must be a .js or .mjs workspace-relative module"
            )));
        }
        let mut perms = BTreeSet::new();
        for perm in &action.permissions {
            if !ACTION_PERMISSIONS.contains(&perm.as_str()) {
                return Err(invalid_value(format!(
                    "actions.{id}.permissions contains unsupported capability `{perm}`"
                )));
            }
            if !perms.insert(perm) {
                return Err(invalid_value(format!(
                    "actions.{id}.permissions contains duplicate capability `{perm}`"
                )));
            }
        }
        for (i, input) in action.inputs.iter().enumerate() {
            validate_glob(&format!("actions.{id}.inputs[{i}]"), input)?;
        }
        for (i, output) in action.outputs.iter().enumerate() {
            validate_path(&format!("actions.{id}.outputs[{i}]"), output)?;
        }
        for req in &action.requires {
            validate_id(&format!("actions.{id}.requires"), req)?;
        }
        for name in &action.pass_env {
            if !is_env_var(name) {
                return Err(invalid_value(format!(
                    "actions.{id}.pass_env entry is invalid: `{name}`"
                )));
            }
        }
        validate_secrets(&format!("actions.{id}.secrets"), &action.secrets)?;
        if let Some(timeout) = &action.timeout {
            if !is_duration(timeout) {
                return Err(invalid_value(format!(
                    "actions.{id}.timeout is invalid: `{timeout}`"
                )));
            }
        }
        if let Some(limits) = &action.limits {
            validate_limits(limits)?;
        }
        for key in action.env.keys() {
            if !is_env_var(key) {
                return Err(invalid_value(format!(
                    "actions.{id}.env key is invalid: `{key}`"
                )));
            }
        }
    }
    Ok(())
}

fn validate_bundles(config: &Config) -> Result<(), ConfigError> {
    for (id, bundle) in &config.bundles {
        if bundle.members.is_empty() {
            return Err(invalid_value(format!(
                "bundles.{id}.members must not be empty"
            )));
        }
        if let Some(out_dir) = &bundle.out_dir {
            validate_path(&format!("bundles.{id}.out_dir"), out_dir)?;
        }
        let mut seen_targets = BTreeSet::new();
        let mut seen_slots = BTreeSet::new();
        let mut seen_dests = BTreeSet::new();
        for (idx, member) in bundle.members.iter().enumerate() {
            validate_id(
                &format!("bundles.{id}.members[{idx}].target"),
                &member.target,
            )?;
            if !config.targets.contains_key(&member.target) {
                return Err(unknown_ref(format!(
                    "bundles.{id}.members[{idx}] references unknown target `{}`",
                    member.target
                )));
            }
            if !seen_targets.insert(member.target.clone()) {
                return Err(invalid_value(format!(
                    "bundles.{id} lists duplicate target `{}`",
                    member.target
                )));
            }
            if let Some(slot) = &member.slot {
                validate_id(&format!("bundles.{id}.members[{idx}].slot"), slot)?;
                if !seen_slots.insert(slot.clone()) {
                    return Err(invalid_value(format!(
                        "bundles.{id} has duplicate slot `{slot}`"
                    )));
                }
            }
            if let Some(dest) = &member.dest {
                validate_path(&format!("bundles.{id}.members[{idx}].dest"), dest)?;
                if !seen_dests.insert(dest.clone()) {
                    return Err(invalid_value(format!(
                        "bundles.{id} has duplicate dest `{dest}`"
                    )));
                }
            }
        }
    }
    Ok(())
}

fn validate_task(
    config: &Config,
    task: &Task,
    id: &str,
    node: &str,
) -> Result<Vec<String>, ConfigError> {
    if let Some(prerequisites) = &task.prerequisites {
        prerequisites.validate()?;
    }
    if !task.platforms.is_empty() && task.platform_set.is_some() {
        return Err(invalid_value(format!(
            "task `{id}` cannot set both `platforms` and `platform_set`"
        )));
    }
    if !task.platforms.is_empty() {
        validate_platform_list(&format!("task {id} platforms"), &task.platforms)?;
    }
    if let Some(set) = &task.platform_set {
        validate_id(&format!("task {id} platform_set"), set)?;
        if !config.platform_sets.contains_key(set) {
            return Err(unknown_ref(format!(
                "task `{id}` references unknown platform_set `{set}`"
            )));
        }
    }
    if let Some(timeout) = &task.timeout {
        if !is_duration(timeout) {
            return Err(invalid_value(format!(
                "task `{id}` timeout is not a valid duration: `{timeout}`"
            )));
        }
    }
    if let Some(limits) = &task.limits {
        validate_limits(limits)?;
    }
    validate_pass_env(&format!("task.{id}.pass_env"), &task.pass_env)?;
    validate_secrets(&format!("task.{id}.secrets"), &task.secrets)?;
    if let Some(binding) = &task.env_binding {
        validate_id(&format!("task.{id}.env_binding"), binding)?;
    }
    if let Some(binding) = &task.exec_binding {
        validate_id(&format!("task.{id}.exec_binding"), binding)?;
    }
    if let Some(binding) = &task.deps_binding {
        validate_id(&format!("task.{id}.deps_binding"), binding)?;
    }

    match task.kind {
        TaskKind::Native => {
            let target = task
                .target
                .as_deref()
                .ok_or_else(|| invalid_value(format!("native task `{id}` requires target")))?;
            validate_id(&format!("task.{id}.target"), target)?;
            if !config.targets.contains_key(target) {
                return Err(unknown_ref(format!(
                    "native task `{id}` references unknown target `{target}`"
                )));
            }
            let verb = task
                .verb
                .as_deref()
                .ok_or_else(|| invalid_value(format!("native task `{id}` requires verb")))?;
            if !is_verb(verb) {
                return Err(invalid_value(format!(
                    "native task `{id}` has invalid verb `{verb}`"
                )));
            }
            validate_io_fields(task, id)?;
        }
        TaskKind::Copy => {
            if task.from.is_empty() {
                return Err(invalid_value(format!("copy task `{id}` requires from")));
            }
            for (i, from) in task.from.iter().enumerate() {
                validate_path(&format!("task.{id}.from[{i}]"), from)?;
            }
            let to = task
                .to
                .as_deref()
                .ok_or_else(|| invalid_value(format!("copy task `{id}` requires to")))?;
            validate_path(&format!("task.{id}.to"), to)?;
            for (i, pattern) in task.exclude.iter().enumerate() {
                validate_glob(&format!("task.{id}.exclude[{i}]"), pattern)?;
            }
        }
        TaskKind::Link => {
            if task.mode.as_deref() != Some("symlink") && task.mode.as_deref() != Some("hardlink") {
                return Err(invalid_value(format!(
                    "link task `{id}` mode must be symlink or hardlink"
                )));
            }
            if task.from.len() != 1 {
                return Err(invalid_value(format!(
                    "link task `{id}` from must be a single string"
                )));
            }
            validate_path(&format!("task.{id}.from"), &task.from[0])?;
            let to = task
                .to
                .as_deref()
                .ok_or_else(|| invalid_value(format!("link task `{id}` requires to")))?;
            validate_path(&format!("task.{id}.to"), to)?;
        }
        TaskKind::Exec => {
            let has_command = !task.command.is_empty();
            let has_script = task.script.is_some();
            if !has_command && !has_script {
                return Err(ConfigError::new(
                    "POLYORCH_CONFIG_MISSING_KEY",
                    format!("exec task `{id}` requires command or script"),
                ));
            }
            if has_command && (has_script || task.runtime.is_some() || !task.args.is_empty()) {
                return Err(invalid_value(format!(
                    "exec task `{id}` must use command or script+runtime, not both"
                )));
            }
            if has_command && task.command.iter().any(String::is_empty) {
                return Err(invalid_value(format!(
                    "exec task `{id}` command entries must be non-empty"
                )));
            }
            if has_script {
                if task.runtime.as_deref() != Some("js") {
                    return Err(invalid_value(format!(
                        "exec task `{id}` script runtime must be js"
                    )));
                }
                validate_path(
                    &format!("task.{id}.script"),
                    task.script.as_deref().unwrap(),
                )?;
            }
            validate_io_fields(task, id)?;
        }
        TaskKind::Group => {}
    }

    validate_needs(config, &task.needs, &format!("task `{node}`"))
}

fn validate_io_fields(task: &Task, id: &str) -> Result<(), ConfigError> {
    if let Some(cwd) = &task.cwd {
        validate_path(&format!("task.{id}.cwd"), cwd)?;
    }
    for (i, input) in task.inputs.iter().enumerate() {
        validate_glob(&format!("task.{id}.inputs[{i}]"), input)?;
    }
    for (i, output) in task.outputs.iter().enumerate() {
        validate_path(&format!("task.{id}.outputs[{i}]"), output)?;
    }
    Ok(())
}

fn validate_needs(
    config: &Config,
    needs: &[String],
    owner: &str,
) -> Result<Vec<String>, ConfigError> {
    let mut normalized = Vec::new();
    let mut seen = BTreeSet::new();
    for raw in needs {
        let canonical = normalize_need(config, raw, owner)?;
        if !seen.insert(canonical.clone()) {
            return Err(ConfigError::new(
                "POLYORCH_CONFIG_DUPLICATE_EDGE",
                format!("{owner} declares duplicate normalized need `{canonical}`"),
            ));
        }
        normalized.push(canonical);
    }
    Ok(normalized)
}

fn normalize_need(config: &Config, raw: &str, owner: &str) -> Result<String, ConfigError> {
    if let Some(rest) = raw.strip_prefix("target:") {
        let (id, verb) = match rest.split_once('#') {
            Some((id, verb)) => {
                if verb.contains('#') || !is_target_action(config, id, verb) {
                    return Err(invalid_value(format!(
                        "{owner} has invalid target need verb: `{raw}`"
                    )));
                }
                (id, Some(verb))
            }
            None => (rest, None),
        };
        validate_id(&format!("{owner} need target id"), id)?;
        if !config.targets.contains_key(id) {
            return Err(unknown_ref(format!(
                "{owner} references unknown target in `{raw}`"
            )));
        }
        Ok(format!("target:{id}#{}", verb.unwrap_or("build")))
    } else if let Some(rest) = raw.strip_prefix("task:") {
        validate_id(&format!("{owner} need task id"), rest)?;
        if !config.tasks.contains_key(rest) {
            return Err(unknown_ref(format!(
                "{owner} references unknown task in `{raw}`"
            )));
        }
        Ok(format!("task:{rest}"))
    } else if let Some(rest) = raw.strip_prefix("artifact:") {
        let Some((target, artifact)) = rest.split_once('/') else {
            return Err(invalid_value(format!(
                "{owner} has invalid artifact need grammar: `{raw}`"
            )));
        };
        validate_id(&format!("{owner} artifact need target"), target)?;
        if !config.targets.contains_key(target) {
            return Err(unknown_ref(format!(
                "{owner} references unknown artifact target in `{raw}`"
            )));
        }
        if !is_artifact_id(artifact) {
            return Err(invalid_value(format!(
                "{owner} has invalid artifact id in `{raw}`"
            )));
        }
        Ok(format!("artifact:{target}/{artifact}"))
    } else {
        Err(invalid_value(format!(
            "{owner} has invalid typed need grammar: `{raw}`"
        )))
    }
}

fn detect_cycles(edges: &BTreeMap<String, Vec<String>>) -> Result<(), ConfigError> {
    let mut indegree: BTreeMap<String, usize> =
        edges.keys().map(|node| (node.clone(), 0)).collect();
    for deps in edges.values() {
        for dep in deps {
            let target = need_to_node(dep);
            *indegree.entry(target).or_insert(0) += 1;
        }
    }
    let mut queue: VecDeque<String> = indegree
        .iter()
        .filter(|(_, &deg)| deg == 0)
        .map(|(node, _)| node.clone())
        .collect();
    let mut visited = 0usize;
    while let Some(node) = queue.pop_front() {
        visited += 1;
        if let Some(deps) = edges.get(&node) {
            for dep in deps {
                let target = need_to_node(dep);
                if let Some(deg) = indegree.get_mut(&target) {
                    *deg = deg.saturating_sub(1);
                    if *deg == 0 {
                        queue.push_back(target);
                    }
                }
            }
        }
    }
    if visited != indegree.len() {
        return Err(ConfigError::new(
            "POLYORCH_CONFIG_CYCLE",
            "configuration dependency graph contains a cycle",
        ));
    }
    Ok(())
}

fn need_to_node(need: &str) -> String {
    if let Some(rest) = need.strip_prefix("artifact:") {
        let target = rest.split_once('/').map(|(t, _)| t).unwrap_or(rest);
        format!("target:{target}")
    } else if let Some(rest) = need.strip_prefix("target:") {
        let id = rest.split_once('#').map(|(id, _)| id).unwrap_or(rest);
        format!("target:{id}")
    } else {
        need.to_string()
    }
}

fn resolve_required_binding<V>(
    field: &str,
    explicit: Option<&str>,
    default: Option<&str>,
    bindings: &BTreeMap<String, V>,
) -> Result<String, ConfigError> {
    if let Some(id) = explicit {
        validate_id(field, id)?;
        if !bindings.contains_key(id) {
            return Err(unknown_ref(format!(
                "`{field}` references unknown binding `{id}`"
            )));
        }
        return Ok(id.to_string());
    }
    if let Some(id) = default {
        validate_id(field, id)?;
        if !bindings.contains_key(id) {
            return Err(unknown_ref(format!(
                "`{field}` default references unknown binding `{id}`"
            )));
        }
        return Ok(id.to_string());
    }
    if bindings.len() > 1 {
        Err(ConfigError::new(
            "POLYORCH_CONFIG_MISSING_KEY",
            format!(
                "`{field}` is ambiguous: {} bindings declared and no explicit/default selection",
                bindings.len()
            ),
        ))
    } else {
        Err(ConfigError::new(
            "POLYORCH_CONFIG_MISSING_KEY",
            format!("`{field}` is required but no binding was selected or declared"),
        ))
    }
}

fn resolve_optional_binding<V>(
    field: &str,
    explicit: Option<&str>,
    default: Option<&str>,
    bindings: &BTreeMap<String, V>,
) -> Result<Option<String>, ConfigError> {
    if explicit.is_none() && default.is_none() {
        return Ok(None);
    }
    let id = explicit.or(default).unwrap();
    validate_id(field, id)?;
    if !bindings.contains_key(id) {
        return Err(unknown_ref(format!(
            "`{field}` references unknown binding `{id}`"
        )));
    }
    Ok(Some(id.to_string()))
}

fn resolve_selector_impl(config: &Config, s: &str) -> Result<Selector, ConfigError> {
    if let Some(rest) = s.strip_prefix("bundle:") {
        let (id, verb) = match rest.split_once('#') {
            Some((id, verb)) => {
                if verb.contains('#') || !matches!(verb, "pack" | "install" | "deploy") {
                    return Err(invalid_value(format!(
                        "invalid bundle selector action: `{s}`"
                    )));
                }
                (id, verb)
            }
            None => (rest, "pack"),
        };
        validate_id("selector bundle id", id)?;
        if !config.bundles.contains_key(id) {
            return Err(unknown_ref(format!("unknown bundle in selector: `{s}`")));
        }
        return Ok(Selector {
            kind: SelectorKind::Bundle,
            id: id.to_string(),
            target: None,
            artifact: None,
            verb: Some(verb.to_string()),
        });
    }
    if let Some(rest) = s.strip_prefix("target:") {
        let (id, verb) = match rest.split_once('#') {
            Some((id, verb)) => {
                if verb.contains('#') || !is_target_action(config, id, verb) {
                    return Err(invalid_value(format!(
                        "invalid target selector verb: `{s}`"
                    )));
                }
                (id, verb)
            }
            None => (rest, "build"),
        };
        validate_id("selector target id", id)?;
        if !config.targets.contains_key(id) {
            return Err(unknown_ref(format!("unknown target in selector: `{s}`")));
        }
        return Ok(Selector {
            kind: SelectorKind::Target,
            id: id.to_string(),
            target: Some(id.to_string()),
            artifact: None,
            verb: Some(verb.to_string()),
        });
    }
    if let Some(rest) = s.strip_prefix("task:") {
        if rest.contains('#') || rest.contains(':') {
            return Err(invalid_value(format!("invalid task selector: `{s}`")));
        }
        validate_id("selector task id", rest)?;
        if !config.tasks.contains_key(rest) {
            return Err(unknown_ref(format!("unknown task in selector: `{s}`")));
        }
        return Ok(Selector {
            kind: SelectorKind::Task,
            id: rest.to_string(),
            target: None,
            artifact: None,
            verb: None,
        });
    }
    if let Some(rest) = s.strip_prefix("artifact:") {
        let Some((target, artifact)) = rest.split_once('/') else {
            return Err(invalid_value(format!("invalid artifact selector: `{s}`")));
        };
        validate_id("selector artifact target", target)?;
        if !is_artifact_id(artifact) {
            return Err(invalid_value(format!(
                "invalid artifact id in selector: `{s}`"
            )));
        }
        if !config.targets.contains_key(target) {
            return Err(unknown_ref(format!(
                "unknown artifact target in selector: `{s}`"
            )));
        }
        return Ok(Selector {
            kind: SelectorKind::Artifact,
            id: artifact.to_string(),
            target: Some(target.to_string()),
            artifact: Some(artifact.to_string()),
            verb: None,
        });
    }
    if s.is_empty() || s.contains(':') || s.contains('#') {
        return Err(invalid_value(format!("invalid selector: `{s}`")));
    }
    validate_id("selector id", s)?;
    let is_target = config.targets.contains_key(s);
    let is_task = config.tasks.contains_key(s);
    match (is_target, is_task) {
        (true, true) => Err(ConfigError::new(
            "POLYORCH_CONFIG_AMBIGUOUS_SELECTOR",
            format!("bare selector `{s}` matches both a target and a task"),
        )),
        (true, false) => Ok(Selector {
            kind: SelectorKind::Target,
            id: s.to_string(),
            target: Some(s.to_string()),
            artifact: None,
            verb: Some("build".to_string()),
        }),
        (false, true) => Ok(Selector {
            kind: SelectorKind::Task,
            id: s.to_string(),
            target: None,
            artifact: None,
            verb: None,
        }),
        (false, false) => Err(unknown_ref(format!("selector `{s}` matches nothing"))),
    }
}
