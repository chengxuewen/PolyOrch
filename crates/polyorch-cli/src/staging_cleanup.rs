//! Dedicated explicit cleanup for legacy bindings staging layout entries.
//!
//! Scope is intentionally narrow: only known pre-H1/R12 legacy names directly
//! under `dist/install/bindings` are removed. Current target prefixes and any
//! unknown/foreign entries are preserved; unknown entries fail closed.

use polyorch_config::Config;
use polyorch_core::diag::{Diagnostic, PolyError};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) const LEGACY_ENTRIES: &[&str] = &[
    "bindings", "cpp-util", "include", "lib", "share", "metadata",
];

pub(crate) struct CleanupPlan {
    pub(crate) root: PathBuf,
    pub(crate) legacy: Vec<String>,
    pub(crate) kept: Vec<String>,
}

fn no_symlink_path(root: &Path, parts: &[&str]) -> Result<PathBuf, PolyError> {
    let mut cur = root.to_path_buf();
    for part in parts {
        cur.push(part);
        match fs::symlink_metadata(&cur) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(PolyError::runtime(
                    Diagnostic::error(
                        "POLYORCH_USAGE_STAGING_CLEAN_REFUSED",
                        format!(
                            "refusing to clean across symlinked staging path component: {}",
                            cur.strip_prefix(root).unwrap_or(&cur).display()
                        ),
                    )
                    .with_help("Remove the symlink or clean the staging root manually."),
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(cur);
            }
            Err(error) => {
                return Err(PolyError::runtime(Diagnostic::error(
                    "POLYORCH_USAGE_STAGING_CLEAN_REFUSED",
                    format!("cannot inspect staging path {}: {error}", cur.display()),
                )));
            }
        }
    }
    Ok(cur)
}

pub(crate) fn install_root(root: &Path) -> Result<PathBuf, PolyError> {
    no_symlink_path(root, &["dist", "install", "bindings"])
}

/// Reject ordinary install actions when known pre-H1/R12 legacy layout entries
/// remain under the shared staging root.
pub(crate) fn ensure_no_legacy_entries(root: &Path) -> Result<(), PolyError> {
    let root_path = install_root(root)?;
    if !root_path.is_dir() {
        return Ok(());
    }
    let mut found = Vec::new();
    let entries = fs::read_dir(&root_path).map_err(|error| {
        PolyError::runtime(Diagnostic::error(
            "POLYORCH_USAGE_STAGING_LEGACY_LAYOUT",
            format!("cannot read staging root {}: {error}", root_path.display()),
        ))
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            PolyError::runtime(Diagnostic::error(
                "POLYORCH_USAGE_STAGING_LEGACY_LAYOUT",
                format!("cannot read staging entry: {error}"),
            ))
        })?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if LEGACY_ENTRIES.contains(&name.as_str()) {
            found.push(name);
        }
    }
    if found.is_empty() {
        return Ok(());
    }
    found.sort();
    Err(PolyError::runtime(
        Diagnostic::error(
            "POLYORCH_USAGE_STAGING_LEGACY_LAYOUT",
            format!(
                "legacy staging layout detected ({}); run `polyorch clean-staging-root --dry-run` then `--clear-stale-dist` or confirm interactively before installing",
                found.join(", ")
            ),
        )
        .with_help("Clean only known legacy entries with clean-staging-root; current target prefixes are preserved."),
    ))
}

pub(crate) fn plan(root: &Path, config: &Config) -> Result<CleanupPlan, PolyError> {
    let root_path = install_root(root)?;
    if !root_path.exists() {
        return Ok(CleanupPlan {
            root: root_path,
            legacy: Vec::new(),
            kept: Vec::new(),
        });
    }
    if !root_path.is_dir() {
        return Err(PolyError::runtime(
            Diagnostic::error(
                "POLYORCH_USAGE_STAGING_CLEAN_REFUSED",
                format!("staging root is not a directory: {}", root_path.display()),
            )
            .with_help("Remove the unexpected file or fix the workspace dist path manually."),
        ));
    }
    let current: std::collections::BTreeSet<&str> =
        config.targets.keys().map(String::as_str).collect();
    let mut entries: Vec<String> = Vec::new();
    for entry in fs::read_dir(&root_path).map_err(|error| {
        PolyError::runtime(Diagnostic::error(
            "POLYORCH_USAGE_STAGING_CLEAN_REFUSED",
            format!("cannot read staging root {}: {error}", root_path.display()),
        ))
    })? {
        let entry = entry.map_err(|error| {
            PolyError::runtime(Diagnostic::error(
                "POLYORCH_USAGE_STAGING_CLEAN_REFUSED",
                format!("cannot read staging entry: {error}"),
            ))
        })?;
        let name = entry.file_name().to_string_lossy().into_owned();
        entries.push(name);
    }
    entries.sort();
    let mut legacy = Vec::new();
    let mut kept = Vec::new();
    let mut unknown = Vec::new();
    for name in entries {
        if LEGACY_ENTRIES.contains(&name.as_str()) {
            let path = root_path.join(&name);
            let meta = fs::symlink_metadata(&path).map_err(|error| {
                PolyError::runtime(Diagnostic::error(
                    "POLYORCH_USAGE_STAGING_CLEAN_REFUSED",
                    format!("cannot inspect legacy entry `{name}`: {error}"),
                ))
            })?;
            if meta.file_type().is_symlink() {
                unknown.push(format!("{name} (symlink)"));
            } else {
                legacy.push(name);
            }
        } else if current.contains(name.as_str()) {
            kept.push(name);
        } else {
            unknown.push(name);
        }
    }
    if !unknown.is_empty() {
        let diag = Diagnostic::error(
            "POLYORCH_USAGE_STAGING_CLEAN_REFUSED",
            format!(
                "staging root contains unknown entries; refusing cleanup: {}",
                unknown.join(", ")
            ),
        )
        .with_help(
            "Move or remove unknown entries manually; cleanup only deletes known legacy layout entries.",
        )
        .with_detail(json!({"unknown": unknown, "legacy": legacy, "kept": kept}));
        return Err(PolyError::runtime(diag));
    }
    Ok(CleanupPlan {
        root: root_path,
        legacy,
        kept,
    })
}

pub(crate) fn execute(plan: &CleanupPlan) -> Result<Vec<String>, PolyError> {
    let mut deleted = Vec::new();
    for name in &plan.legacy {
        let path = plan.root.join(name);
        let meta = fs::symlink_metadata(&path).map_err(|error| {
            PolyError::runtime(Diagnostic::error(
                "POLYORCH_USAGE_STAGING_CLEAN_REFUSED",
                format!("cannot inspect legacy entry `{name}`: {error}"),
            ))
        })?;
        if meta.file_type().is_symlink() {
            return Err(PolyError::runtime(
                Diagnostic::error(
                    "POLYORCH_USAGE_STAGING_CLEAN_REFUSED",
                    format!("refusing to delete symlink legacy entry `{name}`"),
                )
                .with_help("Remove the symlink manually after verifying it is safe."),
            ));
        }
        if meta.is_dir() {
            fs::remove_dir_all(&path).map_err(|error| {
                PolyError::runtime(Diagnostic::error(
                    "POLYORCH_USAGE_STAGING_CLEAN_REFUSED",
                    format!("failed to remove legacy directory `{name}`: {error}"),
                ))
            })?;
        } else {
            fs::remove_file(&path).map_err(|error| {
                PolyError::runtime(Diagnostic::error(
                    "POLYORCH_USAGE_STAGING_CLEAN_REFUSED",
                    format!("failed to remove legacy entry `{name}`: {error}"),
                ))
            })?;
        }
        deleted.push(name.clone());
    }
    Ok(deleted)
}
