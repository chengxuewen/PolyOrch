//! Read-only FsRoot-backed workspace file tree, preview, and file operations.

use polyorch_core::fs::{FileKind, FsRoot};
use std::collections::HashSet;
use std::path::Path;

pub(crate) const FILE_PREVIEW_LIMIT_BYTES: u64 = 262_144;
pub(crate) const FILE_ENTRY_LIMIT: usize = 2000;
const PROTECTED_DIRS: [&str; 3] = [".git", ".polyorch", ".pixi"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FileRowKind {
    Dir,
    File,
    Symlink,
    Other,
    Truncated,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileRow {
    pub rel: String,
    pub label: String,
    pub kind: FileRowKind,
    pub depth: usize,
    pub expanded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FilePreview {
    pub rel: String,
    pub bytes: u64,
    pub lines: Vec<String>,
    pub binary: bool,
    pub truncated: bool,
    pub invalid_utf8: bool,
}

#[derive(Debug)]
pub(crate) struct FileTree {
    root: FsRoot,
    expanded: HashSet<String>,
    show_all: bool,
    rows: Vec<FileRow>,
    error: Option<String>,
}

/// True when any path component equals a protected state directory name.
pub(crate) fn is_protected_path(rel: &str) -> bool {
    rel.split('/')
        .any(|part| !part.is_empty() && PROTECTED_DIRS.contains(&part))
}

fn valid_component(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
        && !name.chars().any(|ch| ch.is_control())
}

fn join_rel(parent: &str, name: &str) -> String {
    if parent.is_empty() || parent == "." {
        name.to_string()
    } else {
        format!("{parent}/{name}")
    }
}

fn parent_of(rel: &str) -> &str {
    match rel.rsplit_once('/') {
        Some((parent, _)) => parent,
        None => "",
    }
}

impl FileTree {
    pub(crate) fn open(root: impl AsRef<Path>) -> Result<Self, String> {
        let root = FsRoot::open(root).map_err(|err| err.to_string())?;
        let mut tree = Self {
            root,
            expanded: HashSet::new(),
            show_all: false,
            rows: Vec::new(),
            error: None,
        };
        tree.rebuild()?;
        Ok(tree)
    }

    pub(crate) fn fs_root(&self) -> &FsRoot {
        &self.root
    }

    pub(crate) fn rows(&self) -> &[FileRow] {
        &self.rows
    }

    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub(crate) fn set_show_all(&mut self, show_all: bool) -> Result<(), String> {
        self.show_all = show_all;
        self.rebuild()
    }

    pub(crate) fn refresh(&mut self) -> Result<(), String> {
        self.rebuild()
    }

    pub(crate) fn toggle(&mut self, rel: &str) -> Result<(), String> {
        if self.expanded.contains(rel) {
            self.expanded.remove(rel);
        } else {
            if is_protected_path(rel) {
                // Protected dirs are still viewable/expandable in Show all.
            }
            self.expanded.insert(rel.to_string());
        }
        self.rebuild()
    }

    pub(crate) fn set_expanded(&mut self, rel: &str, expanded: bool) -> Result<(), String> {
        if expanded {
            self.expanded.insert(rel.to_string());
        } else {
            self.expanded.remove(rel);
        }
        self.rebuild()
    }

    #[cfg(test)]
    pub(crate) fn is_expanded(&self, rel: &str) -> bool {
        self.expanded.contains(rel)
    }

    fn rebuild(&mut self) -> Result<(), String> {
        let mut rows = Vec::new();
        let mut error = None;
        self.walk("", 0, &mut rows, &mut error);
        self.rows = rows;
        self.error = error;
        Ok(())
    }

    fn walk(&self, rel: &str, depth: usize, rows: &mut Vec<FileRow>, error: &mut Option<String>) {
        let listing = match self.root.read_dir_strict(rel, FILE_ENTRY_LIMIT) {
            Ok(listing) => listing,
            Err(err) => {
                if error.is_none() {
                    *error = Some(err.to_string());
                }
                return;
            }
        };
        let mut entries = listing.entries;
        entries.sort_by(|a, b| {
            let a_dir = a.kind == FileKind::Dir;
            let b_dir = b.kind == FileKind::Dir;
            b_dir.cmp(&a_dir).then_with(|| a.name.cmp(&b.name))
        });
        for entry in entries {
            if !entry.name_is_utf8 {
                rows.push(FileRow {
                    rel: join_rel(rel, &entry.name),
                    label: entry.name,
                    kind: FileRowKind::Error,
                    depth,
                    expanded: false,
                });
                continue;
            }
            if !self.show_all && entry.name.starts_with('.') && entry.kind != FileKind::Dir {
                continue;
            }
            let child_rel = join_rel(rel, &entry.name);
            match entry.kind {
                FileKind::Dir => {
                    let expanded = self.expanded.contains(&child_rel);
                    rows.push(FileRow {
                        rel: child_rel.clone(),
                        label: entry.name,
                        kind: FileRowKind::Dir,
                        depth,
                        expanded,
                    });
                    if expanded {
                        self.walk(&child_rel, depth + 1, rows, error);
                    }
                }
                FileKind::File => rows.push(FileRow {
                    rel: child_rel,
                    label: entry.name,
                    kind: FileRowKind::File,
                    depth,
                    expanded: false,
                }),
                FileKind::Symlink => rows.push(FileRow {
                    rel: child_rel,
                    label: entry.name,
                    kind: FileRowKind::Symlink,
                    depth,
                    expanded: false,
                }),
                FileKind::Other => rows.push(FileRow {
                    rel: child_rel,
                    label: entry.name,
                    kind: FileRowKind::Other,
                    depth,
                    expanded: false,
                }),
            }
        }
        if listing.truncated {
            rows.push(FileRow {
                rel: String::new(),
                label: format!("... truncated at {FILE_ENTRY_LIMIT} entries"),
                kind: FileRowKind::Truncated,
                depth,
                expanded: false,
            });
        }
    }

    pub(crate) fn preview(&self, rel: &str) -> Result<FilePreview, String> {
        if is_protected_path(rel) {
            // Protected dirs are viewable, so only path validation is needed here.
        }
        let bounded = self
            .root
            .read_file_bounded(rel, FILE_PREVIEW_LIMIT_BYTES)
            .map_err(|err| err.to_string())?;
        let bytes = bounded.bytes.len() as u64;
        let binary = bounded.bytes.iter().take(8192).any(|b| *b == 0);
        let invalid_utf8 = std::str::from_utf8(&bounded.bytes).is_err();
        let text = String::from_utf8_lossy(&bounded.bytes).into_owned();
        let lines = text
            .split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
            .collect();
        Ok(FilePreview {
            rel: rel.to_string(),
            bytes: if bounded.truncated {
                FILE_PREVIEW_LIMIT_BYTES
            } else {
                bytes
            },
            lines,
            binary,
            truncated: bounded.truncated,
            invalid_utf8,
        })
    }

    fn contains_protected_descendant(&self, rel: &str) -> Result<bool, String> {
        let listing = self
            .root
            .read_dir_strict(rel, FILE_ENTRY_LIMIT)
            .map_err(|err| err.to_string())?;
        for entry in listing.entries {
            if !entry.name_is_utf8 {
                continue;
            }
            let child = join_rel(rel, &entry.name);
            if is_protected_path(&child) {
                return Ok(true);
            }
            if entry.kind == FileKind::Dir && self.contains_protected_descendant(&child)? {
                return Ok(true);
            }
        }
        Ok(listing.truncated)
    }

    fn ensure_not_protected(&self, rel: &str, check_descendants: bool) -> Result<(), String> {
        if is_protected_path(rel) {
            return Err("protected state directory is read-only".to_string());
        }
        if check_descendants && self.contains_protected_descendant(rel)? {
            return Err("directory contains a protected state directory".to_string());
        }
        Ok(())
    }

    pub(crate) fn create_dir(&mut self, parent_dir: &str, name: &str) -> Result<String, String> {
        if !valid_component(name) {
            return Err("invalid folder name".to_string());
        }
        let parent = if parent_dir == "." { "" } else { parent_dir };
        let rel = join_rel(parent, name);
        self.ensure_not_protected(&rel, false)?;
        self.root
            .mkdir_strict(&rel)
            .map_err(|err| err.to_string())?;
        if !parent.is_empty() {
            self.expanded.insert(parent.to_string());
        }
        self.rebuild()?;
        Ok(rel)
    }

    pub(crate) fn rename(&mut self, rel: &str, new_name: &str) -> Result<String, String> {
        if !valid_component(new_name) {
            return Err("invalid file name".to_string());
        }
        let is_dir = self
            .rows
            .iter()
            .find(|row| row.rel == rel)
            .map(|row| row.kind == FileRowKind::Dir)
            .unwrap_or(false);
        self.ensure_not_protected(rel, is_dir)?;
        let parent = parent_of(rel);
        let target = join_rel(parent, new_name);
        self.ensure_not_protected(&target, false)?;
        if rel == target {
            return Ok(target);
        }
        self.root
            .rename_noreplace(rel, &target)
            .map_err(|err| err.to_string())?;
        let prefix = format!("{rel}/");
        let updated: Vec<String> = self
            .expanded
            .iter()
            .filter_map(|path| {
                if path == rel {
                    Some(target.clone())
                } else {
                    path.strip_prefix(&prefix)
                        .map(|rest| format!("{target}/{rest}"))
                }
            })
            .collect();
        self.expanded
            .retain(|path| path != rel && !path.starts_with(&prefix));
        self.expanded.extend(updated);
        self.rebuild()?;
        Ok(target)
    }

    pub(crate) fn delete(&mut self, rel: &str) -> Result<(), String> {
        let is_dir = self
            .rows
            .iter()
            .find(|row| row.rel == rel)
            .map(|row| row.kind == FileRowKind::Dir)
            .unwrap_or(false);
        self.ensure_not_protected(rel, is_dir)?;
        if is_dir {
            self.root
                .remove_dir_all_strict(rel)
                .map_err(|err| err.to_string())?;
            let prefix = format!("{rel}/");
            self.expanded
                .retain(|path| path != rel && !path.starts_with(&prefix));
        } else {
            self.root
                .remove_strict(rel)
                .map_err(|err| err.to_string())?;
        }
        self.rebuild()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    fn temp_ws(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "polyorch-tui-files-{name}-{}-{}",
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
    fn file_preview_strips_crlf_display_suffix() {
        let dir = temp_ws("preview-crlf");
        std::fs::write(dir.join("crlf"), b"a\r\nb\r\n").unwrap();
        std::fs::write(dir.join("lone"), b"x\ry").unwrap();
        std::fs::write(dir.join("mixed"), b"a\r\r\n").unwrap();
        let tree = FileTree::open(&dir).unwrap();
        let preview = tree.preview("crlf").unwrap();
        assert_eq!(preview.lines, vec!["a", "b", ""]);
        assert_eq!(preview.bytes, 6);
        assert!(!preview.truncated && !preview.binary && !preview.invalid_utf8);
        assert_eq!(tree.preview("lone").unwrap().lines, vec!["x\ry"]);
        assert_eq!(tree.preview("mixed").unwrap().lines, vec!["a\r", ""]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn file_tree_sorts_dirs_before_files_and_shows_dot_dirs_by_default() {
        let dir = temp_ws("sort");
        std::fs::create_dir_all(dir.join("zdir")).unwrap();
        std::fs::write(dir.join("a.txt"), b"a").unwrap();
        std::fs::write(dir.join(".env"), b"secret").unwrap();
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::create_dir_all(dir.join(".pixi")).unwrap();
        let mut tree = FileTree::open(&dir).unwrap();
        assert_eq!(
            tree.rows()
                .iter()
                .map(|r| r.label.as_str())
                .collect::<Vec<_>>(),
            vec![".git", ".pixi", "zdir", "a.txt"]
        );
        tree.set_show_all(true).unwrap();
        let labels: Vec<_> = tree.rows().iter().map(|r| r.label.as_str()).collect();
        assert!(labels.contains(&".env"));
        assert!(labels.contains(&".git"));
        assert!(labels.contains(&".pixi"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn file_tree_show_all_includes_state_dirs_dotfiles_but_protected_mutations_refused() {
        let dir = temp_ws("protected");
        std::fs::create_dir_all(dir.join(".git/objects")).unwrap();
        std::fs::write(dir.join(".git/objects/x"), b"x").unwrap();
        std::fs::write(dir.join(".env"), b"s").unwrap();
        let mut tree = FileTree::open(&dir).unwrap();
        tree.set_show_all(true).unwrap();
        assert!(tree.rows().iter().any(|r| r.rel == ".env"));
        assert!(tree.rows().iter().any(|r| r.rel == ".git"));
        assert!(tree.delete(".git").is_err());
        assert!(tree.rename(".git", "git2").is_err());
        assert!(tree.create_dir(".git", "new").is_err());
        assert!(tree.create_dir("", ".git").is_err());
        assert!(tree.rename(".env", ".git").is_err());
        assert!(tree.preview(".env").is_ok());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn file_tree_protects_nested_and_ancestor_directories_containing_git_polyorch_pixi() {
        let dir = temp_ws("nested-protected");
        std::fs::create_dir_all(dir.join("tools/AgentKit/.git")).unwrap();
        std::fs::write(dir.join("tools/AgentKit/.git/HEAD"), b"ref").unwrap();
        std::fs::create_dir_all(dir.join("tutorial/.polyorch/build")).unwrap();
        std::fs::create_dir_all(dir.join("tutorial/.pixi/envs")).unwrap();
        let mut tree = FileTree::open(&dir).unwrap();
        assert!(tree.delete("tools").is_err());
        assert!(tree.rename("tools", "tools2").is_err());
        assert!(tree.delete("tutorial").is_err());
        assert!(tree.rename("tutorial", "tutorial2").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn file_tree_never_follows_symlinks_or_relative_symlink_parents() {
        let dir = temp_ws("symlink");
        std::fs::create_dir_all(dir.join("real")).unwrap();
        std::fs::write(dir.join("real/a.txt"), b"a").unwrap();
        std::os::unix::fs::symlink("real", dir.join("link")).unwrap();
        std::os::unix::fs::symlink("real/a.txt", dir.join("leaf")).unwrap();
        let mut tree = FileTree::open(&dir).unwrap();
        let labels: Vec<_> = tree
            .rows()
            .iter()
            .map(|r| (r.label.as_str(), r.kind))
            .collect();
        assert!(labels.contains(&("link", FileRowKind::Symlink)));
        assert!(labels.contains(&("leaf", FileRowKind::Symlink)));
        assert!(tree.preview("link/a.txt").is_err());
        assert!(tree.delete("leaf").is_err());
        assert!(tree.preview("real/a.txt").is_ok());
        assert!(tree.create_dir("link", "x").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn file_tree_lists_non_utf8_names_as_distinct_inert_error_rows() {
        let dir = temp_ws("non-utf8");
        std::fs::write(
            dir.join(OsString::from_vec(vec![b'b', b'a', b'd', 0xff])),
            b"x",
        )
        .unwrap();
        std::fs::write(
            dir.join(OsString::from_vec(vec![b'b', b'a', b'd', 0xfe])),
            b"x",
        )
        .unwrap();
        let tree = FileTree::open(&dir).unwrap();
        let errors: Vec<_> = tree
            .rows()
            .iter()
            .filter(|r| r.kind == FileRowKind::Error)
            .collect();
        assert_eq!(errors.len(), 2);
        assert_ne!(errors[0].label, errors[1].label);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn file_tree_lists_other_kind_inert() {
        let dir = temp_ws("other");
        let fifo = dir.join("pipe");
        let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let tree = FileTree::open(&dir).unwrap();
        assert!(tree
            .rows()
            .iter()
            .any(|r| r.label == "pipe" && r.kind == FileRowKind::Other));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn file_tree_caps_directory_entries() {
        let dir = temp_ws("cap");
        for i in 0..(FILE_ENTRY_LIMIT + 1) {
            std::fs::write(dir.join(format!("f{i}")), b"x").unwrap();
        }
        let tree = FileTree::open(&dir).unwrap();
        assert_eq!(
            tree.rows()
                .iter()
                .filter(|r| r.kind == FileRowKind::File)
                .count(),
            FILE_ENTRY_LIMIT
        );
        assert!(tree.rows().iter().any(|r| r.kind == FileRowKind::Truncated));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn file_tree_refresh_preserves_existing_expansion() {
        let dir = temp_ws("refresh");
        std::fs::create_dir_all(dir.join("d/sub")).unwrap();
        std::fs::write(dir.join("d/sub/f"), b"f").unwrap();
        let mut tree = FileTree::open(&dir).unwrap();
        tree.set_expanded("d", true).unwrap();
        tree.set_expanded("d/sub", true).unwrap();
        assert!(tree.rows().iter().any(|r| r.rel == "d/sub/f"));
        std::fs::write(dir.join("d/new.txt"), b"n").unwrap();
        tree.refresh().unwrap();
        assert!(tree.rows().iter().any(|r| r.rel == "d/new.txt"));
        assert!(tree.rows().iter().any(|r| r.rel == "d/sub/f"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn file_preview_prefix_truncated_binary_invalid_utf8_and_escape_paths() {
        let dir = temp_ws("preview");
        let mut big = vec![b'a'; (FILE_PREVIEW_LIMIT_BYTES + 10) as usize];
        big[0] = b'a';
        std::fs::write(dir.join("big.txt"), big).unwrap();
        std::fs::write(dir.join("bin"), [b'a', 0, b'b']).unwrap();
        std::fs::write(dir.join("bad"), [0xff, 0xfe, b'a']).unwrap();
        let tree = FileTree::open(&dir).unwrap();
        let p = tree.preview("big.txt").unwrap();
        assert!(p.truncated);
        assert_eq!(p.bytes, FILE_PREVIEW_LIMIT_BYTES);
        assert_eq!(p.lines.join("\n").len() as u64, FILE_PREVIEW_LIMIT_BYTES);
        let b = tree.preview("bin").unwrap();
        assert!(b.binary);
        let bad = tree.preview("bad").unwrap();
        assert!(bad.invalid_utf8);
        assert!(tree.preview("../escape").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn file_create_dir_validates_single_component_and_refuses_existing_and_symlink_parent() {
        let dir = temp_ws("createdir");
        let mut tree = FileTree::open(&dir).unwrap();
        assert!(tree.create_dir("", "").is_err());
        assert!(tree.create_dir("", ".").is_err());
        assert!(tree.create_dir("", "..").is_err());
        assert!(tree.create_dir("", "a/b").is_err());
        assert!(tree.create_dir("", "a\\b").is_err());
        assert!(tree.create_dir("", "ok").is_ok());
        assert!(tree.create_dir("", "ok").is_err());
        std::os::unix::fs::symlink("ok", dir.join("link")).unwrap();
        assert!(tree.create_dir("link", "x").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn file_rename_noreplace_refuses_existing_protected_ancestor_and_descendant() {
        let dir = temp_ws("rename");
        std::fs::write(dir.join("a"), b"A").unwrap();
        std::fs::write(dir.join("b"), b"B").unwrap();
        std::fs::create_dir_all(dir.join("d/.git")).unwrap();
        let mut tree = FileTree::open(&dir).unwrap();
        assert!(tree.rename("a", "b").is_err());
        assert_eq!(std::fs::read(dir.join("b")).unwrap(), b"B");
        assert_eq!(tree.rename("a", "c").unwrap(), "c");
        assert!(tree.rename("c", ".git").is_err());
        assert!(tree.rename("d", "e").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn file_delete_refuses_protected_ancestor_or_descendant_and_handles_file_recursive_dir() {
        let dir = temp_ws("delete");
        std::fs::write(dir.join("a"), b"A").unwrap();
        std::fs::create_dir_all(dir.join("tree/sub")).unwrap();
        std::fs::write(dir.join("tree/sub/f"), b"f").unwrap();
        std::fs::create_dir_all(dir.join("tree/.pixi")).unwrap();
        let mut tree = FileTree::open(&dir).unwrap();
        tree.delete("a").unwrap();
        assert!(!dir.join("a").exists());
        assert!(tree.delete("tree").is_err());
        assert!(dir.join("tree/sub/f").exists());
        std::fs::remove_dir_all(dir.join("tree/.pixi")).unwrap();
        tree.refresh().unwrap();
        tree.delete("tree").unwrap();
        assert!(!dir.join("tree").exists());
        std::fs::remove_dir_all(&dir).ok();
    }
}
