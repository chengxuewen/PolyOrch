//! Device artifact kind mapping, `.app` bundle validation and ref resolution.

use crate::digest::canonical_tree_digest;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

pub const APP_BUNDLE_MAX_DEPTH: usize = 8;
pub const APP_BUNDLE_MAX_ENTRIES: usize = 4096;
pub const APP_BUNDLE_MAX_BYTES: u64 = 4 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceArtifactRecord {
    pub id: String,
    pub kind: String,
    pub locator: String,
    pub digest: Option<String>,
    pub is_dir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedDeviceArtifact {
    pub id: String,
    pub kind: String,
    pub locator: String,
    pub digest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceArtifactError {
    NotFound(String),
    Ambiguous(String),
    Mismatch(String),
    Bundle(String),
}

impl DeviceArtifactError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "POLYORCH_DEVICE_ARTIFACT_NOT_FOUND",
            Self::Ambiguous(_) => "POLYORCH_DEVICE_ARTIFACT_AMBIGUOUS",
            Self::Mismatch(_) => "POLYORCH_DEVICE_ARTIFACT_MISMATCH",
            Self::Bundle(_) => "POLYORCH_DEVICE_ARTIFACT_MISMATCH",
        }
    }
}

impl std::fmt::Display for DeviceArtifactError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(m) | Self::Ambiguous(m) | Self::Mismatch(m) | Self::Bundle(m) => {
                write!(f, "{m}")
            }
        }
    }
}

impl std::error::Error for DeviceArtifactError {}

pub fn binding_kind_to_artifact_kind(binding_kind: &str) -> Option<&'static str> {
    match binding_kind {
        "apk" => Some("android-apk"),
        "app" => Some("ios-app"),
        _ => None,
    }
}

pub fn classify_output_kind(locator: &str, is_dir: bool) -> &'static str {
    if is_dir {
        if locator.ends_with(".app") {
            "ios-app"
        } else {
            "directory"
        }
    } else {
        let lower = locator.to_ascii_lowercase();
        if lower.ends_with(".apk") {
            "android-apk"
        } else {
            "file"
        }
    }
}

fn walk_bundle(
    root: &Path,
    dir: &Path,
    depth: usize,
    entries: &mut usize,
    bytes: &mut u64,
) -> Result<(), DeviceArtifactError> {
    if depth > APP_BUNDLE_MAX_DEPTH {
        return Err(DeviceArtifactError::Bundle(format!(
            "app bundle exceeds max depth {APP_BUNDLE_MAX_DEPTH}"
        )));
    }
    let rd = std::fs::read_dir(dir).map_err(|e| {
        DeviceArtifactError::Bundle(format!("cannot read bundle dir {}: {e}", dir.display()))
    })?;
    for entry in rd {
        let entry = entry.map_err(|e| DeviceArtifactError::Bundle(format!("read dir: {e}")))?;
        *entries += 1;
        if *entries > APP_BUNDLE_MAX_ENTRIES {
            return Err(DeviceArtifactError::Bundle(format!(
                "app bundle exceeds max entries {APP_BUNDLE_MAX_ENTRIES}"
            )));
        }
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|e| DeviceArtifactError::Bundle(format!("stat {}: {e}", path.display())))?;
        let ft = meta.file_type();
        if ft.is_symlink() {
            return Err(DeviceArtifactError::Bundle(format!(
                "app bundle rejects symlink {}",
                path.display()
            )));
        }
        if ft.is_dir() {
            walk_bundle(root, &path, depth + 1, entries, bytes)?;
        } else if ft.is_file() {
            *bytes = bytes.saturating_add(meta.len());
            if *bytes > APP_BUNDLE_MAX_BYTES {
                return Err(DeviceArtifactError::Bundle(format!(
                    "app bundle exceeds max bytes {APP_BUNDLE_MAX_BYTES}"
                )));
            }
        } else {
            return Err(DeviceArtifactError::Bundle(format!(
                "app bundle rejects special file {} (mode {:o})",
                path.display(),
                meta.mode()
            )));
        }
    }
    let _ = root;
    Ok(())
}

pub fn validate_app_bundle(path: &Path) -> Result<String, DeviceArtifactError> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| {
        DeviceArtifactError::Bundle(format!("cannot stat app bundle {}: {e}", path.display()))
    })?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(DeviceArtifactError::Bundle(format!(
            "{} is not a real directory bundle",
            path.display()
        )));
    }
    let mut entries = 0usize;
    let mut bytes = 0u64;
    walk_bundle(path, path, 0, &mut entries, &mut bytes)?;
    canonical_tree_digest(path)
        .map_err(|e| DeviceArtifactError::Bundle(format!("bundle digest failed: {e}")))
}

pub fn resolve_device_artifact(
    target_id: &str,
    ref_: &str,
    binding_kind: &str,
    records: &[DeviceArtifactRecord],
) -> Result<ResolvedDeviceArtifact, DeviceArtifactError> {
    let expected_kind = binding_kind_to_artifact_kind(binding_kind).ok_or_else(|| {
        DeviceArtifactError::Mismatch(format!("unsupported artifact kind `{binding_kind}`"))
    })?;
    let expected_id = if ref_.starts_with("artifact:") {
        ref_.to_string()
    } else {
        format!("artifact:{target_id}/{ref_}")
    };
    let matched: Vec<&DeviceArtifactRecord> = records
        .iter()
        .filter(|r| r.id == expected_id || r.id == ref_)
        .collect();
    if matched.is_empty() {
        return Err(DeviceArtifactError::NotFound(format!(
            "artifact `{expected_id}` was not produced by the declared verb"
        )));
    }
    if matched.len() > 1 {
        return Err(DeviceArtifactError::Ambiguous(format!(
            "artifact ref `{expected_id}` matched {} records",
            matched.len()
        )));
    }
    let rec = matched[0];
    if rec.kind != expected_kind {
        return Err(DeviceArtifactError::Mismatch(format!(
            "artifact `{}` has kind `{}`, expected `{expected_kind}`",
            rec.id, rec.kind
        )));
    }
    match binding_kind {
        "apk" if rec.is_dir || !rec.locator.ends_with(".apk") => {
            return Err(DeviceArtifactError::Mismatch(format!(
                "apk artifact `{}` must be an .apk file, got `{}`",
                rec.id, rec.locator
            )))
        }
        "app" if !rec.is_dir || !rec.locator.ends_with(".app") => {
            return Err(DeviceArtifactError::Mismatch(format!(
                "app artifact `{}` must be an .app directory, got `{}`",
                rec.id, rec.locator
            )))
        }
        _ => {}
    }
    Ok(ResolvedDeviceArtifact {
        id: rec.id.clone(),
        kind: rec.kind.clone(),
        locator: rec.locator.clone(),
        digest: rec.digest.clone(),
    })
}
