//! Detached device-process spawn helper.
//!
//! Starts a long-lived emulator/simulator process in a new session, with no
//! `PR_SET_PDEATHSIG`, no reaping/termination ownership, stdin null and
//! stdout/stderr redirected to an owner-only append-only raw log file.

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug)]
pub struct DetachedChild {
    pub pid: u32,
    pub raw_log: PathBuf,
}

pub fn open_raw_log(path: &Path) -> io::Result<File> {
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "raw device log must not be a symlink",
            ));
        }
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "raw device log is not a regular file",
        ));
    }
    Ok(file)
}

pub fn spawn_detached(
    program: &Path,
    args: &[String],
    cwd: &Path,
    env: &BTreeMap<String, String>,
    raw_log: &Path,
) -> io::Result<DetachedChild> {
    let log = open_raw_log(raw_log)?;
    let log_err = log.try_clone()?;
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_err));
    unsafe {
        cmd.pre_exec(|| {
            // New session/process group; deliberately do not set PR_SET_PDEATHSIG.
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = cmd.spawn()?;
    let pid = child.id();
    // Intentionally drop the Child without waiting/killing: detached ownership.
    drop(child);
    Ok(DetachedChild {
        pid,
        raw_log: raw_log.to_path_buf(),
    })
}
