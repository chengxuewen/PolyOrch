//! fd-relative workspace confinement, built-in copy/link operations, and host fs primitives.

use crate::diag::{Diagnostic, PolyError, Result, EXIT_FAILURE};
use crate::glob::{expand_glob, glob_match_any, validate_glob};
use std::ffi::{CStr, CString, OsStr};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

const RESOLVE_NO_MAGICLINKS: u64 = 0x02;
const RESOLVE_NO_SYMLINKS: u64 = 0x04;
const RESOLVE_BENEATH: u64 = 0x08;
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
const SYS_OPENAT2: libc::c_long = 437;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteOutcome {
    Synced,
    DurabilityUnsupported,
    DurabilityUnconfirmed,
}

#[cfg(test)]
thread_local! {
    static PARENT_SYNC_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static PARENT_SYNC_ERRNO: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
    static FILE_SYNC_MODE_OBSERVER: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
    static PRE_COMMIT_FAILURE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
fn reset_write_test_state() {
    PARENT_SYNC_COUNT.with(|count| count.set(0));
    PARENT_SYNC_ERRNO.with(|errno| errno.set(0));
    FILE_SYNC_MODE_OBSERVER.with(|slot| slot.set(None));
    PRE_COMMIT_FAILURE.with(|flag| flag.set(false));
}

#[cfg(test)]
fn parent_sync_call_count() -> usize {
    PARENT_SYNC_COUNT.with(|count| count.get())
}

#[cfg(test)]
fn set_parent_sync_errno(errno: Option<i32>) {
    PARENT_SYNC_ERRNO.with(|cell| cell.set(errno.unwrap_or(0)));
}

#[cfg(test)]
fn take_file_sync_mode() -> Option<u32> {
    FILE_SYNC_MODE_OBSERVER.with(|slot| slot.take())
}

#[cfg(test)]
fn set_pre_commit_failure(enabled: bool) {
    PRE_COMMIT_FAILURE.with(|flag| flag.set(enabled));
}

#[cfg(test)]
fn record_file_sync_mode(fd: RawFd) {
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(fd, &mut st) } == 0 {
        FILE_SYNC_MODE_OBSERVER.with(|slot| slot.set(Some(st.st_mode & 0o777)));
    }
}

fn pre_commit_failure(rel: &str) -> Result<()> {
    #[cfg(test)]
    if PRE_COMMIT_FAILURE.with(|flag| flag.get()) {
        return Err(PolyError::io(
            format!("write {rel}"),
            &io::Error::other("pre-commit failpoint"),
        ));
    }
    let _ = rel;
    Ok(())
}

#[cfg(target_os = "linux")]
fn sync_parent_dir(parent: &OwnedFd) -> io::Result<()> {
    #[cfg(test)]
    {
        PARENT_SYNC_COUNT.with(|count| count.set(count.get() + 1));
        let errno = PARENT_SYNC_ERRNO.with(|cell| cell.get());
        if errno != 0 {
            return Err(io::Error::from_raw_os_error(errno));
        }
    }
    let rc = unsafe { libc::fsync(parent.as_raw_fd()) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(target_os = "linux"))]
fn sync_parent_dir(_parent: &OwnedFd) -> io::Result<()> {
    #[cfg(test)]
    PARENT_SYNC_COUNT.with(|count| count.set(count.get() + 1));
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "parent directory fsync unsupported",
    ))
}

fn parent_sync_unsupported(error: &io::Error) -> bool {
    if error.kind() == io::ErrorKind::Unsupported {
        return true;
    }
    let Some(code) = error.raw_os_error() else {
        return false;
    };
    code == libc::EINVAL || code == libc::ENOTSUP || code == libc::EOPNOTSUPP
}

fn map_parent_sync(parent: &OwnedFd) -> WriteOutcome {
    match sync_parent_dir(parent) {
        Ok(()) => WriteOutcome::Synced,
        Err(error) if parent_sync_unsupported(&error) => WriteOutcome::DurabilityUnsupported,
        Err(_) => WriteOutcome::DurabilityUnconfirmed,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    File,
    Dir,
    Symlink,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatInfo {
    pub kind: FileKind,
    pub mode: u32,
    pub size: u64,
    pub nlink: u64,
    pub dev: u64,
    pub ino: u64,
}

impl StatInfo {
    pub fn is_file(&self) -> bool {
        self.kind == FileKind::File
    }
    pub fn is_dir(&self) -> bool {
        self.kind == FileKind::Dir
    }
    pub fn is_symlink(&self) -> bool {
        self.kind == FileKind::Symlink
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirEntryInfo {
    pub name: String,
    pub stat: StatInfo,
}

/// Strict directory entry with escaped display name for non-UTF-8 byte names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StrictDirEntry {
    pub name: String,
    pub name_is_utf8: bool,
    pub kind: FileKind,
    pub mode: u32,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StrictDirListing {
    pub entries: Vec<StrictDirEntry>,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundedBytes {
    pub bytes: Vec<u8>,
    pub truncated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkMode {
    Symlink,
    Hardlink,
}

impl LinkMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "symlink" => Some(Self::Symlink),
            "hardlink" => Some(Self::Hardlink),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Symlink => "symlink",
            Self::Hardlink => "hardlink",
        }
    }
}

#[derive(Clone, Debug)]
pub struct CopyOptions {
    pub from: Vec<String>,
    pub to: String,
    pub exclude: Vec<String>,
    pub replace: bool,
}

impl CopyOptions {
    pub fn new(from: impl IntoIterator<Item = impl Into<String>>, to: impl Into<String>) -> Self {
        Self {
            from: from.into_iter().map(Into::into).collect(),
            to: to.into(),
            exclude: Vec::new(),
            replace: false,
        }
    }

    pub fn exclude(mut self, patterns: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.exclude = patterns.into_iter().map(Into::into).collect();
        self
    }

    pub fn replace(mut self, replace: bool) -> Self {
        self.replace = replace;
        self
    }
}

#[derive(Clone, Debug)]
pub struct LinkOptions {
    pub mode: LinkMode,
    pub from: String,
    pub to: String,
    pub replace: bool,
}

impl LinkOptions {
    pub fn new(mode: LinkMode, from: impl Into<String>, to: impl Into<String>) -> Self {
        Self {
            mode,
            from: from.into(),
            to: to.into(),
            replace: false,
        }
    }

    pub fn replace(mut self, replace: bool) -> Self {
        self.replace = replace;
        self
    }
}

/// Workspace root confined via directory file descriptors.
#[derive(Debug)]
pub struct FsRoot {
    fd: OwnedFd,
    root_path: PathBuf,
}

impl FsRoot {
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self> {
        let path = path.as_ref();
        let c_path = CString::new(path.as_os_str().as_bytes()).map_err(|_| {
            PolyError::validation(Diagnostic::error(
                "POLYORCH_TASK_FS_ESCAPE",
                "workspace root path contains NUL",
            ))
        })?;
        let raw = unsafe {
            libc::open(
                c_path.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
            )
        };
        if raw < 0 {
            return Err(PolyError::io(
                "open workspace root",
                &std::io::Error::last_os_error(),
            ));
        }
        Ok(Self {
            fd: unsafe { OwnedFd::from_raw_fd(raw) },
            root_path: path.to_path_buf(),
        })
    }

    pub fn root_path(&self) -> &std::path::Path {
        &self.root_path
    }

    /// Validate and normalize a workspace-relative path into components.
    pub fn components(&self, rel: &str) -> Result<Vec<String>> {
        validate_rel_path(rel)
    }

    fn open_dir_beneath(&self, rel: &str) -> Result<OwnedFd> {
        let comps = validate_rel_path(rel)?;
        self.open_dir_components(&comps)
    }

    fn open_dir_components(&self, comps: &[String]) -> Result<OwnedFd> {
        if comps.is_empty() {
            return dup_fd(self.fd.as_raw_fd());
        }
        let rel = comps.join("/");
        match openat2_beneath(
            self.fd.as_raw_fd(),
            &rel,
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
            0,
        ) {
            Ok(fd) => Ok(fd),
            Err(err) if is_openat2_unsupported(&err) => self.open_dir_fallback(comps),
            Err(err) => Err(map_escape_or_io(&rel, err)),
        }
    }

    /// Explicit dirfd fallback (also exercised by tests).
    #[allow(dead_code)]
    fn open_dir_fallback(&self, comps: &[String]) -> Result<OwnedFd> {
        let mut current = dup_fd(self.fd.as_raw_fd())?;
        for comp in comps {
            let c_comp = cstring(comp)?;
            let raw = unsafe {
                libc::openat(
                    current.as_raw_fd(),
                    c_comp.as_ptr(),
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                )
            };
            if raw < 0 {
                let err = std::io::Error::last_os_error();
                return Err(map_fs_error(&comps.join("/"), err));
            }
            current = unsafe { OwnedFd::from_raw_fd(raw) };
        }
        Ok(current)
    }

    fn open_parent(&self, comps: &[String]) -> Result<(OwnedFd, CString)> {
        let Some((leaf, parent_comps)) = comps.split_last() else {
            return Err(fs_escape_error(
                "",
                "path must name an entry below the workspace root",
            ));
        };
        let parent = self.open_dir_components(parent_comps)?;
        Ok((parent, cstring(leaf)?))
    }

    fn open_dir_strict(&self, comps: &[String]) -> Result<OwnedFd> {
        if comps.is_empty() {
            let dot = cstring(".")?;
            let raw = unsafe {
                libc::openat(
                    self.fd.as_raw_fd(),
                    dot.as_ptr(),
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
                )
            };
            if raw < 0 {
                return Err(map_fs_error(".", std::io::Error::last_os_error()));
            }
            return Ok(unsafe { OwnedFd::from_raw_fd(raw) });
        }
        let rel = comps.join("/");
        match openat2_beneath_strict(
            self.fd.as_raw_fd(),
            &rel,
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
        ) {
            Ok(fd) => Ok(fd),
            Err(err) if is_openat2_unsupported(&err) => self.open_dir_fallback(comps),
            Err(err) => Err(map_escape_or_io(&rel, err)),
        }
    }

    fn open_parent_strict(&self, comps: &[String]) -> Result<(OwnedFd, CString)> {
        let Some((leaf, parent_comps)) = comps.split_last() else {
            return Err(fs_escape_error(
                "",
                "path must name an entry below the workspace root",
            ));
        };
        let parent = self.open_dir_strict(parent_comps)?;
        Ok((parent, cstring(leaf)?))
    }

    fn open_file_strict(&self, rel: &str, flags: libc::c_int) -> Result<OwnedFd> {
        let comps = validate_rel_path(rel)?;
        if comps.is_empty() {
            return Err(fs_escape_error(
                rel,
                "cannot open the workspace root as a file",
            ));
        }
        let rel_norm = comps.join("/");
        match openat2_beneath_strict(self.fd.as_raw_fd(), &rel_norm, flags | libc::O_CLOEXEC) {
            Ok(fd) => Ok(fd),
            Err(err) if is_openat2_unsupported(&err) => {
                let (parent, leaf) = self.open_parent_strict(&comps)?;
                let raw = unsafe {
                    libc::openat(
                        parent.as_raw_fd(),
                        leaf.as_ptr(),
                        flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                    )
                };
                if raw < 0 {
                    return Err(map_escape_or_io(&rel_norm, std::io::Error::last_os_error()));
                }
                Ok(unsafe { OwnedFd::from_raw_fd(raw) })
            }
            Err(err) => Err(map_escape_or_io(&rel_norm, err)),
        }
    }

    pub fn stat_strict(&self, rel: &str) -> Result<StatInfo> {
        let comps = validate_rel_path(rel)?;
        if comps.is_empty() {
            return self.stat(rel);
        }
        let (parent, leaf) = self.open_parent_strict(&comps)?;
        let st = self.stat_parent_leaf(&parent, &leaf, rel)?;
        Ok(stat_info(&st))
    }

    pub fn path_exists_strict(&self, rel: &str) -> Result<bool> {
        let comps = validate_rel_path(rel)?;
        if comps.is_empty() {
            return Err(fs_escape_error(
                rel,
                "path must name an entry below the workspace root",
            ));
        }
        let (parent, leaf) = self.open_parent_strict(&comps)?;
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        let rc = unsafe {
            libc::fstatat(
                parent.as_raw_fd(),
                leaf.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if rc == 0 {
            return Ok(true);
        }
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() == Some(libc::ENOENT) {
            Ok(false)
        } else {
            Err(map_fs_error(rel, err))
        }
    }

    pub fn read_dir_strict(&self, rel: &str, limit: usize) -> Result<StrictDirListing> {
        let comps = validate_rel_path(rel)?;
        let dir = self.open_dir_strict(&comps)?;
        let mut names = list_dir_names_raw_limited(&dir, rel, limit)?;
        let truncated = names.len() > limit;
        if truncated {
            names.truncate(limit);
        }
        names.sort_by(|a, b| escape_name(a).0.cmp(&escape_name(b).0));
        let mut entries = Vec::with_capacity(names.len());
        for raw in names {
            let (name, name_is_utf8) = escape_name(&raw);
            let c_name =
                CString::new(raw).map_err(|_| fs_escape_error(rel, "name contains NUL"))?;
            let st = self.stat_parent_leaf(&dir, &c_name, &format!("{rel}/{name}"))?;
            entries.push(StrictDirEntry {
                name,
                name_is_utf8,
                kind: file_kind(st.st_mode & libc::S_IFMT),
                mode: st.st_mode & 0o7777,
                size: st.st_size.max(0) as u64,
            });
        }
        Ok(StrictDirListing { entries, truncated })
    }

    pub fn read_file_bounded(&self, rel: &str, limit: u64) -> Result<BoundedBytes> {
        let fd = self.open_file_strict(rel, libc::O_RDONLY | libc::O_NONBLOCK)?;
        let mut file = File::from(fd);
        let meta = file
            .metadata()
            .map_err(|err| PolyError::io(format!("stat {rel}"), &err))?;
        if !meta.is_file() {
            return Err(special_file_error(rel));
        }
        let max = limit.saturating_add(1);
        let mut data = Vec::new();
        Read::by_ref(&mut file)
            .take(max)
            .read_to_end(&mut data)
            .map_err(|err| PolyError::io(format!("read {rel}"), &err))?;
        let truncated = data.len() as u64 > limit;
        if truncated {
            data.truncate(limit as usize);
        }
        Ok(BoundedBytes {
            bytes: data,
            truncated,
        })
    }

    pub fn create_file_exclusive(&self, rel: &str, data: &[u8], mode: u32) -> Result<WriteOutcome> {
        let comps = validate_rel_path(rel)?;
        if comps.is_empty() {
            return Err(fs_escape_error(
                rel,
                "cannot write the workspace root as a file",
            ));
        }
        let (parent, leaf) = self.open_parent_strict(&comps)?;
        let fd = openat_create(
            &parent,
            &leaf,
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
            0o600,
        )?;
        let mut file = File::from(fd);
        let pre_commit = (|| -> Result<()> {
            file.write_all(data)
                .map_err(|err| PolyError::io(format!("write {rel}"), &err))?;
            fchmod(file.as_raw_fd(), mode & 0o777)?;
            pre_commit_failure(rel)?;
            #[cfg(test)]
            record_file_sync_mode(file.as_raw_fd());
            file.sync_all()
                .map_err(|err| PolyError::io(format!("sync {rel}"), &err))?;
            Ok(())
        })();
        drop(file);
        let result = match pre_commit {
            Ok(()) => Ok(map_parent_sync(&parent)),
            Err(error) => Err(error),
        };
        if result.is_err() {
            let _ = unlinkat_file(&parent, &leaf);
        }
        result
    }

    pub fn write_file_exact_mode(&self, rel: &str, data: &[u8], mode: u32) -> Result<WriteOutcome> {
        let comps = validate_rel_path(rel)?;
        if comps.is_empty() {
            return Err(fs_escape_error(
                rel,
                "cannot write the workspace root as a file",
            ));
        }
        let (parent, leaf) = self.open_parent_strict(&comps)?;
        let temp = create_temp_name("write-exact");
        let temp_fd = openat_create(
            &parent,
            &temp,
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
            0o600,
        )?;
        let mut file = File::from(temp_fd);
        let pre_commit = (|| -> Result<()> {
            file.write_all(data)
                .map_err(|err| PolyError::io(format!("write {rel}"), &err))?;
            fchmod(file.as_raw_fd(), mode & 0o777)?;
            pre_commit_failure(rel)?;
            #[cfg(test)]
            record_file_sync_mode(file.as_raw_fd());
            file.sync_all()
                .map_err(|err| PolyError::io(format!("sync {rel}"), &err))?;
            Ok(())
        })();
        drop(file);
        let result = match pre_commit {
            Ok(()) => match finalize_replace(
                &parent,
                &temp,
                &leaf,
                true,
                false,
                "POLYORCH_TASK_FS_ATOMIC_REPLACE_UNSUPPORTED",
                rel,
            ) {
                Ok(()) => Ok(map_parent_sync(&parent)),
                Err(error) => Err(error),
            },
            Err(error) => Err(error),
        };
        if result.is_err() {
            let _ = unlinkat_file(&parent, &temp);
        }
        result
    }

    pub fn rename_noreplace(&self, from: &str, to: &str) -> Result<()> {
        let from_comps = validate_rel_path(from)?;
        let to_comps = validate_rel_path(to)?;
        if from_comps.is_empty() || to_comps.is_empty() {
            return Err(fs_escape_error(
                if from_comps.is_empty() { from } else { to },
                "rename requires entry paths below the workspace root",
            ));
        }
        let (from_parent, from_leaf) = self.open_parent_strict(&from_comps)?;
        let (to_parent, to_leaf) = self.open_parent_strict(&to_comps)?;
        let rc = unsafe {
            libc::syscall(
                libc::SYS_renameat2,
                from_parent.as_raw_fd(),
                from_leaf.as_ptr(),
                to_parent.as_raw_fd(),
                to_leaf.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        if rc == 0 {
            return Ok(());
        }
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() == Some(libc::ENOSYS) || err.raw_os_error() == Some(libc::EINVAL) {
            return rename_noreplace_fallback(
                &from_parent,
                &from_leaf,
                &to_parent,
                &to_leaf,
                from,
                to,
            );
        }
        if err.raw_os_error() == Some(libc::EEXIST) || err.raw_os_error() == Some(libc::ENOTEMPTY) {
            return Err(fs_atomic_error(
                "POLYORCH_TASK_FS_ATOMIC_REPLACE_UNSUPPORTED",
                format!("rename destination {to:?} already exists"),
                to,
                None,
            ));
        }
        Err(map_fs_error(to, err))
    }

    pub fn mkdir_strict(&self, rel: &str) -> Result<()> {
        let comps = validate_rel_path(rel)?;
        if comps.is_empty() {
            return Ok(());
        }
        let (parent, leaf) = self.open_parent_strict(&comps)?;
        let rc = unsafe { libc::mkdirat(parent.as_raw_fd(), leaf.as_ptr(), 0o755) };
        if rc != 0 {
            return Err(map_fs_error(rel, std::io::Error::last_os_error()));
        }
        Ok(())
    }

    /// Create a directory chain below the workspace root without following any
    /// symlink component and without crossing a non-directory entry.
    pub fn ensure_dir_all_strict(&self, rel: &str, mode: u32) -> Result<()> {
        let comps = validate_rel_path(rel)?;
        let mut current = dup_fd(self.fd.as_raw_fd())?;
        let mut prefix = String::new();
        for comp in comps {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(&comp);
            let c_comp = cstring(&comp)?;
            let raw = unsafe {
                libc::openat(
                    current.as_raw_fd(),
                    c_comp.as_ptr(),
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                )
            };
            if raw >= 0 {
                current = unsafe { OwnedFd::from_raw_fd(raw) };
                continue;
            }
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() != Some(libc::ENOENT) {
                return Err(map_escape_or_io(&prefix, err));
            }
            let rc = unsafe {
                libc::mkdirat(
                    current.as_raw_fd(),
                    c_comp.as_ptr(),
                    (mode & 0o777) as libc::mode_t,
                )
            };
            if rc != 0 {
                let mkdir_err = std::io::Error::last_os_error();
                if mkdir_err.raw_os_error() != Some(libc::EEXIST) {
                    return Err(map_fs_error(&prefix, mkdir_err));
                }
            }
            let raw = unsafe {
                libc::openat(
                    current.as_raw_fd(),
                    c_comp.as_ptr(),
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                )
            };
            if raw < 0 {
                return Err(map_escape_or_io(&prefix, std::io::Error::last_os_error()));
            }
            current = unsafe { OwnedFd::from_raw_fd(raw) };
        }
        Ok(())
    }

    /// Copy a regular file from one confined workspace path to another. The
    /// source is opened without following symlinks; any symlink in either parent
    /// chain or at the destination leaf is rejected.
    pub fn copy_file_strict(&self, from: &str, to: &str) -> Result<()> {
        let from_comps = validate_rel_path(from)?;
        if from_comps.is_empty() {
            return Err(fs_escape_error(from, "copy source must name an entry"));
        }
        let to_comps = validate_rel_path(to)?;
        if to_comps.is_empty() {
            return Err(fs_escape_error(to, "copy destination must name an entry"));
        }
        let src_fd = self.open_file_strict(from, libc::O_RDONLY | libc::O_NONBLOCK)?;
        let mut src_stat: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstat(src_fd.as_raw_fd(), &mut src_stat) } != 0 {
            return Err(map_fs_error(from, std::io::Error::last_os_error()));
        }
        if file_kind(src_stat.st_mode & libc::S_IFMT) != FileKind::File {
            return Err(special_file_error(from));
        }
        let (parent, leaf) = self.open_parent_strict(&to_comps)?;
        if let Some(existing) = stat_opt(&parent, &leaf)? {
            let kind = file_kind(existing.st_mode & libc::S_IFMT);
            if kind == FileKind::Symlink {
                return Err(fs_escape_error(to, "refusing to copy over a symlink"));
            }
            if kind != FileKind::File {
                return Err(fs_atomic_error(
                    "POLYORCH_TASK_COPY_FAILED",
                    format!("copy destination {to:?} is not a regular file"),
                    to,
                    Some(existing.st_mode),
                ));
            }
        }
        let temp = create_temp_name("safe-copy");
        let dest_fd = openat_create(
            &parent,
            &temp,
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
            0o600,
        )?;
        let copy_result = (|| -> Result<()> {
            let mut src = File::from(src_fd);
            let mut dst = File::from(dest_fd);
            std::io::copy(&mut src, &mut dst)
                .map_err(|err| PolyError::io(format!("copy {from} -> {to}"), &err))?;
            fchmod(dst.as_raw_fd(), file_clean_mode(src_stat.st_mode))?;
            dst.flush()
                .map_err(|err| PolyError::io(format!("copy flush {to}"), &err))?;
            Ok(())
        })();
        if let Err(err) = copy_result {
            let _ = unlinkat_file(&parent, &temp);
            return Err(err);
        }
        let rc = unsafe {
            libc::renameat(
                parent.as_raw_fd(),
                temp.as_ptr(),
                parent.as_raw_fd(),
                leaf.as_ptr(),
            )
        };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            let _ = unlinkat_file(&parent, &temp);
            return Err(map_fs_error(to, err));
        }
        Ok(())
    }

    /// Copy a directory tree into a fresh/empty destination. Symlinks are
    /// rejected by default; when allowed they must stay inside the source tree.
    pub fn copy_tree_strict(&self, from: &str, to: &str, reject_symlinks: bool) -> Result<()> {
        self.copy_tree_strict_excluding_top(from, to, reject_symlinks, &[])
    }

    /// Copy a directory tree while skipping named top-level entries.
    pub fn copy_tree_strict_excluding_top(
        &self,
        from: &str,
        to: &str,
        reject_symlinks: bool,
        skip_top_level: &[&str],
    ) -> Result<()> {
        let from_comps = validate_rel_path(from)?;
        if from_comps.is_empty() {
            return Err(fs_escape_error(from, "copy source must name an entry"));
        }
        let to_comps = validate_rel_path(to)?;
        if to_comps.is_empty() {
            return Err(fs_escape_error(to, "copy destination must name an entry"));
        }
        let from_rel = from_comps.join("/");
        let to_rel = to_comps.join("/");
        let src_stat = self.stat_strict(&from_rel)?;
        if src_stat.kind != FileKind::Dir {
            return Err(fs_atomic_error(
                "POLYORCH_TASK_COPY_FAILED",
                format!("copy source {from_rel:?} is not a directory"),
                &from_rel,
                Some(0),
            ));
        }
        self.ensure_dir_all_strict(&to_rel, 0o755)?;
        let dest_dir = self.open_dir_strict(&to_comps)?;
        if !dir_is_empty(&dest_dir)? {
            return Err(fs_atomic_error(
                "POLYORCH_TASK_COPY_FAILED",
                format!("copy destination {to_rel:?} must be empty"),
                &to_rel,
                None,
            ));
        }
        self.copy_tree_contents_strict(
            &from_rel,
            &to_rel,
            &from_comps,
            reject_symlinks,
            skip_top_level,
            true,
        )
    }

    fn copy_tree_contents_strict(
        &self,
        from_rel: &str,
        to_rel: &str,
        from_root_comps: &[String],
        reject_symlinks: bool,
        skip_top_level: &[&str],
        at_top: bool,
    ) -> Result<()> {
        let listing = self.read_dir_strict(from_rel, 1_000_000)?;
        for entry in listing.entries {
            if !entry.name_is_utf8 {
                return Err(special_file_error(&format!("{from_rel}/{}", entry.name)));
            }
            if at_top && skip_top_level.iter().any(|name| *name == entry.name) {
                continue;
            }
            let child_from = format!("{from_rel}/{}", entry.name);
            let child_to = format!("{to_rel}/{}", entry.name);
            match entry.kind {
                FileKind::Dir => {
                    self.ensure_dir_all_strict(&child_to, entry.mode & 0o777)?;
                    self.copy_tree_contents_strict(
                        &child_from,
                        &child_to,
                        from_root_comps,
                        reject_symlinks,
                        skip_top_level,
                        false,
                    )?;
                }
                FileKind::File => self.copy_file_strict(&child_from, &child_to)?,
                FileKind::Symlink => {
                    if reject_symlinks {
                        return Err(fs_escape_error(
                            &child_from,
                            "symlink is not allowed in this copy",
                        ));
                    }
                    let target = self.read_symlink_strict(&child_from)?;
                    validate_symlink_target(&child_from, &target)?;
                    if !symlink_stays_below(from_root_comps, &child_from, &target) {
                        return Err(fs_escape_error(
                            &child_from,
                            "symlink target escapes the copied tree",
                        ));
                    }
                    self.create_symlink_strict(&child_to, &target)?;
                }
                FileKind::Other => return Err(special_file_error(&child_from)),
            }
        }
        Ok(())
    }

    pub(crate) fn read_symlink_strict(&self, rel: &str) -> Result<Vec<u8>> {
        let comps = validate_rel_path(rel)?;
        if comps.is_empty() {
            return Err(fs_escape_error(rel, "symlink path must name an entry"));
        }
        let (parent, leaf) = self.open_parent_strict(&comps)?;
        readlinkat_raw(&parent, &leaf, rel)
    }

    /// Create a confined symlink whose target is a relative path inside the
    /// workspace; the parent chain and leaf are validated without symlink follow.
    pub fn create_symlink_strict(&self, rel: &str, target: &[u8]) -> Result<()> {
        let comps = validate_rel_path(rel)?;
        if comps.is_empty() {
            return Err(fs_escape_error(rel, "symlink must name an entry"));
        }
        validate_symlink_target(rel, target)?;
        let target_c = CString::new(target)
            .map_err(|_| fs_escape_error(rel, "symlink target contains NUL"))?;
        let (parent, leaf) = self.open_parent_strict(&comps)?;
        if stat_opt(&parent, &leaf)?.is_some() {
            return Err(fs_atomic_error(
                "POLYORCH_TASK_LINK_FAILED",
                format!("symlink destination {rel:?} already exists"),
                rel,
                None,
            ));
        }
        symlinkat(&target_c, &parent, &leaf, rel)
    }

    pub fn remove_strict(&self, rel: &str) -> Result<()> {
        let comps = validate_rel_path(rel)?;
        if comps.is_empty() {
            return Err(fs_escape_error(rel, "cannot remove workspace root"));
        }
        let (parent, leaf) = self.open_parent_strict(&comps)?;
        let st = self.stat_parent_leaf(&parent, &leaf, rel)?;
        if file_kind(st.st_mode & libc::S_IFMT) == FileKind::Symlink {
            return Err(fs_escape_error(rel, "refusing to remove a symlink"));
        }
        let flags = if file_kind(st.st_mode & libc::S_IFMT) == FileKind::Dir {
            libc::AT_REMOVEDIR
        } else {
            0
        };
        let rc = unsafe { libc::unlinkat(parent.as_raw_fd(), leaf.as_ptr(), flags) };
        if rc != 0 {
            return Err(map_fs_error(rel, std::io::Error::last_os_error()));
        }
        Ok(())
    }

    pub fn remove_dir_all_strict(&self, rel: &str) -> Result<()> {
        let comps = validate_rel_path(rel)?;
        if comps.is_empty() {
            return Err(fs_escape_error(rel, "cannot remove workspace root"));
        }
        let (parent, leaf) = self.open_parent_strict(&comps)?;
        let st = self.stat_parent_leaf(&parent, &leaf, rel)?;
        if file_kind(st.st_mode & libc::S_IFMT) == FileKind::Symlink {
            return Err(fs_escape_error(rel, "refusing to remove a symlink"));
        }
        remove_tree_at(&parent, &leaf, rel)
    }

    fn stat_parent_leaf(&self, parent: &OwnedFd, leaf: &CStr, display: &str) -> Result<libc::stat> {
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        let rc = unsafe {
            libc::fstatat(
                parent.as_raw_fd(),
                leaf.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if rc != 0 {
            return Err(map_fs_error(display, std::io::Error::last_os_error()));
        }
        Ok(st)
    }

    fn stat_path(&self, rel: &str) -> Result<libc::stat> {
        let comps = validate_rel_path(rel)?;
        if comps.is_empty() {
            let mut st: libc::stat = unsafe { std::mem::zeroed() };
            let rc = unsafe { libc::fstat(self.fd.as_raw_fd(), &mut st) };
            if rc != 0 {
                return Err(map_fs_error(".", std::io::Error::last_os_error()));
            }
            return Ok(st);
        }
        let (parent, leaf) = self.open_parent(&comps)?;
        self.stat_parent_leaf(&parent, &leaf, rel)
    }

    pub fn stat(&self, rel: &str) -> Result<StatInfo> {
        Ok(stat_info(&self.stat_path(rel)?))
    }

    pub fn exists(&self, rel: &str) -> bool {
        self.stat(rel).is_ok()
    }

    pub fn read_file(&self, rel: &str) -> Result<Vec<u8>> {
        let comps = validate_rel_path(rel)?;
        if comps.is_empty() {
            return Err(fs_escape_error(
                rel,
                "cannot read the workspace root as a file",
            ));
        }
        let rel_norm = comps.join("/");
        let raw = match openat2_beneath(
            self.fd.as_raw_fd(),
            &rel_norm,
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0,
        ) {
            Ok(fd) => fd,
            Err(err) if is_openat2_unsupported(&err) => {
                let (parent, leaf) = self.open_parent(&comps)?;
                let raw = unsafe {
                    libc::openat(
                        parent.as_raw_fd(),
                        leaf.as_ptr(),
                        libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                    )
                };
                if raw < 0 {
                    return Err(map_fs_error(&rel_norm, std::io::Error::last_os_error()));
                }
                unsafe { OwnedFd::from_raw_fd(raw) }
            }
            Err(err) => return Err(map_escape_or_io(&rel_norm, err)),
        };
        let mut file = File::from(raw);
        let meta = file
            .metadata()
            .map_err(|err| PolyError::io(format!("stat {rel}"), &err))?;
        if !meta.is_file() {
            return Err(special_file_error(rel));
        }
        let mut data = Vec::new();
        file.read_to_end(&mut data)
            .map_err(|err| PolyError::io(format!("read {rel}"), &err))?;
        Ok(data)
    }

    /// Atomically write a file with 0644 permissions (temp + rename).
    pub fn write_file(&self, rel: &str, data: &[u8]) -> Result<()> {
        self.write_file_with_mode(rel, data, 0o644, true)
    }

    pub fn write_file_with_mode(
        &self,
        rel: &str,
        data: &[u8],
        mode: u32,
        replace: bool,
    ) -> Result<()> {
        let comps = validate_rel_path(rel)?;
        if comps.is_empty() {
            return Err(fs_escape_error(
                rel,
                "cannot write the workspace root as a file",
            ));
        }
        let (parent, leaf) = self.open_parent(&comps)?;
        let temp = create_temp_name("write");
        let temp_fd = openat_create(
            &parent,
            &temp,
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
            0o600,
        )?;
        let result = (|| -> Result<()> {
            let mut file = File::from(temp_fd);
            file.write_all(data)
                .map_err(|err| PolyError::io(format!("write {rel}"), &err))?;
            file.sync_all()
                .map_err(|err| PolyError::io(format!("sync {rel}"), &err))?;
            let clean_mode = (mode & 0o777) | 0o600;
            fchmod(file.as_raw_fd(), clean_mode)?;
            drop(file);
            finalize_replace(
                &parent,
                &temp,
                &leaf,
                replace,
                false,
                "POLYORCH_TASK_FS_ATOMIC_REPLACE_UNSUPPORTED",
                rel,
            )?;
            Ok(())
        })();
        if result.is_err() {
            let _ = unlinkat_file(&parent, &temp);
        }
        result
    }

    pub fn mkdir(&self, rel: &str, recursive: bool) -> Result<()> {
        let comps = validate_rel_path(rel)?;
        if comps.is_empty() {
            return Ok(());
        }
        if recursive {
            let mut current = dup_fd(self.fd.as_raw_fd())?;
            for comp in &comps {
                let c_comp = cstring(comp)?;
                let rc = unsafe { libc::mkdirat(current.as_raw_fd(), c_comp.as_ptr(), 0o755) };
                if rc != 0 {
                    let err = std::io::Error::last_os_error();
                    if err.raw_os_error() != Some(libc::EEXIST) {
                        return Err(map_fs_error(rel, err));
                    }
                }
                let raw = unsafe {
                    libc::openat(
                        current.as_raw_fd(),
                        c_comp.as_ptr(),
                        libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                    )
                };
                if raw < 0 {
                    return Err(map_fs_error(rel, std::io::Error::last_os_error()));
                }
                current = unsafe { OwnedFd::from_raw_fd(raw) };
            }
            return Ok(());
        }
        let (parent, leaf) = self.open_parent(&comps)?;
        let rc = unsafe { libc::mkdirat(parent.as_raw_fd(), leaf.as_ptr(), 0o755) };
        if rc != 0 {
            return Err(map_fs_error(rel, std::io::Error::last_os_error()));
        }
        Ok(())
    }

    pub fn read_dir(&self, rel: &str) -> Result<Vec<DirEntryInfo>> {
        let dir = self.open_dir_beneath(rel)?;
        let names = list_dir_names(&dir, rel)?;
        let mut result = Vec::with_capacity(names.len());
        for name in names {
            let c_name = cstring(&name)?;
            let st = self.stat_parent_leaf(&dir, &c_name, &format!("{rel}/{name}"))?;
            result.push(DirEntryInfo {
                name,
                stat: stat_info(&st),
            });
        }
        result.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(result)
    }

    pub fn remove(&self, rel: &str) -> Result<()> {
        let comps = validate_rel_path(rel)?;
        if comps.is_empty() {
            return Err(fs_escape_error(rel, "cannot remove workspace root"));
        }
        let (parent, leaf) = self.open_parent(&comps)?;
        let st = self.stat_parent_leaf(&parent, &leaf, rel)?;
        let flags = if file_kind(st.st_mode & libc::S_IFMT) == FileKind::Dir {
            libc::AT_REMOVEDIR
        } else {
            0
        };
        let rc = unsafe { libc::unlinkat(parent.as_raw_fd(), leaf.as_ptr(), flags) };
        if rc != 0 {
            return Err(map_fs_error(rel, std::io::Error::last_os_error()));
        }
        Ok(())
    }

    pub fn remove_dir_all(&self, rel: &str) -> Result<()> {
        let comps = validate_rel_path(rel)?;
        if comps.is_empty() {
            return Err(fs_escape_error(rel, "cannot remove workspace root"));
        }
        let (parent, leaf) = self.open_parent(&comps)?;
        remove_tree_at(&parent, &leaf, rel)
    }

    pub fn rename(&self, from: &str, to: &str, replace: bool) -> Result<()> {
        let from_comps = validate_rel_path(from)?;
        let to_comps = validate_rel_path(to)?;
        if from_comps.is_empty() || to_comps.is_empty() {
            return Err(fs_escape_error(
                if from_comps.is_empty() { from } else { to },
                "rename requires entry paths below the workspace root",
            ));
        }
        let (from_parent, from_leaf) = self.open_parent_strict(&from_comps)?;
        let (to_parent, to_leaf) = self.open_parent_strict(&to_comps)?;
        if !replace {
            if let Ok(st) = self.stat_parent_leaf(&to_parent, &to_leaf, to) {
                return Err(fs_atomic_error(
                    "POLYORCH_TASK_FS_ATOMIC_REPLACE_UNSUPPORTED",
                    format!("rename destination {to:?} already exists"),
                    to,
                    Some(st.st_mode),
                ));
            }
        } else if let Ok(st) = self.stat_parent_leaf(&to_parent, &to_leaf, to) {
            if file_kind(st.st_mode & libc::S_IFMT) == FileKind::Dir {
                let dest_dir = openat_dir(&to_parent, &to_leaf, to)?;
                if !dir_is_empty(&dest_dir)? {
                    return Err(non_empty_dir_error(to));
                }
            }
        }
        let rc = {
            #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
            {
                let flags = if replace { 0 } else { libc::RENAME_NOREPLACE };
                let rc = unsafe {
                    libc::syscall(
                        libc::SYS_renameat2,
                        from_parent.as_raw_fd(),
                        from_leaf.as_ptr(),
                        to_parent.as_raw_fd(),
                        to_leaf.as_ptr(),
                        flags,
                    )
                };
                if rc == 0 {
                    0
                } else {
                    let err = std::io::Error::last_os_error();
                    if err.raw_os_error() == Some(libc::ENOSYS)
                        || err.raw_os_error() == Some(libc::EINVAL)
                    {
                        unsafe {
                            libc::renameat(
                                from_parent.as_raw_fd(),
                                from_leaf.as_ptr(),
                                to_parent.as_raw_fd(),
                                to_leaf.as_ptr(),
                            )
                        }
                    } else if err.raw_os_error() == Some(libc::ENOTEMPTY) {
                        return Err(non_empty_dir_error(to));
                    } else if err.raw_os_error() == Some(libc::EEXIST) {
                        return Err(fs_atomic_error(
                            "POLYORCH_TASK_FS_ATOMIC_REPLACE_UNSUPPORTED",
                            format!("rename destination {to:?} already exists"),
                            to,
                            None,
                        ));
                    } else {
                        return Err(map_fs_error(to, err));
                    }
                }
            }
            #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
            {
                let rc = unsafe {
                    libc::renameat(
                        from_parent.as_raw_fd(),
                        from_leaf.as_ptr(),
                        to_parent.as_raw_fd(),
                        to_leaf.as_ptr(),
                    )
                };
                if rc != 0 {
                    let err = std::io::Error::last_os_error();
                    if err.raw_os_error() == Some(libc::ENOTEMPTY) {
                        return Err(non_empty_dir_error(to));
                    }
                    return Err(map_fs_error(to, err));
                }
                rc
            }
        };
        let _ = rc;
        Ok(())
    }

    /// Built-in `fs.copy`.
    pub fn copy(&self, options: &CopyOptions) -> Result<()> {
        if options.from.is_empty() {
            return Err(copy_error("copy requires at least one source", &options.to));
        }
        let to_comps = validate_rel_path(&options.to)?;
        if to_comps.is_empty() {
            return Err(fs_escape_error(
                &options.to,
                "copy destination must name an entry",
            ));
        }
        for pattern in &options.exclude {
            validate_glob(pattern)?;
        }
        let mut sources: Vec<String> = Vec::new();
        for from in &options.from {
            let comps = validate_rel_path(from)?;
            if comps.is_empty() {
                return Err(fs_escape_error(from, "copy source must be a relative path"));
            }
            let normalized = comps.join("/");
            if from.contains(['*', '?', '[']) {
                let matches = expand_glob(&self.root_path, &normalized)?;
                sources.extend(matches);
            } else {
                sources.push(normalized);
            }
        }
        if sources.is_empty() {
            return Err(copy_error("copy source glob matched nothing", &options.to));
        }
        let multi = sources.len() > 1;
        let single_is_dir = !multi && self.stat(&sources[0])?.is_dir();
        let stage_dir = multi || single_is_dir;
        let (to_parent, to_leaf) = self.open_parent(&to_comps)?;
        let temp = create_temp_name("copy");
        if stage_dir {
            mkdirat(&to_parent, &temp, 0o700)?;
            let result = (|| -> Result<()> {
                let dest_dir = openat_dir(&to_parent, &temp, &options.to)?;
                if multi {
                    for source in &sources {
                        let source_comps = validate_rel_path(source)?;
                        let base = cstring(source_comps.last().unwrap())?;
                        self.copy_node_to(source, &dest_dir, &base, source, &options.exclude)?;
                    }
                } else {
                    let source = &sources[0];
                    let src_dir = self.open_dir_beneath(source)?;
                    self.copy_dir_contents(&src_dir, &dest_dir, source, "", &options.exclude)?;
                    let st = self.stat(source)?;
                    fchmod(dest_dir.as_raw_fd(), dir_clean_mode(st.mode))?;
                }
                Ok(())
            })();
            if let Err(err) = result {
                let _ = remove_tree_at(&to_parent, &temp, &options.to);
                return Err(err);
            }
            let finalized = finalize_replace(
                &to_parent,
                &temp,
                &to_leaf,
                options.replace,
                true,
                "POLYORCH_TASK_COPY_FAILED",
                &options.to,
            );
            if finalized.is_err() {
                let _ = remove_tree_at(&to_parent, &temp, &options.to);
            }
            return finalized;
        }
        let source = &sources[0];
        if let Err(err) = self.copy_node_to(source, &to_parent, &temp, source, &options.exclude) {
            let _ = unlinkat_file(&to_parent, &temp);
            return Err(err);
        }
        let finalized = finalize_replace(
            &to_parent,
            &temp,
            &to_leaf,
            options.replace,
            false,
            "POLYORCH_TASK_COPY_FAILED",
            &options.to,
        );
        if finalized.is_err() {
            let _ = unlinkat_file(&to_parent, &temp);
        }
        finalized
    }

    fn copy_node_to(
        &self,
        source: &str,
        dest_parent: &OwnedFd,
        dest_name: &CString,
        source_ws_rel: &str,
        exclude: &[String],
    ) -> Result<()> {
        let st = self.stat(source)?;
        match st.kind {
            FileKind::Dir => {
                mkdirat(dest_parent, dest_name, 0o700)?;
                let src_dir = self.open_dir_beneath(source)?;
                let dest_dir = openat_dir(dest_parent, dest_name, source)?;
                let result =
                    self.copy_dir_contents(&src_dir, &dest_dir, source_ws_rel, "", exclude);
                if result.is_ok() {
                    let clean = dir_clean_mode(st.mode);
                    fchmod(dest_dir.as_raw_fd(), clean)?;
                }
                result
            }
            FileKind::File => {
                let src_fd = self.open_read_file_nofollow(source)?;
                copy_file_fd(&src_fd, dest_parent, dest_name, source)
            }
            FileKind::Symlink => {
                let comps = validate_rel_path(source)?;
                let (parent, leaf) = self.open_parent(&comps)?;
                let target = readlinkat_raw(&parent, &leaf, source)?;
                validate_symlink_target(source, &target)?;
                let target_c = CString::new(target)
                    .map_err(|_| fs_escape_error(source, "symlink target contains NUL"))?;
                symlinkat(&target_c, dest_parent, dest_name, source)
            }
            FileKind::Other => Err(special_file_error(source)),
        }
    }

    fn copy_dir_contents(
        &self,
        src_dir: &OwnedFd,
        dest_dir: &OwnedFd,
        src_ws_rel: &str,
        rel_inside: &str,
        exclude: &[String],
    ) -> Result<()> {
        let names = list_dir_names(src_dir, src_ws_rel)?;
        for name in names {
            let child_inside = if rel_inside.is_empty() {
                name.clone()
            } else {
                format!("{rel_inside}/{name}")
            };
            let child_ws = if src_ws_rel.is_empty() || src_ws_rel == "." {
                child_inside.clone()
            } else {
                format!("{src_ws_rel}/{child_inside}")
            };
            if !exclude.is_empty()
                && (glob_match_any(exclude, &child_inside)? || glob_match_any(exclude, &child_ws)?)
            {
                continue;
            }
            let c_name = cstring(&name)?;
            let st = self.stat_parent_leaf(src_dir, &c_name, &child_ws)?;
            let info = stat_info(&st);
            match info.kind {
                FileKind::Dir => {
                    mkdirat(dest_dir, &c_name, 0o700)?;
                    let raw_src = unsafe {
                        libc::openat(
                            src_dir.as_raw_fd(),
                            c_name.as_ptr(),
                            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                        )
                    };
                    if raw_src < 0 {
                        return Err(map_fs_error(&child_ws, std::io::Error::last_os_error()));
                    }
                    let src_child = unsafe { OwnedFd::from_raw_fd(raw_src) };
                    let dest_child = openat_dir(dest_dir, &c_name, &child_ws)?;
                    self.copy_dir_contents(
                        &src_child,
                        &dest_child,
                        src_ws_rel,
                        &child_inside,
                        exclude,
                    )?;
                    fchmod(dest_child.as_raw_fd(), dir_clean_mode(info.mode))?;
                }
                FileKind::File => {
                    let raw_src = unsafe {
                        libc::openat(
                            src_dir.as_raw_fd(),
                            c_name.as_ptr(),
                            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                        )
                    };
                    if raw_src < 0 {
                        return Err(map_fs_error(&child_ws, std::io::Error::last_os_error()));
                    }
                    let src_fd = unsafe { OwnedFd::from_raw_fd(raw_src) };
                    copy_file_fd(&src_fd, dest_dir, &c_name, &child_ws)?;
                }
                FileKind::Symlink => {
                    let target = readlinkat_raw(src_dir, &c_name, &child_ws)?;
                    validate_symlink_target(&child_ws, &target)?;
                    let target_c = CString::new(target)
                        .map_err(|_| fs_escape_error(&child_ws, "symlink target contains NUL"))?;
                    symlinkat(&target_c, dest_dir, &c_name, &child_ws)?;
                }
                FileKind::Other => return Err(special_file_error(&child_ws)),
            }
        }
        Ok(())
    }

    fn open_read_file_nofollow(&self, rel: &str) -> Result<OwnedFd> {
        let comps = validate_rel_path(rel)?;
        let (parent, leaf) = self.open_parent(&comps)?;
        let raw = unsafe {
            libc::openat(
                parent.as_raw_fd(),
                leaf.as_ptr(),
                libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if raw < 0 {
            return Err(map_fs_error(rel, std::io::Error::last_os_error()));
        }
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstat(fd.as_raw_fd(), &mut st) } != 0 {
            return Err(map_fs_error(rel, std::io::Error::last_os_error()));
        }
        if file_kind(st.st_mode & libc::S_IFMT) != FileKind::File {
            return Err(special_file_error(rel));
        }
        Ok(fd)
    }

    /// Built-in `fs.link` (symlink or hardlink, never degrades to copy).
    pub fn link(&self, options: &LinkOptions) -> Result<()> {
        let from_comps = validate_rel_path(&options.from)?;
        let to_comps = validate_rel_path(&options.to)?;
        if from_comps.is_empty() || to_comps.is_empty() {
            return Err(fs_escape_error(
                if from_comps.is_empty() {
                    &options.from
                } else {
                    &options.to
                },
                "link requires entry paths below the workspace root",
            ));
        }
        let from_norm = from_comps.join("/");
        let (to_parent, to_leaf) = self.open_parent(&to_comps)?;
        let temp = create_temp_name("link");
        let result = match options.mode {
            LinkMode::Symlink => {
                let from_st = self.stat(&from_norm)?;
                if from_st.kind == FileKind::Other {
                    return Err(special_file_error(&from_norm));
                }
                let target = relative_link_target(&to_comps, &from_comps)?;
                if target.is_empty() {
                    return Err(link_error(
                        "link source and destination are identical",
                        &options.to,
                    ));
                }
                let target_c = cstring(&target)?;
                symlinkat(&target_c, &to_parent, &temp, &options.to)
            }
            LinkMode::Hardlink => {
                let from_st = self.stat(&from_norm)?;
                if from_st.kind != FileKind::File {
                    return Err(link_error(
                        "hardlink source must be a regular file",
                        &from_norm,
                    ));
                }
                let (from_parent, from_leaf) = self.open_parent(&from_comps)?;
                let temp_c = temp.clone();
                let rc = unsafe {
                    libc::linkat(
                        from_parent.as_raw_fd(),
                        from_leaf.as_ptr(),
                        to_parent.as_raw_fd(),
                        temp_c.as_ptr(),
                        0,
                    )
                };
                if rc != 0 {
                    let err = std::io::Error::last_os_error();
                    if err.raw_os_error() == Some(libc::EXDEV) {
                        return Err(link_error(
                            "hardlink source and destination are on different filesystems",
                            &options.to,
                        ));
                    }
                    return Err(link_error(&format!("hardlink failed: {err}"), &options.to));
                }
                Ok(())
            }
        };
        if let Err(err) = result {
            let _ = unlinkat_file(&to_parent, &temp);
            return Err(err);
        }
        finalize_replace(
            &to_parent,
            &temp,
            &to_leaf,
            options.replace,
            false,
            "POLYORCH_TASK_LINK_FAILED",
            &options.to,
        )
    }
}

/// Validate a workspace-relative path and split it into normalized components.
pub fn validate_rel_path(rel: &str) -> Result<Vec<String>> {
    if rel.contains('\0') {
        return Err(fs_escape_error(rel, "path contains NUL"));
    }
    if rel.starts_with('/') {
        return Err(fs_escape_error(rel, "absolute paths are not allowed"));
    }
    if crate::glob::has_drive_prefix(rel) {
        return Err(fs_escape_error(rel, "drive-prefixed paths are not allowed"));
    }
    let mut comps = Vec::new();
    for part in rel.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(fs_escape_error(rel, "'..' path segments are not allowed"));
        }
        comps.push(part.to_string());
    }
    Ok(comps)
}

fn validate_symlink_target(symlink_ws_rel: &str, target: &[u8]) -> Result<()> {
    if target.is_empty() {
        return Err(fs_escape_error(symlink_ws_rel, "empty symlink target"));
    }
    if target.contains(&0) {
        return Err(fs_escape_error(
            symlink_ws_rel,
            "symlink target contains NUL",
        ));
    }
    let text = std::str::from_utf8(target)
        .map_err(|_| fs_escape_error(symlink_ws_rel, "non-UTF-8 symlink target is not allowed"))?;
    if text.starts_with('/') || crate::glob::has_drive_prefix(text) {
        return Err(fs_escape_error(
            symlink_ws_rel,
            "symlink target escapes the workspace",
        ));
    }
    let mut base: Vec<&str> = symlink_ws_rel
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    if !base.is_empty() {
        base.pop(); // symlink's parent directory
    }
    for part in text.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if base.pop().is_none() {
                    return Err(fs_escape_error(
                        symlink_ws_rel,
                        "symlink target escapes the workspace",
                    ));
                }
            }
            other => base.push(other),
        }
    }
    Ok(())
}

fn symlink_stays_below(root_comps: &[String], symlink_rel: &str, target: &[u8]) -> bool {
    let Ok(target) = std::str::from_utf8(target) else {
        return false;
    };
    let mut base: Vec<&str> = symlink_rel
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    if base.pop().is_none() {
        return false;
    }
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if base.pop().is_none() {
                    return false;
                }
            }
            other => base.push(other),
        }
    }
    base.len() >= root_comps.len()
        && base
            .iter()
            .zip(root_comps.iter())
            .all(|(a, b)| *a == b.as_str())
}

fn relative_link_target(to_comps: &[String], from_comps: &[String]) -> Result<String> {
    let to_parent = &to_comps[..to_comps.len().saturating_sub(1)];
    let mut common = 0;
    while common < to_parent.len()
        && common < from_comps.len()
        && to_parent[common] == from_comps[common]
    {
        common += 1;
    }
    let mut parts: Vec<String> = Vec::new();
    for _ in common..to_parent.len() {
        parts.push("..".into());
    }
    parts.extend(from_comps[common..].iter().cloned());
    Ok(parts.join("/"))
}

fn copy_file_fd(
    src_fd: &OwnedFd,
    dest_parent: &OwnedFd,
    dest_name: &CString,
    display: &str,
) -> Result<()> {
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(src_fd.as_raw_fd(), &mut st) } != 0 {
        return Err(map_fs_error(display, std::io::Error::last_os_error()));
    }
    if file_kind(st.st_mode & libc::S_IFMT) != FileKind::File {
        return Err(special_file_error(display));
    }
    if st.st_nlink > 1 {
        return Err(PolyError::validation(
            Diagnostic::error(
                "POLYORCH_TASK_FS_MULTI_LINK",
                format!("multi-link source file is not allowed: {display}"),
            )
            .with_detail(serde_json::json!({ "path": display, "nlink": st.st_nlink })),
        ));
    }
    let dest_fd = openat_create(
        dest_parent,
        dest_name,
        libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
        0o600,
    )?;
    let mut dest = File::from(dest_fd);
    let mut src = File::from(dup_fd(src_fd.as_raw_fd())?);
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = src
            .read(&mut buf)
            .map_err(|err| PolyError::io(format!("copy read {display}"), &err))?;
        if n == 0 {
            break;
        }
        dest.write_all(&buf[..n])
            .map_err(|err| PolyError::io(format!("copy write {display}"), &err))?;
    }
    let clean_mode = file_clean_mode(st.st_mode);
    fchmod(dest.as_raw_fd(), clean_mode)?;
    dest.flush()
        .map_err(|err| PolyError::io(format!("copy flush {display}"), &err))?;
    Ok(())
}

fn file_clean_mode(mode: u32) -> u32 {
    ((mode & 0o777) & !0o7000) | 0o600
}

fn dir_clean_mode(mode: u32) -> u32 {
    ((mode & 0o777) & !0o7000) | 0o700
}

fn finalize_replace(
    parent: &OwnedFd,
    temp: &CStr,
    dest: &CStr,
    replace: bool,
    temp_is_dir: bool,
    exists_code: &str,
    display: &str,
) -> Result<()> {
    match stat_opt(parent, dest) {
        Ok(Some(st)) => {
            if !replace {
                return Err(fs_atomic_error(
                    exists_code,
                    format!("destination {display:?} already exists; set replace=true"),
                    display,
                    Some(st.st_mode),
                ));
            }
            let mode_bits = st.st_mode & libc::S_IFMT;
            let kind = file_kind(mode_bits);
            match kind {
                FileKind::Dir => {
                    let dir = openat_dir(parent, dest, display)?;
                    if !dir_is_empty(&dir)? {
                        return Err(non_empty_dir_error(display));
                    }
                    if !temp_is_dir {
                        return Err(fs_atomic_error(
                            "POLYORCH_TASK_FS_ATOMIC_REPLACE_UNSUPPORTED",
                            format!("cannot atomically replace directory {display:?} with a file"),
                            display,
                            Some(st.st_mode),
                        ));
                    }
                }
                FileKind::File | FileKind::Symlink => {
                    if temp_is_dir {
                        return Err(fs_atomic_error(
                            "POLYORCH_TASK_FS_ATOMIC_REPLACE_UNSUPPORTED",
                            format!("cannot atomically replace {display:?} with a directory"),
                            display,
                            Some(st.st_mode),
                        ));
                    }
                }
                FileKind::Other => {
                    return Err(fs_atomic_error(
                        "POLYORCH_TASK_FS_ATOMIC_REPLACE_UNSUPPORTED",
                        format!("cannot replace special file {display:?}"),
                        display,
                        Some(st.st_mode),
                    ));
                }
            }
        }
        Ok(None) => {}
        Err(err) => return Err(err),
    }
    let rc = unsafe {
        libc::renameat(
            parent.as_raw_fd(),
            temp.as_ptr(),
            parent.as_raw_fd(),
            dest.as_ptr(),
        )
    };
    if rc != 0 {
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() == Some(libc::ENOTEMPTY) {
            return Err(non_empty_dir_error(display));
        }
        if err.raw_os_error() == Some(libc::EISDIR) || err.raw_os_error() == Some(libc::ENOTDIR) {
            return Err(fs_atomic_error(
                "POLYORCH_TASK_FS_ATOMIC_REPLACE_UNSUPPORTED",
                format!("atomic replace type mismatch for {display:?}"),
                display,
                None,
            ));
        }
        return Err(map_fs_error(display, err));
    }
    Ok(())
}

fn stat_opt(parent: &OwnedFd, leaf: &CStr) -> Result<Option<libc::stat>> {
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    let rc = unsafe {
        libc::fstatat(
            parent.as_raw_fd(),
            leaf.as_ptr(),
            &mut st,
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if rc == 0 {
        Ok(Some(st))
    } else {
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() == Some(libc::ENOENT) {
            Ok(None)
        } else {
            Err(map_fs_error(&leaf.to_string_lossy(), err))
        }
    }
}

fn dir_is_empty(dir: &OwnedFd) -> Result<bool> {
    let names = list_dir_names(dir, ".")?;
    Ok(names.is_empty())
}

fn list_dir_names(dir: &OwnedFd, display: &str) -> Result<Vec<String>> {
    let dup = dup_fd(dir.as_raw_fd())?;
    let dirp = unsafe { libc::fdopendir(dup.as_raw_fd()) };
    if dirp.is_null() {
        return Err(map_fs_error(display, std::io::Error::last_os_error()));
    }
    let _guard = DirGuard(dirp);
    // `dup` is owned by DIR* now.
    std::mem::forget(dup);
    let mut names = Vec::new();
    loop {
        let entry = unsafe { libc::readdir(dirp) };
        if entry.is_null() {
            break;
        }
        let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) };
        let name_bytes = name.to_bytes();
        if name_bytes == b"." || name_bytes == b".." {
            continue;
        }
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        names.push(name);
    }
    names.sort();
    Ok(names)
}

struct DirGuard(*mut libc::DIR);
impl Drop for DirGuard {
    fn drop(&mut self) {
        unsafe {
            libc::closedir(self.0);
        }
    }
}

fn remove_tree_at(parent: &OwnedFd, leaf: &CStr, display: &str) -> Result<()> {
    let st = stat_parent_leaf_raw(parent, leaf, display)?;
    let kind = file_kind(st.st_mode & libc::S_IFMT);
    if kind != FileKind::Dir {
        unlinkat_file(parent, leaf)?;
        return Ok(());
    }
    let dir = openat_dir(parent, leaf, display)?;
    let names = list_dir_names(&dir, display)?;
    for name in names {
        let c_name = cstring(&name)?;
        remove_tree_at(&dir, &c_name, &format!("{display}/{name}"))?;
    }
    drop(dir);
    let rc = unsafe { libc::unlinkat(parent.as_raw_fd(), leaf.as_ptr(), libc::AT_REMOVEDIR) };
    if rc != 0 {
        return Err(map_fs_error(display, std::io::Error::last_os_error()));
    }
    Ok(())
}

fn stat_parent_leaf_raw(parent: &OwnedFd, leaf: &CStr, display: &str) -> Result<libc::stat> {
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    let rc = unsafe {
        libc::fstatat(
            parent.as_raw_fd(),
            leaf.as_ptr(),
            &mut st,
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if rc != 0 {
        return Err(map_fs_error(display, std::io::Error::last_os_error()));
    }
    Ok(st)
}

fn openat_dir(parent: &OwnedFd, name: &CStr, display: &str) -> Result<OwnedFd> {
    let raw = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if raw < 0 {
        return Err(map_fs_error(display, std::io::Error::last_os_error()));
    }
    Ok(unsafe { OwnedFd::from_raw_fd(raw) })
}

fn openat_create(parent: &OwnedFd, name: &CStr, flags: libc::c_int, mode: u32) -> Result<OwnedFd> {
    let raw = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            mode as libc::c_uint,
        )
    };
    if raw < 0 {
        return Err(map_fs_error(
            &name.to_string_lossy(),
            std::io::Error::last_os_error(),
        ));
    }
    Ok(unsafe { OwnedFd::from_raw_fd(raw) })
}

fn unlinkat_file(parent: &OwnedFd, name: &CStr) -> Result<()> {
    let rc = unsafe { libc::unlinkat(parent.as_raw_fd(), name.as_ptr(), 0) };
    if rc != 0 {
        return Err(map_fs_error(
            &name.to_string_lossy(),
            std::io::Error::last_os_error(),
        ));
    }
    Ok(())
}

fn mkdirat(parent: &OwnedFd, name: &CStr, mode: u32) -> Result<()> {
    let rc = unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), mode as libc::mode_t) };
    if rc != 0 {
        return Err(map_fs_error(
            &name.to_string_lossy(),
            std::io::Error::last_os_error(),
        ));
    }
    Ok(())
}

fn symlinkat(target: &CStr, parent: &OwnedFd, name: &CStr, display: &str) -> Result<()> {
    let rc = unsafe { libc::symlinkat(target.as_ptr(), parent.as_raw_fd(), name.as_ptr()) };
    if rc != 0 {
        return Err(map_fs_error(display, std::io::Error::last_os_error()));
    }
    Ok(())
}

fn readlinkat_raw(parent: &OwnedFd, name: &CStr, display: &str) -> Result<Vec<u8>> {
    let mut size = 256usize;
    loop {
        let mut buf = vec![0u8; size];
        let n = unsafe {
            libc::readlinkat(
                parent.as_raw_fd(),
                name.as_ptr(),
                buf.as_mut_ptr() as *mut libc::c_char,
                buf.len(),
            )
        };
        if n < 0 {
            return Err(map_fs_error(display, std::io::Error::last_os_error()));
        }
        let n = n as usize;
        if n < size {
            buf.truncate(n);
            return Ok(buf);
        }
        size *= 2;
        if size > 1024 * 1024 {
            return Err(map_fs_error(
                display,
                std::io::Error::other("symlink target too long"),
            ));
        }
    }
}

fn fchmod(fd: RawFd, mode: u32) -> Result<()> {
    let rc = unsafe { libc::fchmod(fd, mode as libc::mode_t) };
    if rc != 0 {
        return Err(map_fs_error("<fd>", std::io::Error::last_os_error()));
    }
    Ok(())
}

fn dup_fd(fd: RawFd) -> Result<OwnedFd> {
    let raw = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0) };
    if raw < 0 {
        return Err(PolyError::io(
            "duplicate directory fd",
            &std::io::Error::last_os_error(),
        ));
    }
    Ok(unsafe { OwnedFd::from_raw_fd(raw) })
}

#[repr(C)]
struct OpenHow {
    flags: u64,
    mode: u64,
    resolve: u64,
}

fn escape_name(raw: &[u8]) -> (String, bool) {
    match std::str::from_utf8(raw) {
        Ok(text) => (text.to_string(), true),
        Err(_) => {
            let mut out = String::new();
            for byte in raw {
                out.push_str(&format!("\\x{:02x}", byte));
            }
            (out, false)
        }
    }
}

fn list_dir_names_raw_limited(dir: &OwnedFd, display: &str, limit: usize) -> Result<Vec<Vec<u8>>> {
    let dup = dup_fd(dir.as_raw_fd())?;
    let dirp = unsafe { libc::fdopendir(dup.as_raw_fd()) };
    if dirp.is_null() {
        return Err(map_fs_error(display, std::io::Error::last_os_error()));
    }
    let _guard = DirGuard(dirp);
    std::mem::forget(dup);
    let mut names = Vec::new();
    while names.len() <= limit {
        let entry = unsafe { libc::readdir(dirp) };
        if entry.is_null() {
            break;
        }
        let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) };
        let bytes = name.to_bytes();
        if bytes == b"." || bytes == b".." {
            continue;
        }
        names.push(bytes.to_vec());
    }
    Ok(names)
}

fn openat2_beneath_strict(dirfd: RawFd, rel: &str, flags: libc::c_int) -> std::io::Result<OwnedFd> {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    {
        let c_rel = CString::new(rel).map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "path contains NUL")
        })?;
        let how = OpenHow {
            flags: (flags | libc::O_CLOEXEC) as u64,
            mode: 0,
            resolve: RESOLVE_BENEATH | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_SYMLINKS,
        };
        let raw = unsafe {
            libc::syscall(
                SYS_OPENAT2,
                dirfd,
                c_rel.as_ptr(),
                &how as *const OpenHow,
                std::mem::size_of::<OpenHow>(),
            )
        };
        if raw >= 0 {
            return Ok(unsafe { OwnedFd::from_raw_fd(raw as RawFd) });
        }
        Err(std::io::Error::last_os_error())
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        let _ = (dirfd, rel, flags);
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "openat2 not implemented on this architecture",
        ))
    }
}

fn rename_noreplace_fallback(
    from_parent: &OwnedFd,
    from_leaf: &CStr,
    to_parent: &OwnedFd,
    to_leaf: &CStr,
    from: &str,
    to: &str,
) -> Result<()> {
    let st = stat_parent_leaf_raw(from_parent, from_leaf, from)?;
    if file_kind(st.st_mode & libc::S_IFMT) != FileKind::File {
        return Err(fs_atomic_error(
            "POLYORCH_TASK_FS_ATOMIC_REPLACE_UNSUPPORTED",
            format!(
                "atomic no-replace rename fallback is only supported for files ({from} -> {to})"
            ),
            to,
            None,
        ));
    }
    let rc = unsafe {
        libc::linkat(
            from_parent.as_raw_fd(),
            from_leaf.as_ptr(),
            to_parent.as_raw_fd(),
            to_leaf.as_ptr(),
            0,
        )
    };
    if rc != 0 {
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() == Some(libc::EEXIST) {
            return Err(fs_atomic_error(
                "POLYORCH_TASK_FS_ATOMIC_REPLACE_UNSUPPORTED",
                format!("rename destination {to:?} already exists"),
                to,
                None,
            ));
        }
        return Err(map_fs_error(to, err));
    }
    unlinkat_file(from_parent, from_leaf)?;
    Ok(())
}

fn openat2_beneath(
    dirfd: RawFd,
    rel: &str,
    flags: libc::c_int,
    mode: u32,
) -> std::io::Result<OwnedFd> {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    {
        let c_rel = CString::new(rel).map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "path contains NUL")
        })?;
        let how = OpenHow {
            flags: (flags | libc::O_CLOEXEC) as u64,
            mode: mode as u64,
            resolve: RESOLVE_BENEATH | RESOLVE_NO_MAGICLINKS,
        };
        let raw = unsafe {
            libc::syscall(
                SYS_OPENAT2,
                dirfd,
                c_rel.as_ptr(),
                &how as *const OpenHow,
                std::mem::size_of::<OpenHow>(),
            )
        };
        if raw >= 0 {
            return Ok(unsafe { OwnedFd::from_raw_fd(raw as RawFd) });
        }
        Err(std::io::Error::last_os_error())
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        let _ = (dirfd, rel, flags, mode);
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "openat2 not implemented on this architecture",
        ))
    }
}

fn is_openat2_unsupported(err: &std::io::Error) -> bool {
    matches!(
        err.raw_os_error(),
        Some(libc::ENOSYS) | Some(libc::E2BIG) | Some(libc::EINVAL) | Some(libc::EOPNOTSUPP)
    )
}

fn map_escape_or_io(rel: &str, err: std::io::Error) -> PolyError {
    match err.raw_os_error() {
        Some(libc::EXDEV) | Some(libc::ELOOP) => {
            fs_escape_error(rel, "path escapes or crosses a symlink")
        }
        _ => map_fs_error(rel, err),
    }
}

fn map_fs_error(rel: &str, err: std::io::Error) -> PolyError {
    match err.raw_os_error() {
        Some(libc::EXDEV) | Some(libc::ELOOP) => fs_escape_error(rel, &err.to_string()),
        _ => PolyError::new(
            Diagnostic::error(
                "POLYORCH_INTERNAL_IO_ERROR",
                format!("filesystem operation failed for {rel:?}: {err}"),
            )
            .with_detail(serde_json::json!({ "path": rel })),
            EXIT_FAILURE,
        ),
    }
}

fn cstring(value: &str) -> Result<CString> {
    CString::new(value).map_err(|_| fs_escape_error(value, "path contains NUL"))
}

fn create_temp_name(kind: &str) -> CString {
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    CString::new(format!(".polyorch-{kind}-{}-{counter}", std::process::id())).unwrap()
}

fn file_kind(mode_type: u32) -> FileKind {
    match mode_type {
        libc::S_IFREG => FileKind::File,
        libc::S_IFDIR => FileKind::Dir,
        libc::S_IFLNK => FileKind::Symlink,
        _ => FileKind::Other,
    }
}

fn stat_info(st: &libc::stat) -> StatInfo {
    StatInfo {
        kind: file_kind(st.st_mode & libc::S_IFMT),
        mode: st.st_mode & 0o7777,
        size: st.st_size.max(0) as u64,
        nlink: st.st_nlink,
        dev: st.st_dev,
        ino: st.st_ino,
    }
}

fn fs_escape_error(rel: &str, message: &str) -> PolyError {
    PolyError::validation(
        Diagnostic::error(
            "POLYORCH_TASK_FS_ESCAPE",
            format!("filesystem confinement rejected {rel:?}: {message}"),
        )
        .with_detail(serde_json::json!({ "path": rel })),
    )
}

fn special_file_error(rel: &str) -> PolyError {
    PolyError::validation(
        Diagnostic::error(
            "POLYORCH_TASK_FS_SPECIAL_FILE",
            format!("special file is not allowed: {rel:?}"),
        )
        .with_detail(serde_json::json!({ "path": rel })),
    )
}

fn non_empty_dir_error(rel: &str) -> PolyError {
    PolyError::validation(
        Diagnostic::error(
            "POLYORCH_TASK_FS_NON_EMPTY_DIR",
            format!("atomic replacement of non-empty directory {rel:?} is not allowed"),
        )
        .with_detail(serde_json::json!({ "path": rel })),
    )
}

fn fs_atomic_error(code: &str, message: String, rel: &str, mode: Option<u32>) -> PolyError {
    let mut diag = Diagnostic::error(code, message).with_detail(serde_json::json!({ "path": rel }));
    if let Some(mode) = mode {
        diag.detail = Some(serde_json::json!({ "path": rel, "mode": mode }));
    }
    PolyError::validation(diag)
}

fn copy_error(message: &str, rel: &str) -> PolyError {
    PolyError::validation(
        Diagnostic::error("POLYORCH_TASK_COPY_FAILED", message)
            .with_detail(serde_json::json!({ "path": rel })),
    )
}

fn link_error(message: &str, rel: &str) -> PolyError {
    PolyError::validation(
        Diagnostic::error("POLYORCH_TASK_LINK_FAILED", message)
            .with_detail(serde_json::json!({ "path": rel })),
    )
}

/// Convert a `libc::stat` mode into a platform-neutral permission summary (test helper).
pub fn mode_from_stat(st: &libc::stat) -> u32 {
    st.st_mode & 0o7777
}

// Re-export Path helper for tests/users that need OsStr conversions.
#[allow(dead_code)]
fn _os_bytes(s: &OsStr) -> &[u8] {
    s.as_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_ws(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "polyorch-fs-{name}-{}-{}",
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
    fn rejects_escape_paths_and_prepares_dirs() {
        let dir = temp_ws("escape");
        let root = FsRoot::open(&dir).unwrap();
        assert_eq!(
            root.components("/abs").unwrap_err().code(),
            "POLYORCH_TASK_FS_ESCAPE"
        );
        assert_eq!(
            root.components("../x").unwrap_err().code(),
            "POLYORCH_TASK_FS_ESCAPE"
        );
        assert_eq!(
            root.components("a/../../x").unwrap_err().code(),
            "POLYORCH_TASK_FS_ESCAPE"
        );
        assert!(root.components("./a//b").unwrap() == vec!["a", "b"]);
        root.mkdir("a/b/c", true).unwrap();
        root.write_file("a/b/c/file.txt", b"hello").unwrap();
        assert_eq!(root.read_file("a/b/c/file.txt").unwrap(), b"hello");
        assert_eq!(root.stat("a/b/c/file.txt").unwrap().kind, FileKind::File);
        let entries = root.read_dir("a/b").unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "c");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn symlink_outside_workspace_is_rejected() {
        let dir = temp_ws("symlink");
        let root = FsRoot::open(&dir).unwrap();
        root.mkdir("inside", true).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", dir.join("bad-link")).unwrap();
        // Copying a malicious symlink fails with confinement diagnostic.
        let err = root
            .copy(&CopyOptions::new(["bad-link"], "out"))
            .unwrap_err();
        assert_eq!(err.code(), "POLYORCH_TASK_FS_ESCAPE");
        // Reading through a symlinked directory does not escape.
        std::os::unix::fs::symlink("/etc", dir.join("etc-link")).unwrap();
        let err = root.read_file("etc-link/passwd").unwrap_err();
        assert!(matches!(
            err.code(),
            "POLYORCH_TASK_FS_ESCAPE" | "POLYORCH_INTERNAL_IO_ERROR"
        ));
        // Copying an inside symlink preserves the relative target.
        std::os::unix::fs::symlink("a.txt", dir.join("inside/good-link")).unwrap();
        root.write_file("inside/a.txt", b"a").unwrap();
        root.mkdir("out", true).unwrap();
        root.copy(&CopyOptions::new(["inside/good-link"], "out/link"))
            .unwrap();
        assert_eq!(
            std::fs::read_link(dir.join("out/link")).unwrap(),
            PathBuf::from("a.txt")
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn copy_preserves_exec_strips_setuid_excludes_and_no_merge() {
        let dir = temp_ws("copy");
        let root = FsRoot::open(&dir).unwrap();
        root.mkdir("src/sub", true).unwrap();
        root.write_file("src/a.map", b"map").unwrap();
        root.write_file("src/run.sh", b"#!/bin/sh\n").unwrap();
        root.write_file("src/sub/b.txt", b"b").unwrap();
        let script = dir.join("src/run.sh");
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        use std::os::unix::fs::PermissionsExt;
        perms.set_mode(0o4755);
        std::fs::set_permissions(&script, perms).unwrap();
        root.copy(
            &CopyOptions::new(["src"], "dist")
                .exclude(["**/*.map"])
                .replace(true),
        )
        .unwrap();
        assert!(!dir.join("dist/a.map").exists());
        assert!(dir.join("dist/sub/b.txt").exists());
        let mode = std::fs::metadata(dir.join("dist/run.sh"))
            .unwrap()
            .permissions()
            .mode()
            & 0o7777;
        assert_eq!(mode & 0o111, 0o111);
        assert_eq!(mode & 0o7000, 0);

        // Non-empty destination directory fails and is not merged or clobbered.
        let err = root
            .copy(&CopyOptions::new(["src"], "dist").replace(true))
            .unwrap_err();
        assert_eq!(err.code(), "POLYORCH_TASK_FS_NON_EMPTY_DIR");

        // Empty destination directory with a directory source is atomically replaced.
        root.mkdir("empty-out", true).unwrap();
        root.copy(&CopyOptions::new(["src"], "empty-out").replace(true))
            .unwrap();
        assert!(dir.join("empty-out/sub/b.txt").exists());
        // Type mismatch cannot be atomically replaced (file over directory).
        root.mkdir("single-out-empty", true).unwrap();
        let err = root
            .copy(&CopyOptions::new(["src/run.sh"], "single-out-empty").replace(true))
            .unwrap_err();
        assert_eq!(err.code(), "POLYORCH_TASK_FS_ATOMIC_REPLACE_UNSUPPORTED");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn copy_rejects_special_and_multi_link_sources() {
        let dir = temp_ws("special");
        let root = FsRoot::open(&dir).unwrap();
        root.write_file("a.txt", b"a").unwrap();
        let fifo = dir.join("pipe");
        let c_path = CString::new(fifo.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
        let err = root
            .copy(&CopyOptions::new(["pipe"], "out-pipe"))
            .unwrap_err();
        assert_eq!(err.code(), "POLYORCH_TASK_FS_SPECIAL_FILE");
        std::fs::hard_link(dir.join("a.txt"), dir.join("b.txt")).unwrap();
        let err = root
            .copy(&CopyOptions::new(["a.txt"], "out-a"))
            .unwrap_err();
        assert_eq!(err.code(), "POLYORCH_TASK_FS_MULTI_LINK");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn link_symlink_hardlink_and_atomic_replace() {
        let dir = temp_ws("link");
        let root = FsRoot::open(&dir).unwrap();
        root.mkdir("build", true).unwrap();
        root.write_file("build/lib.so", b"elf").unwrap();
        root.link(&LinkOptions::new(
            LinkMode::Symlink,
            "build/lib.so",
            "lib.so",
        ))
        .unwrap();
        assert_eq!(
            std::fs::read_link(dir.join("lib.so")).unwrap(),
            PathBuf::from("build/lib.so")
        );
        let err = root
            .link(&LinkOptions::new(
                LinkMode::Symlink,
                "build/lib.so",
                "lib.so",
            ))
            .unwrap_err();
        assert_eq!(err.code(), "POLYORCH_TASK_LINK_FAILED");
        root.link(&LinkOptions::new(LinkMode::Symlink, "build/lib.so", "lib.so").replace(true))
            .unwrap();
        root.link(&LinkOptions::new(
            LinkMode::Hardlink,
            "build/lib.so",
            "hard.so",
        ))
        .unwrap();
        let st = root.stat("hard.so").unwrap();
        assert_eq!(st.kind, FileKind::File);
        assert!(st.nlink >= 2);
        // Hardlink to a symlink is rejected, never copied.
        let err = root
            .link(&LinkOptions::new(LinkMode::Hardlink, "lib.so", "hard2.so"))
            .unwrap_err();
        assert_eq!(err.code(), "POLYORCH_TASK_LINK_FAILED");
        // Symlink source must exist and stay inside workspace.
        let err = root
            .link(&LinkOptions::new(LinkMode::Symlink, "does-not-exist", "x"))
            .unwrap_err();
        assert_eq!(err.code(), "POLYORCH_INTERNAL_IO_ERROR");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn toctou_symlink_parent_swap_is_blocked() {
        let dir = temp_ws("toctou");
        let root = FsRoot::open(&dir).unwrap();
        root.mkdir("safe", true).unwrap();
        std::fs::create_dir_all(dir.join("outside")).unwrap();
        // Replace parent directory with a symlink to outside after root open.
        std::fs::remove_dir(dir.join("safe")).unwrap();
        std::os::unix::fs::symlink(dir.join("outside"), dir.join("safe")).unwrap();
        let err = root.write_file("safe/x", b"x").unwrap_err();
        assert!(matches!(
            err.code(),
            "POLYORCH_TASK_FS_ESCAPE" | "POLYORCH_INTERNAL_IO_ERROR"
        ));
        assert!(!dir.join("outside/x").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn dirfd_fallback_walks_safely() {
        let dir = temp_ws("fallback");
        let root = FsRoot::open(&dir).unwrap();
        root.mkdir("a/b", true).unwrap();
        root.write_file("a/b/file", b"v").unwrap();
        let fd = root.open_dir_fallback(&["a".into(), "b".into()]).unwrap();
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        assert_eq!(unsafe { libc::fstat(fd.as_raw_fd(), &mut st) }, 0);
        assert_eq!(file_kind(st.st_mode & libc::S_IFMT), FileKind::Dir);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn hardlink_cross_device_fails_never_copies() {
        let shm = std::path::Path::new("/dev/shm");
        if !shm.is_dir() {
            return;
        }
        let base = std::env::temp_dir();
        let Ok(base_meta) = std::fs::metadata(&base) else {
            return;
        };
        let Ok(shm_meta) = std::fs::metadata(shm) else {
            return;
        };
        use std::os::unix::fs::MetadataExt;
        if base_meta.dev() == shm_meta.dev() {
            return; // same filesystem on this host; skip gracefully
        }
        let unique = format!(
            "polyorch-xdev-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let src_dir = base.join(&unique);
        let dst_dir = shm.join(&unique);
        let _ = std::fs::remove_dir_all(&src_dir);
        let _ = std::fs::remove_dir_all(&dst_dir);
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::create_dir_all(&dst_dir).unwrap();
        std::fs::write(src_dir.join("file"), b"x").unwrap();
        let root = FsRoot::open("/").unwrap();
        let src_rel = src_dir
            .to_string_lossy()
            .trim_start_matches('/')
            .to_string();
        let dst_rel = dst_dir
            .to_string_lossy()
            .trim_start_matches('/')
            .to_string();
        let from = format!("{src_rel}/file");
        let to = format!("{dst_rel}/linked");
        let err = root
            .link(&LinkOptions::new(LinkMode::Hardlink, from, to))
            .unwrap_err();
        assert_eq!(err.code(), "POLYORCH_TASK_LINK_FAILED");
        assert!(!dst_dir.join("linked").exists());
        std::fs::remove_dir_all(&src_dir).ok();
        std::fs::remove_dir_all(&dst_dir).ok();
    }
    fn set_mode(path: &std::path::Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(path).unwrap().permissions();
        perms.set_mode(mode);
        std::fs::set_permissions(path, perms).unwrap();
    }

    fn file_mode(path: &std::path::Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o7777
    }

    #[test]
    fn path_exists_strict_distinguishes_missing_exists_and_other_errors() {
        let dir = temp_ws("path-exists-strict");
        let root = FsRoot::open(&dir).unwrap();
        root.mkdir_strict("d").unwrap();
        root.create_file_exclusive("d/file", b"x", 0o644).unwrap();
        root.create_file_exclusive("plain", b"x", 0o644).unwrap();
        assert!(!root.path_exists_strict("missing").unwrap());
        assert!(root.path_exists_strict("plain").unwrap());
        assert!(root.path_exists_strict("d").unwrap());
        assert!(root.path_exists_strict("d/file").unwrap());
        let err = root.path_exists_strict("plain/child").unwrap_err();
        assert!(!err.to_string().is_empty());
        assert!(root.path_exists_strict("").is_err());
        assert!(root.path_exists_strict("../escape").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn strict_paths_reject_intermediate_relative_and_absolute_and_leaf_symlinks() {
        let dir = temp_ws("strict-links");
        let root = FsRoot::open(&dir).unwrap();
        root.mkdir_strict("real").unwrap();
        root.create_file_exclusive("real/a.txt", b"inside", 0o644)
            .unwrap();
        std::os::unix::fs::symlink("real", dir.join("rel-link")).unwrap();
        std::os::unix::fs::symlink("/etc", dir.join("abs-link")).unwrap();
        std::os::unix::fs::symlink("real/a.txt", dir.join("leaf-link")).unwrap();
        assert!(root.stat_strict("rel-link/a.txt").is_err());
        assert!(root.stat_strict("abs-link/passwd").is_err());
        assert!(root.read_file_bounded("rel-link/a.txt", 100).is_err());
        assert!(root.read_file_bounded("abs-link/passwd", 100).is_err());
        assert_eq!(
            root.stat_strict("leaf-link").unwrap().kind,
            FileKind::Symlink
        );
        assert!(root.read_file_bounded("leaf-link", 100).is_err());
        assert!(root.open_dir_fallback(&["rel-link".into()]).is_err());
        assert_eq!(
            root.read_file_bounded("real/a.txt", 100).unwrap().bytes,
            b"inside"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn read_file_bounded_returns_prefix_truncated_and_rejects_fifo_other_and_growth() {
        let dir = temp_ws("bounded");
        let root = FsRoot::open(&dir).unwrap();
        root.create_file_exclusive("big.txt", b"abcdef", 0o644)
            .unwrap();
        let got = root.read_file_bounded("big.txt", 3).unwrap();
        assert_eq!(got.bytes, b"abc");
        assert!(got.truncated);
        let exact = root.read_file_bounded("big.txt", 6).unwrap();
        assert_eq!(exact.bytes, b"abcdef");
        assert!(!exact.truncated);
        let fifo = dir.join("pipe");
        let c = CString::new(fifo.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        assert_eq!(
            root.read_file_bounded("pipe", 100).unwrap_err().code(),
            "POLYORCH_TASK_FS_SPECIAL_FILE"
        );
        root.mkdir_strict("d").unwrap();
        assert_eq!(
            root.read_file_bounded("d", 100).unwrap_err().code(),
            "POLYORCH_TASK_FS_SPECIAL_FILE"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn read_dir_strict_stops_at_limit_and_escapes_non_utf8_names_without_collision() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        let dir = temp_ws("strict-dirent");
        let root = FsRoot::open(&dir).unwrap();
        for i in 0..3 {
            root.create_file_exclusive(&format!("f{i}.txt"), b"x", 0o644)
                .unwrap();
        }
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
        let listing = root.read_dir_strict(".", 2).unwrap();
        assert_eq!(listing.entries.len(), 2);
        assert!(listing.truncated);
        let all = root.read_dir_strict(".", 100).unwrap();
        assert!(!all.truncated);
        let non_utf8: Vec<_> = all.entries.iter().filter(|e| !e.name_is_utf8).collect();
        assert_eq!(non_utf8.len(), 2);
        assert_ne!(non_utf8[0].name, non_utf8[1].name);
        assert!(non_utf8.iter().all(|e| e.name.contains("\\x")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn write_file_exact_mode_fchmod_before_sync_and_returns_synced() {
        let dir = temp_ws("fsync-mode");
        let root = FsRoot::open(&dir).unwrap();
        reset_write_test_state();
        let outcome = root.write_file_exact_mode("f", b"data", 0o755).unwrap();
        assert_eq!(outcome, WriteOutcome::Synced);
        assert_eq!(take_file_sync_mode(), Some(0o755));
        assert_eq!(parent_sync_call_count(), 1);
        assert_eq!(file_mode(&dir.join("f")) & 0o7777, 0o755);
        assert_eq!(std::fs::read(dir.join("f")).unwrap(), b"data");

        reset_write_test_state();
        let outcome = root.create_file_exclusive("n", b"x", 0o600).unwrap();
        assert_eq!(outcome, WriteOutcome::Synced);
        assert_eq!(take_file_sync_mode(), Some(0o600));
        assert_eq!(parent_sync_call_count(), 1);
        assert_eq!(file_mode(&dir.join("n")) & 0o7777, 0o600);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn write_file_exact_mode_maps_parent_sync_outcomes_and_records_calls() {
        let dir = temp_ws("fsync-parent");
        let root = FsRoot::open(&dir).unwrap();
        for (errno, expected) in [
            (libc::EINVAL, WriteOutcome::DurabilityUnsupported),
            (libc::ENOTSUP, WriteOutcome::DurabilityUnsupported),
            (libc::EOPNOTSUPP, WriteOutcome::DurabilityUnsupported),
            (libc::EIO, WriteOutcome::DurabilityUnconfirmed),
            (libc::EACCES, WriteOutcome::DurabilityUnconfirmed),
        ] {
            reset_write_test_state();
            set_parent_sync_errno(Some(errno));
            let data = format!("new-{errno}");
            let outcome = root
                .write_file_exact_mode("f", data.as_bytes(), 0o640)
                .unwrap();
            assert_eq!(outcome, expected, "errno {errno}");
            assert_eq!(parent_sync_call_count(), 1, "errno {errno}");
            assert_eq!(std::fs::read(dir.join("f")).unwrap(), data.as_bytes());
            assert_eq!(file_mode(&dir.join("f")) & 0o7777, 0o640);
        }
        reset_write_test_state();
        let outcome = root.write_file_exact_mode("f", b"ok", 0o600).unwrap();
        assert_eq!(outcome, WriteOutcome::Synced);
        assert_eq!(parent_sync_call_count(), 1);
        assert_eq!(std::fs::read(dir.join("f")).unwrap(), b"ok");
        assert_eq!(file_mode(&dir.join("f")) & 0o7777, 0o600);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn create_file_exclusive_maps_outcomes_keeps_unconfirmed_file_and_unlinks_precommit_partial() {
        let dir = temp_ws("create-outcome");
        let root = FsRoot::open(&dir).unwrap();
        for (errno, name, expected) in [
            (None, "synced", WriteOutcome::Synced),
            (
                Some(libc::EINVAL),
                "unsupported",
                WriteOutcome::DurabilityUnsupported,
            ),
            (
                Some(libc::EIO),
                "unconfirmed",
                WriteOutcome::DurabilityUnconfirmed,
            ),
        ] {
            reset_write_test_state();
            set_parent_sync_errno(errno);
            let outcome = root.create_file_exclusive(name, b"content", 0o640).unwrap();
            assert_eq!(outcome, expected, "{name}");
            assert_eq!(parent_sync_call_count(), 1);
            assert_eq!(std::fs::read(dir.join(name)).unwrap(), b"content");
            assert_eq!(file_mode(&dir.join(name)) & 0o7777, 0o640);
        }

        reset_write_test_state();
        set_pre_commit_failure(true);
        assert!(root.create_file_exclusive("partial", b"x", 0o644).is_err());
        assert!(!dir.join("partial").exists());
        assert_eq!(parent_sync_call_count(), 0);

        std::fs::write(dir.join("keep"), b"old").unwrap();
        assert!(root.write_file_exact_mode("keep", b"new", 0o600).is_err());
        assert_eq!(std::fs::read(dir.join("keep")).unwrap(), b"old");
        set_pre_commit_failure(false);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn create_file_exclusive_refuses_existing_atomically() {
        let dir = temp_ws("exclusive");
        let root = FsRoot::open(&dir).unwrap();
        root.create_file_exclusive("a.txt", b"one", 0o644).unwrap();
        assert!(root.create_file_exclusive("a.txt", b"two", 0o644).is_err());
        assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"one");
        assert!(root
            .create_file_exclusive("missing/a.txt", b"x", 0o644)
            .is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn write_file_exact_mode_preserves_0444_0600_0755_and_strips_special_bits() {
        let dir = temp_ws("exact-mode");
        let root = FsRoot::open(&dir).unwrap();
        root.create_file_exclusive("ro.txt", b"old", 0o444).unwrap();
        assert_eq!(file_mode(&dir.join("ro.txt")), 0o444);
        root.write_file_exact_mode("ro.txt", b"new", 0o444).unwrap();
        assert_eq!(std::fs::read(dir.join("ro.txt")).unwrap(), b"new");
        assert_eq!(file_mode(&dir.join("ro.txt")), 0o444);
        root.write_file_exact_mode("run.sh", b"#!/bin/sh", 0o755)
            .unwrap();
        assert_eq!(file_mode(&dir.join("run.sh")), 0o755);
        root.write_file_exact_mode("priv", b"x", 0o600).unwrap();
        assert_eq!(file_mode(&dir.join("priv")), 0o600);
        root.write_file_exact_mode("suid", b"x", 0o4755).unwrap();
        assert_eq!(file_mode(&dir.join("suid")), 0o755);
        set_mode(&dir.join("run.sh"), 0o4644);
        assert_eq!(file_mode(&dir.join("run.sh")) & 0o7000, 0o4000);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rename_noreplace_refuses_existing_files_and_dirs_without_replace_fallback() {
        let dir = temp_ws("rename-noreplace");
        let root = FsRoot::open(&dir).unwrap();
        root.create_file_exclusive("a", b"A", 0o644).unwrap();
        root.create_file_exclusive("b", b"B", 0o644).unwrap();
        assert!(root.rename_noreplace("a", "b").is_err());
        assert_eq!(std::fs::read(dir.join("b")).unwrap(), b"B");
        assert_eq!(std::fs::read(dir.join("a")).unwrap(), b"A");
        root.rename_noreplace("a", "c").unwrap();
        assert!(dir.join("c").exists() && !dir.join("a").exists());
        // fallback file helper preserves no-overwrite
        root.create_file_exclusive("x", b"X", 0o644).unwrap();
        root.create_file_exclusive("y", b"Y", 0o644).unwrap();
        let (xp, xl) = root.open_parent_strict(&["x".into()]).unwrap();
        let (yp, yl) = root.open_parent_strict(&["y".into()]).unwrap();
        assert!(rename_noreplace_fallback(&xp, &xl, &yp, &yl, "x", "y").is_err());
        assert_eq!(std::fs::read(dir.join("y")).unwrap(), b"Y");
        root.rename_noreplace("x", "z").unwrap();
        assert!(dir.join("z").exists());
        // directories cannot use the link/unlink fallback
        root.mkdir_strict("d1").unwrap();
        root.mkdir_strict("d2").unwrap();
        let (p1, l1) = root.open_parent_strict(&["d1".into()]).unwrap();
        let (p2, l2) = root.open_parent_strict(&["d2".into()]).unwrap();
        assert!(rename_noreplace_fallback(&p1, &l1, &p2, &l2, "d1", "d2").is_err());
        assert!(dir.join("d1").is_dir() && dir.join("d2").is_dir());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn mkdir_remove_strict_reject_escape_symlink_ancestors_and_force_fallback() {
        let dir = temp_ws("strict-mutate");
        let root = FsRoot::open(&dir).unwrap();
        root.mkdir_strict("sub").unwrap();
        assert!(root.mkdir_strict("sub").is_err());
        root.create_file_exclusive("sub/f.txt", b"x", 0o644)
            .unwrap();
        root.remove_strict("sub/f.txt").unwrap();
        assert!(!dir.join("sub/f.txt").exists());
        root.remove_strict("sub").unwrap();
        assert!(!dir.join("sub").exists());
        // strict remove refuses non-empty recursive through remove_strict
        root.mkdir_strict("r").unwrap();
        root.create_file_exclusive("r/f", b"x", 0o644).unwrap();
        assert!(root.remove_strict("r").is_err());
        root.remove_dir_all_strict("r").unwrap();
        assert!(!dir.join("r").exists());
        // relative inside symlink parent rejected on all strict mutations
        root.mkdir_strict("real").unwrap();
        std::os::unix::fs::symlink("real", dir.join("link")).unwrap();
        assert!(root.create_file_exclusive("link/x", b"x", 0o644).is_err());
        assert!(root.mkdir_strict("link/d").is_err());
        assert!(root.remove_dir_all_strict("link").is_err());
        // direct fallback helper rejects symlink intermediate
        assert!(root.open_dir_fallback(&["link".into()]).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
