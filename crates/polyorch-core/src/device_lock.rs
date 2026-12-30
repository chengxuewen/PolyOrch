//! Host-wide per-device advisory lease using a hashed filename and `flock`.
//!
//! Lock files are intentionally never unlinked (unlink/recreate breaks flock
//! mutual exclusion); OS release on process exit covers crash leftovers.

use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::ffi::CString;
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Debug)]
pub enum DeviceLockError {
    Timeout { identity: String },
    UnsafeDirectory(String),
    UnsafeLockFile(String),
    Io(String),
}

impl std::fmt::Display for DeviceLockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Timeout { identity } => write!(f, "device lease timeout for `{identity}`"),
            Self::UnsafeDirectory(msg) => write!(f, "unsafe device lock directory: {msg}"),
            Self::UnsafeLockFile(msg) => write!(f, "unsafe device lock file: {msg}"),
            Self::Io(msg) => write!(f, "device lock I/O error: {msg}"),
        }
    }
}

impl std::error::Error for DeviceLockError {}

#[derive(Debug)]
pub struct DeviceLease {
    file: File,
    in_process_key: String,
}

impl DeviceLease {
    pub fn identity_hash(&self) -> &str {
        &self.in_process_key
    }
}

impl Drop for DeviceLease {
    fn drop(&mut self) {
        // Never unlink: closing the fd releases the flock.
        let _ = self.file.as_raw_fd();
        if let Some(set) = IN_PROCESS.get() {
            if let Ok(mut guard) = set.lock() {
                guard.remove(&self.in_process_key);
            }
        }
    }
}

static IN_PROCESS: OnceLock<Mutex<BTreeSet<String>>> = OnceLock::new();

fn in_process_set() -> &'static Mutex<BTreeSet<String>> {
    IN_PROCESS.get_or_init(|| Mutex::new(BTreeSet::new()))
}

pub fn canonical_lock_filename(identity: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"polyorch-device:");
    hasher.update(identity.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(69);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out.push_str(".lock");
    out
}

pub fn default_lock_dir() -> Result<PathBuf, DeviceLockError> {
    let euid = unsafe { libc::geteuid() };
    if let Ok(runtime) = std::env::var("XDG_RUNTIME_DIR") {
        if !runtime.is_empty() {
            let path = PathBuf::from(&runtime);
            if validate_dir(&path, euid).is_ok() {
                return Ok(path.join("polyorch-device-locks"));
            }
        }
    }
    Ok(PathBuf::from(format!("/tmp/polyorch-device-locks-{euid}")))
}

fn validate_dir(path: &Path, euid: u32) -> Result<(), DeviceLockError> {
    let meta = std::fs::symlink_metadata(path)
        .map_err(|err| DeviceLockError::Io(format!("stat {}: {err}", path.display())))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(DeviceLockError::UnsafeDirectory(format!(
            "{} is not a real directory",
            path.display()
        )));
    }
    if meta.uid() != euid {
        return Err(DeviceLockError::UnsafeDirectory(format!(
            "{} is owned by uid {}, expected {euid}",
            path.display(),
            meta.uid()
        )));
    }
    if meta.mode() & 0o777 != 0o700 {
        return Err(DeviceLockError::UnsafeDirectory(format!(
            "{} must have mode 0700, got {:04o}",
            path.display(),
            meta.mode() & 0o777
        )));
    }
    Ok(())
}

fn ensure_lock_dir(dir: &Path) -> Result<(), DeviceLockError> {
    let euid = unsafe { libc::geteuid() };
    match std::fs::symlink_metadata(dir) {
        Ok(_) => validate_dir(dir, euid),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            let mut builder = std::fs::DirBuilder::new();
            builder.mode(0o700);
            builder
                .create(dir)
                .map_err(|e| DeviceLockError::Io(format!("create {}: {e}", dir.display())))?;
            validate_dir(dir, euid)
        }
        Err(err) => Err(DeviceLockError::Io(format!(
            "stat {}: {err}",
            dir.display()
        ))),
    }
}

fn open_dir_fd(dir: &Path) -> Result<RawFd, DeviceLockError> {
    let cpath = CString::new(dir.as_os_str().as_bytes())
        .map_err(|_| DeviceLockError::UnsafeDirectory("path contains NUL".into()))?;
    let fd = unsafe {
        libc::open(
            cpath.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
        )
    };
    if fd < 0 {
        return Err(DeviceLockError::Io(format!(
            "open lock dir {}: {}",
            dir.display(),
            io::Error::last_os_error()
        )));
    }
    Ok(fd)
}

fn check_open_file(file: &File, euid: u32) -> Result<(), DeviceLockError> {
    let meta = file
        .metadata()
        .map_err(|err| DeviceLockError::Io(format!("fstat lock file: {err}")))?;
    if !meta.is_file() {
        return Err(DeviceLockError::UnsafeLockFile("not a regular file".into()));
    }
    if meta.uid() != euid {
        return Err(DeviceLockError::UnsafeLockFile(format!(
            "owned by uid {}, expected {euid}",
            meta.uid()
        )));
    }
    if meta.mode() & 0o777 != 0o600 {
        return Err(DeviceLockError::UnsafeLockFile(format!(
            "mode must be 0600, got {:04o}",
            meta.mode() & 0o777
        )));
    }
    if meta.nlink() != 1 {
        return Err(DeviceLockError::UnsafeLockFile(format!(
            "nlink must be 1, got {}",
            meta.nlink()
        )));
    }
    Ok(())
}

fn open_lock_file(dir: &Path, filename: &str) -> Result<File, DeviceLockError> {
    ensure_lock_dir(dir)?;
    let euid = unsafe { libc::geteuid() };
    let dir_fd = open_dir_fd(dir)?;
    let cname = CString::new(filename)
        .map_err(|_| DeviceLockError::UnsafeLockFile("filename contains NUL".into()))?;
    let fd = unsafe {
        libc::openat(
            dir_fd,
            cname.as_ptr(),
            libc::O_RDWR | libc::O_CREAT | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            0o600,
        )
    };
    unsafe { libc::close(dir_fd) };
    if fd < 0 {
        let err = io::Error::last_os_error();
        if err.kind() == io::ErrorKind::Other && err.raw_os_error() == Some(libc::ELOOP) {
            return Err(DeviceLockError::UnsafeLockFile(
                "lock file must not be a symlink".into(),
            ));
        }
        return Err(DeviceLockError::Io(format!("open lock file: {err}")));
    }
    let file = unsafe { File::from_raw_fd(fd) };
    check_open_file(&file, euid)?;
    Ok(file)
}

fn try_flock(file: &File) -> Result<bool, DeviceLockError> {
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 {
        return Ok(true);
    }
    let err = io::Error::last_os_error();
    if err.raw_os_error() == Some(libc::EWOULDBLOCK) || err.raw_os_error() == Some(libc::EAGAIN) {
        Ok(false)
    } else {
        Err(DeviceLockError::Io(format!("flock failed: {err}")))
    }
}

/// Acquire a host-wide exclusive lease for `identity` with a bounded wait.
pub fn acquire_device_lease(
    identity: &str,
    timeout: Duration,
) -> Result<DeviceLease, DeviceLockError> {
    let dir = default_lock_dir()?;
    acquire_device_lease_in(&dir, identity, timeout, || false)
}

pub fn acquire_device_lease_with_cancel(
    identity: &str,
    timeout: Duration,
    cancel: impl Fn() -> bool,
) -> Result<DeviceLease, DeviceLockError> {
    let dir = default_lock_dir()?;
    acquire_device_lease_in(&dir, identity, timeout, cancel)
}

pub fn acquire_device_lease_in(
    dir: &Path,
    identity: &str,
    timeout: Duration,
    cancel: impl Fn() -> bool,
) -> Result<DeviceLease, DeviceLockError> {
    let key = canonical_lock_filename(identity);
    let deadline = Instant::now() + timeout;
    loop {
        if cancel() {
            return Err(DeviceLockError::Timeout {
                identity: identity.to_string(),
            });
        }
        let inserted = {
            let mut guard = in_process_set()
                .lock()
                .map_err(|_| DeviceLockError::Io("in-process lock mutex poisoned".into()))?;
            guard.insert(key.clone())
        };
        if inserted {
            match open_lock_file(dir, &key) {
                Ok(file) => {
                    if try_flock(&file)? {
                        return Ok(DeviceLease {
                            file,
                            in_process_key: key,
                        });
                    }
                }
                Err(err) => {
                    if let Ok(mut guard) = in_process_set().lock() {
                        guard.remove(&key);
                    }
                    return Err(err);
                }
            }
            if let Ok(mut guard) = in_process_set().lock() {
                guard.remove(&key);
            }
        }
        if Instant::now() >= deadline {
            return Err(DeviceLockError::Timeout {
                identity: identity.to_string(),
            });
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
