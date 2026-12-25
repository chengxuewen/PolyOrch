//! Internal provider state-root and ownership/completion marker contract (D96).
//! Paths remain workspace-relative and unchanged from the D95 baseline.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

use crate::ProviderError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StateRootRole {
    Prefix,
    Home,
    Cache,
    Work,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateRootSpec {
    pub role: StateRootRole,
    pub path: String,
}

impl StateRootSpec {
    pub fn new(role: StateRootRole, path: impl Into<String>) -> Self {
        Self {
            role,
            path: path.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateRootKey {
    pub provider: String,
    pub binding: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toolchain: Option<String>,
}

impl StateRootKey {
    pub fn deps(
        provider: impl Into<String>,
        binding: impl Into<String>,
        toolchain: impl Into<String>,
    ) -> Self {
        Self {
            provider: provider.into(),
            binding: binding.into(),
            toolchain: Some(toolchain.into()),
        }
    }

    pub fn env(provider: impl Into<String>, binding: impl Into<String>) -> Self {
        Self {
            provider: provider.into(),
            binding: binding.into(),
            toolchain: None,
        }
    }

    pub fn marker_rel(&self) -> String {
        match &self.toolchain {
            Some(toolchain) => format!(
                ".polyorch/state/deps/{}/{}/{}.json",
                self.provider, self.binding, toolchain
            ),
            None => format!(
                ".polyorch/state/env/{}/{}.json",
                self.provider, self.binding
            ),
        }
    }

    pub fn tx_rel(&self) -> String {
        let suffix = self.toolchain.as_deref().unwrap_or("env");
        format!(
            ".polyorch/.tmp/tx-{}-{}-{suffix}.json",
            self.provider, self.binding
        )
    }
}

pub const STATE_MARKER_SCHEMA_VERSION: u32 = 1;
pub const STATE_LAYOUT_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StateEntryMarker {
    pub schema_version: u32,
    pub layout_version: u32,
    pub provider: String,
    pub binding: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toolchain: Option<String>,
    pub fingerprint: String,
    pub roots: Vec<StateRootSpec>,
    #[serde(default)]
    pub required_outputs: Vec<String>,
    pub completed_at: String,
}

impl StateEntryMarker {
    pub fn new(
        key: &StateRootKey,
        fingerprint: impl Into<String>,
        roots: Vec<StateRootSpec>,
        required_outputs: Vec<String>,
    ) -> Self {
        Self {
            schema_version: STATE_MARKER_SCHEMA_VERSION,
            layout_version: STATE_LAYOUT_VERSION,
            provider: key.provider.clone(),
            binding: key.binding.clone(),
            toolchain: key.toolchain.clone(),
            fingerprint: fingerprint.into(),
            roots,
            required_outputs,
            completed_at: String::new(),
        }
    }

    pub fn validate_key(&self, key: &StateRootKey) -> bool {
        self.schema_version == STATE_MARKER_SCHEMA_VERSION
            && self.layout_version == STATE_LAYOUT_VERSION
            && self.provider == key.provider
            && self.binding == key.binding
            && self.toolchain == key.toolchain
    }
}

pub fn marker_value(marker: &StateEntryMarker) -> Value {
    serde_json::to_value(marker).unwrap_or_else(|_| json!({}))
}

fn marker_error_code(error_code: &str, message: impl Into<String>) -> ProviderError {
    ProviderError::new(error_code, message)
}

pub fn load_marker(workspace_root: &Path, key: &StateRootKey) -> Option<StateEntryMarker> {
    let rel = key.marker_rel();
    let bytes =
        polyorch_core::state_fs::read_private_file(workspace_root, &rel, 1024 * 1024).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn store_marker(
    workspace_root: &Path,
    key: &StateRootKey,
    marker: &StateEntryMarker,
    error_code: &str,
) -> Result<(), ProviderError> {
    let rel = key.marker_rel();
    let mut bytes = serde_json::to_vec_pretty(&marker_value(marker)).map_err(|e| {
        marker_error_code(error_code, format!("cannot serialize state marker: {e}"))
    })?;
    bytes.push(b'\n');
    polyorch_core::state_fs::write_private_file(workspace_root, &rel, &bytes)
        .map_err(|e| marker_error_code(error_code, e.diagnostic.message))
}

pub fn clear_marker(workspace_root: &Path, key: &StateRootKey) {
    let _ = polyorch_core::state_fs::remove_file_if_exists(workspace_root, &key.marker_rel());
}

/// Every required output must exist and must not be a symlink leaf.
pub fn required_outputs_present(workspace_root: &Path, outputs: &[String]) -> bool {
    outputs.iter().all(|rel| {
        let path = workspace_root.join(rel);
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() => false,
            Ok(meta) if meta.is_dir() => std::fs::read_dir(&path)
                .map(|mut entries| entries.next().is_some())
                .unwrap_or(false),
            Ok(meta) => meta.is_file() && meta.len() > 0,
            Err(_) => false,
        }
    })
}

/// Marker ownership requires the exact key, root list, and required-output
/// contract for the current binding; a forged/stale marker must not bless a
/// legacy path as owned.
pub fn marker_layout_matches(
    workspace_root: &Path,
    key: &StateRootKey,
    roots: &[StateRootSpec],
    required_outputs: &[String],
) -> bool {
    load_marker(workspace_root, key).is_some_and(|marker| {
        marker.validate_key(key)
            && marker.roots == roots
            && marker.required_outputs == required_outputs
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatePathClass {
    Missing,
    Owned,
    Unrecognized,
}

/// Classify a live state root target using the marker file for `key`.
/// A path that exists without a valid matching marker is treated as legacy /
/// unrecognized and must not be overwritten or deleted.
pub fn classify_state_path(
    workspace_root: &Path,
    rel: &str,
    key: &StateRootKey,
    fingerprint: Option<&str>,
) -> StatePathClass {
    let exists = std::fs::symlink_metadata(workspace_root.join(rel)).is_ok();
    if !exists {
        return StatePathClass::Missing;
    }
    let Some(marker) = load_marker(workspace_root, key) else {
        return StatePathClass::Unrecognized;
    };
    if !marker.validate_key(key) {
        return StatePathClass::Unrecognized;
    }
    if let Some(fingerprint) = fingerprint {
        if marker.fingerprint != fingerprint {
            return StatePathClass::Owned;
        }
    }
    StatePathClass::Owned
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ConanProvider, CondaProvider, DependencyProvider, EnvironmentProvider, Mode, PixiProvider,
        RunContext, VcpkgProvider,
    };

    #[test]
    fn marker_paths_and_provider_roots_stay_compatible() {
        let deps_key = StateRootKey::deps("vcpkg", "fmt", "pixi");
        assert_eq!(
            deps_key.marker_rel(),
            ".polyorch/state/deps/vcpkg/fmt/pixi.json"
        );
        assert_eq!(
            StateRootKey::env("pixi", "dev").marker_rel(),
            ".polyorch/state/env/pixi/dev.json"
        );
        let ctx = RunContext::new("/tmp/ws", "linux-x64", Mode::Default).with_toolchain_id("pixi");
        let vcpkg =
            VcpkgProvider::from_binding("fmt", Some("vcpkg.json"), None, None, Some("x64-linux"))
                .unwrap();
        let roots = vcpkg.state_roots(&ctx);
        assert_eq!(roots[0].path, ".polyorch/deps/vcpkg/fmt/pixi");
        assert_eq!(roots[1].path, ".polyorch/cache/vcpkg/fmt/pixi");
        let conan = ConanProvider::from_binding(
            "zlib",
            Some("conanfile.py"),
            Some("conan.lock"),
            None,
            None,
        )
        .unwrap();
        let roots = conan.state_roots(&ctx);
        assert_eq!(roots[0].path, ".polyorch/deps/conan/zlib/pixi");
        assert_eq!(roots[1].path, ".polyorch/conan-home/zlib/pixi");
        let pixi = PixiProvider::from_binding(None, None, Some("env1")).unwrap();
        assert_eq!(pixi.state_roots(&ctx)[0].path, ".pixi/envs/env1");
        let conda = CondaProvider::from_binding(None, None, Some("env1")).unwrap();
        assert_eq!(conda.state_roots(&ctx)[0].path, ".polyorch/envs/conda/env1");
    }

    #[test]
    fn required_outputs_reject_empty_dirs_and_symlinks() {
        let dir = std::env::temp_dir().join(format!(
            "polyorch-state-roots-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(dir.join("empty")).unwrap();
        std::fs::create_dir_all(dir.join("full")).unwrap();
        std::fs::write(dir.join("full/file"), b"x").unwrap();
        std::fs::write(dir.join("file"), b"x").unwrap();
        std::fs::write(dir.join("empty-file"), b"").unwrap();
        std::os::unix::fs::symlink(dir.join("full"), dir.join("link")).unwrap();
        assert!(!required_outputs_present(&dir, &["empty".to_string()]));
        assert!(required_outputs_present(&dir, &["full".to_string()]));
        assert!(required_outputs_present(&dir, &["file".to_string()]));
        assert!(!required_outputs_present(&dir, &["empty-file".to_string()]));
        assert!(!required_outputs_present(&dir, &["link".to_string()]));
        assert!(!required_outputs_present(&dir, &["missing".to_string()]));
        std::fs::remove_dir_all(&dir).ok();
    }
}
