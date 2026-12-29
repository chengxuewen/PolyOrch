//! Confined private filesystem helpers for PolyOrch-owned `.polyorch` state.
//! Every component is opened relative to the workspace without following
//! symlinks; legitimate symlinks inside provider payloads are not touched here.

use crate::diag::{Diagnostic, PolyError, Result};
use crate::fs::{validate_rel_path, FileKind, FsRoot};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

pub const UNSAFE_PATH_CODE: &str = "POLYORCH_LOCAL_STATE_UNSAFE_PATH";

fn unsafe_path(rel: &str, message: impl Into<String>) -> PolyError {
    PolyError::validation(
        Diagnostic::error(UNSAFE_PATH_CODE, message.into())
            .with_help("Remove or replace the symlink/unsafe path under `.polyorch` and retry.")
            .with_detail(serde_json::json!({"path": rel})),
    )
}

fn map_error(rel: &str, error: PolyError) -> PolyError {
    if error.code() == UNSAFE_PATH_CODE {
        return error;
    }
    let message = format!("local state path `{rel}`: {}", error.diagnostic.message);
    let lower = message.to_ascii_lowercase();
    if lower.contains("symlink")
        || lower.contains("symbolic link")
        || lower.contains("escape")
        || lower.contains("not a directory")
        || lower.contains("unsafe")
        || lower.contains("nul")
    {
        unsafe_path(rel, message)
    } else {
        PolyError::io("local state path", &std::io::Error::other(message))
    }
}

fn normalize_rel(rel: &str) -> Result<String> {
    let comps = validate_rel_path(rel).map_err(|e| unsafe_path(rel, e.diagnostic.message))?;
    if comps.is_empty() {
        return Err(unsafe_path(
            rel,
            "state path must name an entry below the workspace root",
        ));
    }
    Ok(comps.join("/"))
}

/// Create a private (0700) directory chain under the workspace while rejecting
/// symlink components and non-directory collisions.
pub fn ensure_private_dir(workspace_root: &Path, rel: &str) -> Result<()> {
    let normalized = normalize_rel(rel)?;
    let fs_root = FsRoot::open(workspace_root).map_err(|e| map_error(&normalized, e))?;
    let comps = validate_rel_path(&normalized)?;
    let mut prefix = String::new();
    for comp in comps {
        if !prefix.is_empty() {
            prefix.push('/');
        }
        prefix.push_str(&comp);
        match fs_root.stat_strict(&prefix) {
            Ok(stat) if stat.kind == FileKind::Dir => {
                if stat.mode & 0o777 != 0o700 {
                    fs::set_permissions(
                        workspace_root.join(&prefix),
                        fs::Permissions::from_mode(0o700),
                    )
                    .map_err(|e| {
                        unsafe_path(
                            &prefix,
                            format!("cannot chmod state directory `{prefix}`: {e}"),
                        )
                    })?;
                }
            }
            Ok(stat) if stat.kind == FileKind::Symlink => {
                return Err(unsafe_path(
                    &prefix,
                    format!("state path component `{prefix}` must not be a symlink"),
                ));
            }
            Ok(_) => {
                return Err(unsafe_path(
                    &prefix,
                    format!("state path component `{prefix}` is not a directory"),
                ));
            }
            Err(_) => {
                fs_root
                    .mkdir_strict(&prefix)
                    .map_err(|e| map_error(&prefix, e))?;
                let stat = fs_root
                    .stat_strict(&prefix)
                    .map_err(|e| map_error(&prefix, e))?;
                if stat.kind != FileKind::Dir {
                    return Err(unsafe_path(
                        &prefix,
                        format!("state path component `{prefix}` is not a directory"),
                    ));
                }
                fs::set_permissions(
                    workspace_root.join(&prefix),
                    fs::Permissions::from_mode(0o700),
                )
                .map_err(|e| {
                    unsafe_path(
                        &prefix,
                        format!("cannot chmod state directory `{prefix}`: {e}"),
                    )
                })?;
            }
        }
    }
    Ok(())
}

/// Verify that an existing path has no symlink component and, if present, is
/// the expected kind. Missing paths are allowed unless `must_exist` is set.
pub fn check_no_symlink(workspace_root: &Path, rel: &str) -> Result<()> {
    let normalized = normalize_rel(rel)?;
    let fs_root = FsRoot::open(workspace_root).map_err(|e| map_error(&normalized, e))?;
    let comps = validate_rel_path(&normalized)?;
    let mut prefix = String::new();
    for comp in &comps {
        if !prefix.is_empty() {
            prefix.push('/');
        }
        prefix.push_str(comp);
        match fs_root.stat_strict(&prefix) {
            Ok(stat) if stat.kind == FileKind::Symlink => {
                return Err(unsafe_path(
                    &prefix,
                    format!("state path component `{prefix}` must not be a symlink"),
                ));
            }
            Ok(_) => {}
            Err(error) => {
                // Missing component: the rest of the path does not exist yet.
                if error
                    .diagnostic
                    .message
                    .to_ascii_lowercase()
                    .contains("no such file")
                {
                    return Ok(());
                }
                return Err(map_error(&prefix, error));
            }
        }
    }
    Ok(())
}

pub fn read_private_file(workspace_root: &Path, rel: &str, limit: u64) -> Result<Vec<u8>> {
    let normalized = normalize_rel(rel)?;
    check_no_symlink(workspace_root, &normalized)?;
    let fs_root = FsRoot::open(workspace_root).map_err(|e| map_error(&normalized, e))?;
    let stat = fs_root
        .stat_strict(&normalized)
        .map_err(|e| map_error(&normalized, e))?;
    if stat.kind == FileKind::Symlink {
        return Err(unsafe_path(
            &normalized,
            format!("state file `{normalized}` must not be a symlink"),
        ));
    }
    if !stat.is_file() {
        return Err(unsafe_path(
            &normalized,
            format!("state path `{normalized}` is not a regular file"),
        ));
    }
    let bounded = fs_root
        .read_file_bounded(&normalized, limit)
        .map_err(|e| map_error(&normalized, e))?;
    if bounded.truncated {
        return Err(unsafe_path(
            &normalized,
            format!("state file `{normalized}` exceeds size limit"),
        ));
    }
    Ok(bounded.bytes)
}

/// Read an optional private state file; returns `None` only when the path is
/// absent. Symlink components and non-regular leaves are still rejected.
pub fn read_optional_private_file(
    workspace_root: &Path,
    rel: &str,
    limit: u64,
) -> Result<Option<Vec<u8>>> {
    let normalized = normalize_rel(rel)?;
    check_no_symlink(workspace_root, &normalized)?;
    match fs::symlink_metadata(workspace_root.join(&normalized)) {
        Ok(meta) if meta.file_type().is_symlink() => Err(unsafe_path(
            &normalized,
            format!("state path `{normalized}` must not be a symlink"),
        )),
        Ok(_) => read_private_file(workspace_root, &normalized, limit).map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(PolyError::io(
            format!("stat state path `{normalized}`"),
            &error,
        )),
    }
}

/// Read a PolyOrch-owned private state file after validating no symlink,
/// exact 0600 mode, and current-user ownership. Missing files return `None`.
pub fn read_checked_private_file(
    workspace_root: &Path,
    rel: &str,
    limit: u64,
) -> Result<Option<Vec<u8>>> {
    let normalized = normalize_rel(rel)?;
    check_no_symlink(workspace_root, &normalized)?;
    let path = workspace_root.join(&normalized);
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(PolyError::io(
                format!("stat private state `{normalized}`"),
                &error,
            ))
        }
    };
    use std::os::unix::fs::MetadataExt;
    if meta.file_type().is_symlink() {
        return Err(unsafe_path(
            &normalized,
            format!("state file `{normalized}` must not be a symlink"),
        ));
    }
    if !meta.is_file() {
        return Err(unsafe_path(
            &normalized,
            format!("state path `{normalized}` is not a regular file"),
        ));
    }
    if meta.mode() & 0o777 != 0o600 {
        return Err(unsafe_path(
            &normalized,
            format!("state file `{normalized}` must be private (0600)"),
        ));
    }
    let euid = unsafe { libc::geteuid() };
    if meta.uid() != euid {
        return Err(unsafe_path(
            &normalized,
            format!("state file `{normalized}` is not owned by the current user"),
        ));
    }
    read_private_file(workspace_root, &normalized, limit).map(Some)
}

/// Read an activation cache file after validating no symlink, private mode,
/// and current-user ownership.
pub fn read_activation_file(workspace_root: &Path, rel: &str, limit: u64) -> Result<Vec<u8>> {
    let normalized = normalize_rel(rel)?;
    match read_checked_private_file(workspace_root, &normalized, limit)? {
        Some(bytes) => Ok(bytes),
        None => Err(unsafe_path(
            &normalized,
            format!("activation cache `{normalized}` is missing"),
        )),
    }
}

/// Atomically write a 0600 file under a private parent directory, rejecting
/// symlink components and leaf symlinks.
pub fn write_private_file(workspace_root: &Path, rel: &str, data: &[u8]) -> Result<()> {
    let normalized = normalize_rel(rel)?;
    let comps = validate_rel_path(&normalized)?;
    let parent_rel = if comps.len() > 1 {
        comps[..comps.len() - 1].join("/")
    } else {
        String::new()
    };
    if !parent_rel.is_empty() {
        ensure_private_dir(workspace_root, &parent_rel)?;
    }
    check_no_symlink(workspace_root, &normalized)?;
    let fs_root = FsRoot::open(workspace_root).map_err(|e| map_error(&normalized, e))?;
    if let Ok(stat) = fs_root.stat_strict(&normalized) {
        if stat.kind == FileKind::Symlink {
            return Err(unsafe_path(
                &normalized,
                format!("state file `{normalized}` must not be a symlink"),
            ));
        }
        if !stat.is_file() {
            return Err(unsafe_path(
                &normalized,
                format!("state path `{normalized}` is not a regular file"),
            ));
        }
    }
    fs_root
        .write_file_exact_mode(&normalized, data, 0o600)
        .map_err(|e| map_error(&normalized, e))?;
    Ok(())
}

pub fn remove_dir_all(workspace_root: &Path, rel: &str) -> Result<()> {
    let normalized = normalize_rel(rel)?;
    check_no_symlink(workspace_root, &normalized)?;
    let fs_root = FsRoot::open(workspace_root).map_err(|e| map_error(&normalized, e))?;
    fs_root
        .remove_dir_all_strict(&normalized)
        .map_err(|e| map_error(&normalized, e))
}

pub fn remove_file_if_exists(workspace_root: &Path, rel: &str) -> Result<()> {
    let normalized = normalize_rel(rel)?;
    check_no_symlink(workspace_root, &normalized)?;
    let fs_root = FsRoot::open(workspace_root).map_err(|e| map_error(&normalized, e))?;
    match fs_root.stat_strict(&normalized) {
        Ok(stat) if stat.kind == FileKind::Symlink => Err(unsafe_path(
            &normalized,
            format!("refusing to remove symlink `{normalized}`"),
        )),
        Ok(_) => fs_root
            .remove_strict(&normalized)
            .map_err(|e| map_error(&normalized, e)),
        Err(_) => Ok(()),
    }
}

pub fn rename(workspace_root: &Path, from: &str, to: &str) -> Result<()> {
    let from = normalize_rel(from)?;
    let to = normalize_rel(to)?;
    check_no_symlink(workspace_root, &from)?;
    check_no_symlink(workspace_root, &to)?;
    let fs_root = FsRoot::open(workspace_root).map_err(|e| map_error(&from, e))?;
    if let Ok(stat) = fs_root.stat_strict(&from) {
        if stat.kind == FileKind::Symlink {
            return Err(unsafe_path(
                &from,
                format!("refusing to rename symlink `{from}`"),
            ));
        }
    }
    fs_root
        .rename(&from, &to, true)
        .map_err(|e| map_error(&from, e))
}

/// Create a workspace directory chain without following symlink components.
pub fn ensure_dir(workspace_root: &Path, rel: &str) -> Result<()> {
    let normalized = normalize_rel(rel)?;
    let fs_root = FsRoot::open(workspace_root).map_err(|e| map_error(&normalized, e))?;
    fs_root
        .ensure_dir_all_strict(&normalized, 0o755)
        .map_err(|e| map_error(&normalized, e))
}

/// Remove an existing empty directory under the workspace without following
/// any symlink component. Missing paths are a no-op; non-empty or non-directory
/// entries are rejected.
pub fn remove_empty_dir(workspace_root: &Path, rel: &str) -> Result<()> {
    let normalized = normalize_rel(rel)?;
    check_no_symlink(workspace_root, &normalized)?;
    let fs_root = FsRoot::open(workspace_root).map_err(|e| map_error(&normalized, e))?;
    match fs_root.stat_strict(&normalized) {
        Ok(stat) => {
            if stat.kind == FileKind::Symlink {
                return Err(unsafe_path(
                    &normalized,
                    format!("refusing to remove symlink `{normalized}`"),
                ));
            }
            if stat.kind != FileKind::Dir {
                return Err(unsafe_path(
                    &normalized,
                    format!("path `{normalized}` is not a directory"),
                ));
            }
            let listing = fs_root
                .read_dir_strict(&normalized, 1)
                .map_err(|e| map_error(&normalized, e))?;
            if !listing.entries.is_empty() {
                return Err(unsafe_path(
                    &normalized,
                    format!("directory `{normalized}` is not empty"),
                ));
            }
            fs_root
                .remove_strict(&normalized)
                .map_err(|e| map_error(&normalized, e))
        }
        Err(error)
            if error
                .diagnostic
                .message
                .to_ascii_lowercase()
                .contains("no such file") =>
        {
            Ok(())
        }
        Err(error) => Err(map_error(&normalized, error)),
    }
}

/// Copy a regular file between confined workspace-relative paths.
pub fn copy_file(workspace_root: &Path, from: &str, to: &str) -> Result<()> {
    let from = normalize_rel(from)?;
    let to = normalize_rel(to)?;
    let fs_root = FsRoot::open(workspace_root).map_err(|e| map_error(&from, e))?;
    fs_root
        .copy_file_strict(&from, &to)
        .map_err(|e| map_error(&from, e))
}

/// Copy a directory tree to a fresh/empty confined destination.
pub fn copy_tree(workspace_root: &Path, from: &str, to: &str, reject_symlinks: bool) -> Result<()> {
    copy_tree_excluding_top(workspace_root, from, to, reject_symlinks, &[])
}

/// Copy a directory tree to a fresh/empty confined destination, skipping named
/// top-level entries.
pub fn copy_tree_excluding_top(
    workspace_root: &Path,
    from: &str,
    to: &str,
    reject_symlinks: bool,
    skip_top_level: &[&str],
) -> Result<()> {
    let from = normalize_rel(from)?;
    let to = normalize_rel(to)?;
    let fs_root = FsRoot::open(workspace_root).map_err(|e| map_error(&from, e))?;
    fs_root
        .copy_tree_strict_excluding_top(&from, &to, reject_symlinks, skip_top_level)
        .map_err(|e| map_error(&from, e))
}

/// Create a confined relative symlink under the workspace.
/// Atomically write a regular file under a confined workspace path, creating
/// parent directories without following symlinks.
pub fn write_file(workspace_root: &Path, rel: &str, data: &[u8]) -> Result<()> {
    let normalized = normalize_rel(rel)?;
    let comps = validate_rel_path(&normalized)?;
    let parent_rel = if comps.len() > 1 {
        comps[..comps.len() - 1].join("/")
    } else {
        String::new()
    };
    if !parent_rel.is_empty() {
        ensure_dir(workspace_root, &parent_rel)?;
    }
    check_no_symlink(workspace_root, &normalized)?;
    let fs_root = FsRoot::open(workspace_root).map_err(|e| map_error(&normalized, e))?;
    if let Ok(stat) = fs_root.stat_strict(&normalized) {
        if stat.kind == FileKind::Symlink {
            return Err(unsafe_path(
                &normalized,
                format!("refusing to write over symlink `{normalized}`"),
            ));
        }
        if !stat.is_file() {
            return Err(unsafe_path(
                &normalized,
                format!("path `{normalized}` is not a regular file"),
            ));
        }
    }
    fs_root
        .write_file_exact_mode(&normalized, data, 0o644)
        .map_err(|e| map_error(&normalized, e))?;
    Ok(())
}

pub fn create_symlink(workspace_root: &Path, rel: &str, target: &[u8]) -> Result<()> {
    let rel = normalize_rel(rel)?;
    let fs_root = FsRoot::open(workspace_root).map_err(|e| map_error(&rel, e))?;
    fs_root
        .create_symlink_strict(&rel, target)
        .map_err(|e| map_error(&rel, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_ws(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "polyorch-state-fs-{tag}-{}-{}",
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
    fn symlink_check_rejects_leaf_and_parent_components() {
        let ws = temp_ws("symlink");
        let outside = temp_ws("symlink-outside");
        fs::write(outside.join("keep"), b"keep").unwrap();
        std::os::unix::fs::symlink(&outside, ws.join(".polyorch")).unwrap();
        let err = check_no_symlink(&ws, ".polyorch").unwrap_err();
        assert_eq!(err.code(), UNSAFE_PATH_CODE);
        let err = write_private_file(&ws, ".polyorch/local-state.json", b"{}").unwrap_err();
        assert_eq!(err.code(), UNSAFE_PATH_CODE);
        assert_eq!(fs::read(outside.join("keep")).unwrap(), b"keep");
        assert!(!outside.join("local-state.json").exists());
        fs::remove_dir_all(&ws).ok();
        fs::remove_dir_all(&outside).ok();
    }

    #[test]
    fn safe_helpers_reject_parent_and_leaf_symlinks_and_escapes() {
        let ws = temp_ws("safe-helpers");
        let outside = temp_ws("safe-helpers-outside");
        fs::create_dir_all(outside.join("victim")).unwrap();
        fs::write(outside.join("victim/keep.txt"), b"keep").unwrap();
        fs::write(ws.join("input.txt"), b"payload").unwrap();
        // Parent component is a symlink pointing outside the workspace.
        std::os::unix::fs::symlink(&outside, ws.join(".polyorch")).unwrap();
        let err = remove_dir_all(&ws, ".polyorch/victim").unwrap_err();
        assert_eq!(err.code(), UNSAFE_PATH_CODE);
        assert_eq!(fs::read(outside.join("victim/keep.txt")).unwrap(), b"keep");
        let err = ensure_dir(&ws, ".polyorch/new-dir").unwrap_err();
        assert_eq!(err.code(), UNSAFE_PATH_CODE);
        assert!(!outside.join("new-dir").exists());
        let err = copy_file(&ws, "input.txt", ".polyorch/copy.txt").unwrap_err();
        assert_eq!(err.code(), UNSAFE_PATH_CODE);
        assert!(!outside.join("copy.txt").exists());
        fs::remove_file(ws.join(".polyorch")).unwrap();

        // Leaf symlink destination is rejected even when the parent is real.
        fs::create_dir_all(ws.join("real")).unwrap();
        std::os::unix::fs::symlink(outside.join("victim"), ws.join("real/link")).unwrap();
        let err = remove_empty_dir(&ws, "real/link").unwrap_err();
        assert_eq!(err.code(), UNSAFE_PATH_CODE);
        let err = copy_file(&ws, "real/link", "real/link/out.txt").unwrap_err();
        assert_eq!(err.code(), UNSAFE_PATH_CODE);
        let err = copy_file(&ws, "input.txt", "real/link").unwrap_err();
        assert_eq!(err.code(), UNSAFE_PATH_CODE);
        assert!(!outside.join("victim/out.txt").exists());

        // Escape components are rejected before touching the filesystem.
        let err = ensure_dir(&ws, "../escape").unwrap_err();
        assert_eq!(err.code(), UNSAFE_PATH_CODE);
        let err = copy_tree(&ws, "real", "../escape-out", true).unwrap_err();
        assert_eq!(err.code(), UNSAFE_PATH_CODE);
        let err = create_symlink(&ws, "real/abs", b"/etc/passwd").unwrap_err();
        assert_eq!(err.code(), UNSAFE_PATH_CODE);
        let err = create_symlink(&ws, "real/up", b"../../escape").unwrap_err();
        assert_eq!(err.code(), UNSAFE_PATH_CODE);
        fs::remove_dir_all(&ws).ok();
        fs::remove_dir_all(&outside).ok();
    }

    #[test]
    fn safe_copy_tree_and_rename_stay_confined() {
        let ws = temp_ws("safe-copy");
        fs::create_dir_all(ws.join("src/sub")).unwrap();
        fs::write(ws.join("src/sub/file.txt"), b"payload").unwrap();
        std::os::unix::fs::symlink("sub/file.txt", ws.join("src/link")).unwrap();
        copy_tree(&ws, "src", "dst", true).unwrap_err();
        copy_tree(&ws, "src", "dst", false).unwrap();
        assert_eq!(fs::read(ws.join("dst/sub/file.txt")).unwrap(), b"payload");
        assert!(fs::symlink_metadata(ws.join("dst/link"))
            .unwrap()
            .file_type()
            .is_symlink());
        // Existing non-empty destination is rejected.
        assert!(copy_tree(&ws, "src", "dst", false).is_err());
        // Top-level exclusions skip named entries only at the tree root.
        copy_tree_excluding_top(&ws, "src", "dst-skip", false, &["sub"]).unwrap();
        assert!(!ws.join("dst-skip/sub").exists());
        assert!(fs::symlink_metadata(ws.join("dst-skip/link"))
            .unwrap()
            .file_type()
            .is_symlink());
        // Rename rejects a symlinked destination parent.
        let outside = temp_ws("safe-copy-outside");
        std::os::unix::fs::symlink(&outside, ws.join("linked")).unwrap();
        assert!(rename(&ws, "dst", "linked/moved").is_err());
        assert!(!outside.join("moved").exists());
        assert!(ws.join("dst").exists());
        fs::remove_dir_all(&ws).ok();
        fs::remove_dir_all(&outside).ok();
    }
}
