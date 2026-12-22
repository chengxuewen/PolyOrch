#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub struct TempDir {
    pub path: PathBuf,
}

impl TempDir {
    pub fn new(tag: &str) -> Self {
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "polyorch-adapters-{tag}-{}-{nanos}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub fn fixture_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/fixtures/workspace-min")
}

pub fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("create destination dir");
    for entry in fs::read_dir(from).expect("read source dir") {
        let entry = entry.expect("dir entry");
        let source_path = entry.path();
        let dest_path = to.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            copy_dir(&source_path, &dest_path);
        } else {
            fs::copy(&source_path, &dest_path).expect("copy file");
        }
    }
}

pub fn copy_fixture_into(workspace: &Path, relative: &str) {
    let source = fixture_root().join(relative);
    let destination = workspace.join(relative);
    if source.is_dir() {
        copy_dir(&source, &destination);
    } else {
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::copy(&source, &destination).expect("copy fixture file");
    }
}

pub fn write_executable(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(path, content).expect("write script");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path).expect("metadata").permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).expect("chmod script");
    }
}

pub fn host_env_context(
    workspace: &Path,
    platform: &str,
    mode: polyorch_adapters::Mode,
) -> polyorch_adapters::RunContext {
    let mut ctx = polyorch_adapters::RunContext::new(workspace, platform, mode);
    for key in ["PATH", "HOME", "CARGO_HOME", "RUSTUP_HOME"] {
        if let Ok(value) = std::env::var(key) {
            ctx.env.insert(key.to_string(), value);
        }
    }
    ctx
}
