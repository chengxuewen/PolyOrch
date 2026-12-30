//! Core device model: normalized identity, inventory resolution, state and
//! operation preconditions/diagnostics shared by providers and the CLI.

use polyorch_config::{DeviceProfile, DeviceSelector};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DeviceState {
    Ready,
    Stopped,
    Booting,
    Offline,
    Unauthorized,
    Unpaired,
    NotFound,
    Unknown,
    UnsupportedHost,
    UnsupportedCapability,
}

impl DeviceState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Stopped => "stopped",
            Self::Booting => "booting",
            Self::Offline => "offline",
            Self::Unauthorized => "unauthorized",
            Self::Unpaired => "unpaired",
            Self::NotFound => "not_found",
            Self::Unknown => "unknown",
            Self::UnsupportedHost => "unsupported_host",
            Self::UnsupportedCapability => "unsupported_capability",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceOperation {
    List,
    Start,
    Stop,
    Install,
    Run,
    StopApp,
    Logs,
    Uninstall,
    ForwardAdd,
    ForwardRemove,
    ForwardList,
    Create,
    Delete,
    Erase,
    Pair,
    Connect,
}

impl DeviceOperation {
    pub fn name(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Install => "install",
            Self::Run => "run",
            Self::StopApp => "stop-app",
            Self::Logs => "logs",
            Self::Uninstall => "uninstall",
            Self::ForwardAdd => "forward-add",
            Self::ForwardRemove => "forward-remove",
            Self::ForwardList => "forward-list",
            Self::Create => "create",
            Self::Delete => "delete",
            Self::Erase => "erase",
            Self::Pair => "pair",
            Self::Connect => "connect",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInventoryItem {
    pub identity: String,
    pub provider: String,
    pub kind: String,
    pub state: DeviceState,
    #[serde(default)]
    pub avd: Option<String>,
    #[serde(default)]
    pub serial: Option<String>,
    #[serde(default)]
    pub udid: Option<String>,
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

pub fn canonical_identity(provider: &str, kind: &str, id: &str) -> String {
    format!("{provider}:{kind}:{id}")
}

pub fn lock_identity(provider: &str, kind: &str, id: &str) -> String {
    canonical_identity(provider, kind, id)
}

pub fn normalize_model(value: &str) -> String {
    value.replace(' ', "_")
}

pub fn normalize_runtime(value: &str) -> String {
    value
        .strip_prefix("com.apple.CoreSimulator.SimRuntime.")
        .unwrap_or(value)
        .to_string()
}

fn matches_profile(profile: &DeviceProfile, item: &DeviceInventoryItem) -> bool {
    if item.provider != profile.provider || item.kind != profile.kind {
        return false;
    }
    let sel = &profile.selector;
    if let Some(avd) = &sel.avd {
        return item.avd.as_deref() == Some(avd.as_str());
    }
    if let Some(serial) = &sel.serial {
        return item.serial.as_deref() == Some(serial.as_str());
    }
    if let Some(udid) = &sel.udid {
        return item.udid.as_deref() == Some(udid.as_str());
    }
    if let Some(m) = &sel.match_ {
        let mut any = false;
        if let Some(model) = &m.model {
            any = true;
            if item.model.as_deref().map(normalize_model).as_deref()
                != Some(normalize_model(model).as_str())
            {
                return false;
            }
        }
        if let Some(api) = m.api_level {
            any = true;
            if item.api_level != Some(api) {
                return false;
            }
        }
        if let Some(name) = &m.name {
            any = true;
            if item.name.as_deref() != Some(name.as_str()) {
                return false;
            }
        }
        if let Some(runtime) = &m.runtime {
            any = true;
            if item.runtime.as_deref().map(normalize_runtime).as_deref()
                != Some(normalize_runtime(runtime).as_str())
            {
                return false;
            }
        }
        if let Some(os) = &m.os_version {
            any = true;
            if item.os_version.as_deref() != Some(os.as_str()) {
                return false;
            }
        }
        return any;
    }
    false
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceResolution {
    Single(DeviceInventoryItem),
    NotFound,
    Ambiguous(Vec<DeviceInventoryItem>),
    UnsupportedHost,
}

pub fn resolve_device(
    profile: &DeviceProfile,
    inventory: &[DeviceInventoryItem],
) -> DeviceResolution {
    let candidates: Vec<DeviceInventoryItem> = inventory
        .iter()
        .filter(|item| matches_profile(profile, item))
        .cloned()
        .collect();
    match candidates.len() {
        0 => DeviceResolution::NotFound,
        1 => DeviceResolution::Single(candidates.into_iter().next().unwrap()),
        _ => DeviceResolution::Ambiguous(candidates),
    }
}

pub fn map_android_state(token: &str) -> DeviceState {
    let lower = token.trim().to_ascii_lowercase();
    match lower.as_str() {
        "device" | "online" | "ready" => DeviceState::Ready,
        "offline" => DeviceState::Offline,
        "unauthorized" => DeviceState::Unauthorized,
        "booting" | "starting" => DeviceState::Booting,
        "" => DeviceState::Unknown,
        other if other.contains("no permissions") || other.contains("permission") => {
            DeviceState::Offline
        }
        _ => DeviceState::Offline,
    }
}

pub fn map_ios_state(token: &str) -> DeviceState {
    match token.trim() {
        "Booted" | "booted" | "connected" | "available" => DeviceState::Ready,
        "Shutdown" | "shutdown" => DeviceState::Stopped,
        "Booting" | "booting" => DeviceState::Booting,
        "unpaired" | "Unpaired" => DeviceState::Unpaired,
        "unavailable" | "Unavailable" => DeviceState::Offline,
        _ => DeviceState::Unknown,
    }
}

pub fn artifact_kind_compatible(binding_kind: &str, provider: &str) -> bool {
    matches!(
        (binding_kind, provider),
        ("apk", "android") | ("app", "ios")
    )
}

pub fn precondition_error(operation: DeviceOperation, state: DeviceState) -> Option<&'static str> {
    use DeviceOperation::*;
    match operation {
        Install | Run | StopApp => match state {
            DeviceState::Ready => None,
            DeviceState::Stopped | DeviceState::Booting => Some("POLYORCH_DEVICE_NOT_READY"),
            DeviceState::Unauthorized => Some("POLYORCH_DEVICE_UNAUTHORIZED"),
            DeviceState::Offline => Some("POLYORCH_DEVICE_OFFLINE"),
            DeviceState::Unpaired => Some("POLYORCH_DEVICE_UNPAIRED"),
            DeviceState::NotFound => Some("POLYORCH_DEVICE_NOT_FOUND"),
            DeviceState::UnsupportedHost => Some("POLYORCH_DEVICE_UNSUPPORTED_HOST"),
            DeviceState::UnsupportedCapability => Some("POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY"),
            DeviceState::Unknown => Some("POLYORCH_DEVICE_NOT_READY"),
        },
        Start => match state {
            DeviceState::Stopped | DeviceState::Ready | DeviceState::Booting => None,
            DeviceState::NotFound | DeviceState::Unknown => Some("POLYORCH_DEVICE_NOT_FOUND"),
            DeviceState::UnsupportedHost => Some("POLYORCH_DEVICE_UNSUPPORTED_HOST"),
            DeviceState::UnsupportedCapability => Some("POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY"),
            DeviceState::Unauthorized => Some("POLYORCH_DEVICE_UNAUTHORIZED"),
            DeviceState::Offline => Some("POLYORCH_DEVICE_OFFLINE"),
            DeviceState::Unpaired => Some("POLYORCH_DEVICE_UNPAIRED"),
        },
        Stop => match state {
            DeviceState::Ready | DeviceState::Booting | DeviceState::Stopped => None,
            DeviceState::NotFound | DeviceState::Unknown => Some("POLYORCH_DEVICE_NOT_FOUND"),
            DeviceState::UnsupportedHost => Some("POLYORCH_DEVICE_UNSUPPORTED_HOST"),
            DeviceState::UnsupportedCapability => Some("POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY"),
            DeviceState::Unauthorized => Some("POLYORCH_DEVICE_UNAUTHORIZED"),
            DeviceState::Offline => Some("POLYORCH_DEVICE_OFFLINE"),
            DeviceState::Unpaired => Some("POLYORCH_DEVICE_UNPAIRED"),
        },
        Erase | Delete => match state {
            DeviceState::Stopped => None,
            DeviceState::Ready | DeviceState::Booting => Some("POLYORCH_DEVICE_DEVICE_RUNNING"),
            DeviceState::NotFound | DeviceState::Unknown => Some("POLYORCH_DEVICE_NOT_FOUND"),
            DeviceState::UnsupportedHost => Some("POLYORCH_DEVICE_UNSUPPORTED_HOST"),
            DeviceState::UnsupportedCapability => Some("POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY"),
            DeviceState::Unauthorized => Some("POLYORCH_DEVICE_UNAUTHORIZED"),
            DeviceState::Offline => Some("POLYORCH_DEVICE_OFFLINE"),
            DeviceState::Unpaired => Some("POLYORCH_DEVICE_UNPAIRED"),
        },
        _ => None,
    }
}

pub fn exit_code_for_code(code: &str) -> i32 {
    match code {
        "POLYORCH_DEVICE_OPERATION_FAILED"
        | "POLYORCH_DEVICE_DISCONNECTED"
        | "POLYORCH_DEVICE_BOOT_TIMEOUT"
        | "POLYORCH_DEVICE_LOCKED"
        | "POLYORCH_DEVICE_ERASE_PARTIAL" => 1,
        "POLYORCH_DEVICE_UNSUPPORTED_HOST" | "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY" => 3,
        _ => 2,
    }
}

pub fn profile_selector_summary(selector: &DeviceSelector) -> String {
    if let Some(avd) = &selector.avd {
        return format!("avd={avd}");
    }
    if let Some(serial) = &selector.serial {
        return format!("serial={serial}");
    }
    if let Some(udid) = &selector.udid {
        return format!("udid={udid}");
    }
    if let Some(m) = &selector.match_ {
        let mut parts = Vec::new();
        if let Some(model) = &m.model {
            parts.push(format!("model={model}"));
        }
        if let Some(api) = m.api_level {
            parts.push(format!("api_level={api}"));
        }
        if let Some(name) = &m.name {
            parts.push(format!("name={name}"));
        }
        if let Some(runtime) = &m.runtime {
            parts.push(format!("runtime={runtime}"));
        }
        if let Some(os) = &m.os_version {
            parts.push(format!("os_version={os}"));
        }
        return format!("match({})", parts.join(","));
    }
    "unknown".to_string()
}
