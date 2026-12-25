//! Single owner for `.polyorch/local-state.json`: schema defaults, validation,
//! unknown-field preservation, and confined atomic private writes.

use crate::diag::{Diagnostic, PolyError, Result};
use serde_json::{json, Map, Value};
use std::path::Path;

pub const LOCAL_STATE_REL: &str = ".polyorch/local-state.json";
const MAX_LOCAL_STATE_BYTES: u64 = 16 * 1024 * 1024;

fn state_error(error_code: &str, message: impl Into<String>) -> PolyError {
    PolyError::validation(Diagnostic::error(error_code, message.into()))
}

fn default_state(platform: &str) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("schemaVersion".into(), json!(1));
    map.insert("platform".into(), json!(platform));
    map.insert("tools".into(), json!([]));
    map.insert("providers".into(), json!([]));
    map.insert("plugins".into(), json!([]));
    map.insert("updatedAt".into(), json!(""));
    map
}

/// Load local state as a JSON object. Returns `None` when the file is absent.
pub fn load(root: &Path, error_code: &str) -> Result<Option<Map<String, Value>>> {
    let bytes = match crate::state_fs::read_checked_private_file(
        root,
        LOCAL_STATE_REL,
        MAX_LOCAL_STATE_BYTES,
    ) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Ok(None),
        Err(error) if error.code() == "POLYORCH_LOCAL_STATE_UNSAFE_PATH" => return Err(error),
        Err(error) => {
            return Err(state_error(
                error_code,
                format!("cannot read local-state.json: {}", error.diagnostic.message),
            ));
        }
    };
    let parsed: Value = serde_json::from_slice(&bytes).map_err(|error| {
        state_error(error_code, format!("local-state.json is invalid: {error}"))
    })?;
    let Some(map) = parsed.as_object().cloned() else {
        return Err(state_error(
            error_code,
            "local-state.json must be a JSON object",
        ));
    };
    if map.get("schemaVersion").and_then(Value::as_u64) != Some(1) {
        return Err(state_error(
            error_code,
            "local-state.json has unsupported or missing schemaVersion",
        ));
    }
    if !map.get("platform").is_some_and(Value::is_string) {
        return Err(state_error(
            error_code,
            "local-state.json must contain a string platform",
        ));
    }
    for key in [
        "tools",
        "providers",
        "plugins",
        "dependencyStates",
        "depsTools",
        "conanProfiles",
    ] {
        if let Some(value) = map.get(key) {
            if !value.is_array() {
                return Err(state_error(
                    error_code,
                    format!("local-state.json field `{key}` must be an array"),
                ));
            }
        }
    }
    Ok(Some(map))
}

/// Load (or initialize) local state, mutate it, and atomically persist it.
/// Unknown fields are preserved; legacy records remain intact.
pub fn update(
    root: &Path,
    platform: &str,
    error_code: &str,
    mutate: impl FnOnce(&mut Map<String, Value>),
) -> Result<()> {
    let mut state = load(root, error_code)?.unwrap_or_else(|| default_state(platform));
    if !state.is_empty() && state.get("schemaVersion").is_none() {
        // Existing object without schema remains compatible; fill defaults below.
    }
    for key in ["schemaVersion", "platform", "tools", "providers", "plugins"] {
        match key {
            "schemaVersion" => {
                state.insert(key.into(), json!(1));
            }
            "platform" => {
                if !state.contains_key(key) {
                    state.insert(key.into(), json!(platform));
                }
            }
            _ => {
                if !state.contains_key(key) {
                    state.insert(key.into(), json!([]));
                }
            }
        }
    }
    mutate(&mut state);
    let mut bytes = serde_json::to_vec_pretty(&Value::Object(state)).map_err(|error| {
        state_error(
            error_code,
            format!("cannot serialize local-state.json: {error}"),
        )
    })?;
    bytes.push(b'\n');
    crate::state_fs::write_private_file(root, LOCAL_STATE_REL, &bytes).map_err(|error| {
        state_error(
            error_code,
            format!(
                "cannot write local-state.json: {}",
                error.diagnostic.message
            ),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    fn temp_root(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "polyorch-local-state-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn missing_file_initializes_schema_defaults_and_private_mode() {
        let root = temp_root("init");
        update(&root, "linux-x64", "POLYORCH_LOCK_MISMATCH", |map| {
            map.insert("custom".into(), json!({"keep": true}));
        })
        .unwrap();
        let map = load(&root, "POLYORCH_LOCK_MISMATCH").unwrap().unwrap();
        assert_eq!(map["schemaVersion"], 1);
        assert_eq!(map["platform"], "linux-x64");
        assert_eq!(map["tools"], json!([]));
        assert_eq!(map["providers"], json!([]));
        assert_eq!(map["plugins"], json!([]));
        assert_eq!(map["custom"]["keep"], true);
        let path = root.join(LOCAL_STATE_REL);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(root.join(".polyorch"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn invalid_json_and_unknown_nested_fields_are_handled() {
        let root = temp_root("invalid");
        fs::create_dir_all(root.join(".polyorch")).unwrap();
        fs::write(root.join(LOCAL_STATE_REL), b"not-json").unwrap();
        fs::set_permissions(
            root.join(LOCAL_STATE_REL),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        let err = load(&root, "POLYORCH_LOCK_MISMATCH").unwrap_err();
        assert_eq!(err.code(), "POLYORCH_LOCK_MISMATCH");
        let mut map = Map::new();
        map.insert("schemaVersion".into(), json!(1));
        map.insert("platform".into(), json!("linux-x64"));
        map.insert("plugins".into(), json!([{"id": "p", "nested": {"x": 1}}]));
        map.insert("futureField".into(), json!({"z": 2}));
        fs::write(
            root.join(LOCAL_STATE_REL),
            serde_json::to_vec(&Value::Object(map)).unwrap(),
        )
        .unwrap();
        fs::set_permissions(
            root.join(LOCAL_STATE_REL),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        update(&root, "linux-x64", "POLYORCH_LOCK_MISMATCH", |map| {
            map.insert("platform".into(), json!("linux-x64"));
        })
        .unwrap();
        let map = load(&root, "POLYORCH_LOCK_MISMATCH").unwrap().unwrap();
        assert_eq!(map["plugins"][0]["nested"]["x"], 1);
        assert_eq!(map["futureField"]["z"], 2);
        assert!(map.get("depsTools").is_none());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn schema_and_permissions_are_enforced_on_read() {
        let root = temp_root("schema");
        update(&root, "linux-x64", "POLYORCH_LOCK_MISMATCH", |_| {}).unwrap();
        let path = root.join(LOCAL_STATE_REL);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        let err = load(&root, "POLYORCH_LOCK_MISMATCH").unwrap_err();
        assert_eq!(err.code(), "POLYORCH_LOCAL_STATE_UNSAFE_PATH");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        value["schemaVersion"] = json!(99);
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let err = load(&root, "POLYORCH_LOCK_MISMATCH").unwrap_err();
        assert_eq!(err.code(), "POLYORCH_LOCK_MISMATCH");
        fs::remove_dir_all(&root).ok();
    }
}
