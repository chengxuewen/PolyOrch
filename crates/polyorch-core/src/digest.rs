//! Canonical tree digests and glob-based input digests.

use crate::diag::{Diagnostic, PolyError, Result};
use crate::glob::{expand_glob, glob_match};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

pub fn digest_bytes(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    format!("sha256:{}", hex(&hasher.finalize()))
}

pub fn digest_file(path: &Path) -> Result<String> {
    let mut file =
        std::fs::File::open(path).map_err(|err| PolyError::io("open file for digest", &err))?;
    let meta = file
        .metadata()
        .map_err(|err| PolyError::io("stat file for digest", &err))?;
    if !meta.is_file() {
        return Err(special_file_error(path));
    }
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|err| PolyError::io("read file for digest", &err))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("sha256:{}", hex(&hasher.finalize())))
}

/// Canonical tree SHA-256.
///
/// Records are sorted bytewise by `/`-separated relative path and ignore
/// timestamps/owners. Executable files are distinguished; symlinks include the
/// raw link target; special files are rejected; `.polyorch` is ignored.
pub fn canonical_tree_digest(path: &Path) -> Result<String> {
    let meta =
        std::fs::symlink_metadata(path).map_err(|err| PolyError::io("stat tree root", &err))?;
    if !meta.is_dir() {
        return Err(PolyError::validation(Diagnostic::error(
            "POLYORCH_INTERNAL_IO_ERROR",
            format!(
                "canonical tree digest requires a directory: {}",
                path.display()
            ),
        )));
    }
    let mut entries = Vec::new();
    collect_dir(path, "", &mut entries)?;
    entries.sort_by(|a, b| a.rel.cmp(&b.rel));
    let mut hasher = Sha256::new();
    for entry in entries {
        match entry.kind {
            EntryKind::Dir => {
                hasher.update(b"dir\0");
                hasher.update(entry.rel.as_bytes());
                hasher.update(b"\n");
            }
            EntryKind::Symlink { target } => {
                hasher.update(b"symlink\0");
                hasher.update(entry.rel.as_bytes());
                hasher.update(b"\0");
                hasher.update(&target);
                hasher.update(b"\n");
            }
            EntryKind::File { exec, digest, size } => {
                hasher.update(b"file\0");
                hasher.update(if exec { b"1" } else { b"0" });
                hasher.update(b"\0");
                hasher.update(digest.as_bytes());
                hasher.update(b"\0");
                hasher.update(size.to_string().as_bytes());
                hasher.update(b"\0");
                hasher.update(entry.rel.as_bytes());
                hasher.update(b"\n");
            }
        }
    }
    Ok(format!("sha256:{}", hex(&hasher.finalize())))
}

struct TreeEntry {
    rel: String,
    kind: EntryKind,
}

enum EntryKind {
    Dir,
    Symlink {
        target: Vec<u8>,
    },
    File {
        exec: bool,
        digest: String,
        size: u64,
    },
}

fn collect_dir(root: &Path, rel: &str, out: &mut Vec<TreeEntry>) -> Result<()> {
    let dir = if rel.is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    };
    let reader = std::fs::read_dir(&dir).map_err(|err| PolyError::io("read directory", &err))?;
    let mut names = Vec::new();
    for entry in reader {
        let entry = entry.map_err(|err| PolyError::io("read directory entry", &err))?;
        names.push(entry.file_name());
    }
    names.sort();
    for name in names {
        let name_string = name.to_string_lossy().into_owned();
        let child_rel = if rel.is_empty() {
            name_string
        } else {
            format!("{rel}/{name_string}")
        };
        if child_rel.split('/').any(|part| part == ".polyorch") {
            continue;
        }
        let child_path = root.join(&child_rel);
        let meta = std::fs::symlink_metadata(&child_path)
            .map_err(|err| PolyError::io("stat tree entry", &err))?;
        let file_type = meta.file_type();
        if file_type.is_dir() {
            out.push(TreeEntry {
                rel: child_rel.clone(),
                kind: EntryKind::Dir,
            });
            collect_dir(root, &child_rel, out)?;
        } else if file_type.is_symlink() {
            let target = std::fs::read_link(&child_path)
                .map_err(|err| PolyError::io("read symlink target", &err))?;
            out.push(TreeEntry {
                rel: child_rel,
                kind: EntryKind::Symlink {
                    target: target.as_os_str().as_bytes().to_vec(),
                },
            });
        } else if file_type.is_file() {
            let exec = meta.permissions().mode() & 0o111 != 0;
            out.push(TreeEntry {
                rel: child_rel,
                kind: EntryKind::File {
                    exec,
                    digest: digest_file(&child_path)?,
                    size: meta.len(),
                },
            });
        } else {
            return Err(special_file_error(&child_path));
        }
    }
    Ok(())
}

/// Digest a set of explicitly listed workspace-relative paths (sorted, deduped).
pub fn digest_paths(root: &Path, paths: &[String]) -> Result<String> {
    let mut sorted: Vec<String> = paths
        .iter()
        .map(|p| p.trim_start_matches("./").replace('\\', "/"))
        .filter(|p| !p.is_empty())
        .collect();
    sorted.sort();
    sorted.dedup();
    let mut hasher = Sha256::new();
    for rel in sorted {
        if rel.starts_with('/') || rel.split('/').any(|part| part == "..") {
            return Err(PolyError::validation(Diagnostic::error(
                "POLYORCH_TASK_FS_ESCAPE",
                format!("digest path {rel:?} escapes the workspace"),
            )));
        }
        let path = root.join(&rel);
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|err| PolyError::io(format!("stat {rel}"), &err))?;
        let file_type = meta.file_type();
        hasher.update(rel.as_bytes());
        hasher.update(b"\0");
        if file_type.is_dir() {
            let tree = canonical_tree_digest(&path)?;
            hasher.update(b"tree\0");
            hasher.update(tree.as_bytes());
        } else if file_type.is_symlink() {
            let target = std::fs::read_link(&path)
                .map_err(|err| PolyError::io("read symlink target", &err))?;
            hasher.update(b"symlink\0");
            hasher.update(target.as_os_str().as_bytes());
        } else if file_type.is_file() {
            let exec = meta.permissions().mode() & 0o111 != 0;
            hasher.update(b"file\0");
            hasher.update(if exec { b"1" } else { b"0" });
            hasher.update(b"\0");
            hasher.update(digest_file(&path)?.as_bytes());
        } else {
            return Err(special_file_error(&path));
        }
        hasher.update(b"\n");
    }
    Ok(format!("sha256:{}", hex(&hasher.finalize())))
}

/// Expand input globs and digest the matched set.
pub fn input_digest(root: &Path, patterns: &[String]) -> Result<String> {
    let mut paths = Vec::new();
    for pattern in patterns {
        let matches = expand_glob(root, pattern)?;
        if matches.is_empty() && !pattern.contains(['*', '?', '[']) {
            let path = root.join(pattern);
            if std::fs::symlink_metadata(&path).is_err() {
                return Err(PolyError::io(
                    format!("input path {pattern:?} does not exist"),
                    &std::io::Error::new(std::io::ErrorKind::NotFound, "missing input"),
                ));
            }
            if glob_match(pattern, pattern)? {
                paths.push(pattern.clone());
            }
        }
        paths.extend(matches);
    }
    digest_paths(root, &paths)
}

fn special_file_error(path: &Path) -> PolyError {
    PolyError::validation(
        Diagnostic::error(
            "POLYORCH_TASK_FS_SPECIAL_FILE",
            format!("special file is not allowed in digests: {}", path.display()),
        )
        .with_detail(serde_json::json!({ "path": path.display().to_string() })),
    )
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xf) as usize] as char);
    }
    out
}

use std::os::unix::fs::PermissionsExt;

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "polyorch-digest-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn canonical_digest_is_order_and_metadata_insensitive() {
        let dir = temp_dir("tree");
        std::fs::create_dir_all(dir.join("b")).unwrap();
        std::fs::write(dir.join("b/z.txt"), b"z").unwrap();
        std::fs::write(dir.join("a.txt"), b"a").unwrap();
        let first = canonical_tree_digest(&dir).unwrap();
        // Reorder mtimes, create in opposite order and add state dir.
        std::thread::sleep(std::time::Duration::from_millis(5));
        std::fs::write(dir.join("a.txt"), b"a").unwrap();
        std::fs::create_dir_all(dir.join(".polyorch/runs/r1")).unwrap();
        std::fs::write(dir.join(".polyorch/runs/r1/log"), b"log").unwrap();
        let second = canonical_tree_digest(&dir).unwrap();
        assert_eq!(first, second);
        assert!(first.starts_with("sha256:"));
        assert_eq!(first.len(), 7 + 64);

        // Exec bit changes digest.
        let mode_file = dir.join("a.txt");
        let mut perms = std::fs::metadata(&mode_file).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&mode_file, perms).unwrap();
        let third = canonical_tree_digest(&dir).unwrap();
        assert_ne!(first, third);

        // Symlink target changes digest.
        std::os::unix::fs::symlink("a.txt", dir.join("link")).unwrap();
        let fourth = canonical_tree_digest(&dir).unwrap();
        assert_ne!(third, fourth);
        std::fs::remove_file(dir.join("link")).unwrap();
        std::os::unix::fs::symlink("b/z.txt", dir.join("link")).unwrap();
        assert_ne!(fourth, canonical_tree_digest(&dir).unwrap());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn input_digest_expands_sorted_globs_and_rejects_special() {
        let dir = temp_dir("inputs");
        std::fs::create_dir_all(dir.join("idl/sub")).unwrap();
        std::fs::write(dir.join("idl/b.idl"), b"b").unwrap();
        std::fs::write(dir.join("idl/sub/a.idl"), b"a").unwrap();
        let digest = input_digest(&dir, &["idl/**/*.idl".into()]).unwrap();
        assert!(digest.starts_with("sha256:"));
        let missing = input_digest(&dir, &["idl/nope.idl".into()]).unwrap_err();
        assert_eq!(missing.code(), "POLYORCH_INTERNAL_IO_ERROR");

        // FIFO must be rejected when walked by tree digest.
        let fifo = dir.join("pipe");
        let c_path = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
        let rc = unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) };
        assert_eq!(rc, 0);
        let err = canonical_tree_digest(&dir).unwrap_err();
        assert_eq!(err.code(), "POLYORCH_TASK_FS_SPECIAL_FILE");
        std::fs::remove_dir_all(&dir).ok();
    }
}
