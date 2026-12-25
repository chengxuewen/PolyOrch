//! Narrow managed tool store: explicit install/list/verify/remove for pixi and uv.
//! Built-in catalog is pinned by official URL + SHA-256; cache is private and locked.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use polyorch_core::archive::{extract_tar_gz, ArchiveLimits};
use polyorch_core::diag::{Diagnostic, PolyError};
use polyorch_core::digest::{digest_file, digest_paths};
use polyorch_core::fs::FsRoot;
use polyorch_core::provenance::ensure_private_dir;
use serde_json::{json, Value};

pub(crate) const TOOL_PLATFORM: &str = "linux-x64";
pub(crate) const MAX_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CatalogKind {
    SingleExecutable,
    VcpkgBundle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CatalogEntry {
    pub name: String,
    pub version: String,
    pub platform: String,
    pub kind: CatalogKind,
    pub url: String,
    pub sha256: String,
    pub tool_url: Option<String>,
    pub tool_sha256: Option<String>,
    pub ports_commit: Option<String>,
    pub tool_version: Option<String>,
}

const BUNDLE_ARCHIVE_LIMITS: ArchiveLimits = ArchiveLimits {
    max_file_bytes: 64 * 1024 * 1024,
    max_total_bytes: 512 * 1024 * 1024,
    max_entries: 100_000,
};

/// Built-in pinned catalog. Versions and digests are verified from the official
/// upstream release checksum files (checked 2026-12-22). Updates are explicit
/// maintainer changes with new checksum verification; no background auto-update.
pub(crate) fn builtin_catalog() -> Vec<CatalogEntry> {
    vec![
        CatalogEntry {
            name: "pixi".into(),
            version: "0.87.0".into(),
            platform: TOOL_PLATFORM.into(),
            kind: CatalogKind::SingleExecutable,
            url: "https://github.com/prefix-dev/pixi/releases/download/v0.87.0/pixi-x86_64-unknown-linux-musl.tar.gz".into(),
            sha256: "8b101f60fcd7a3792e5788f92477f9e5d77ab7aa57f30ab25e244fbf7bac6aa7".into(),
            tool_url: None,
            tool_sha256: None,
            ports_commit: None,
            tool_version: None,
        },
        CatalogEntry {
            name: "uv".into(),
            version: "0.14.0".into(),
            platform: TOOL_PLATFORM.into(),
            kind: CatalogKind::SingleExecutable,
            url: "https://github.com/astral-sh/uv/releases/download/0.14.0/uv-x86_64-unknown-linux-gnu.tar.gz".into(),
            sha256: "5ef099434875a9c9178db4c6d058b829f9b0619aaf9258ee38dec848acc216b9".into(),
            tool_url: None,
            tool_sha256: None,
            ports_commit: None,
            tool_version: None,
        },
        CatalogEntry {
            name: "vcpkg".into(),
            version: "2026-11-30".into(),
            platform: TOOL_PLATFORM.into(),
            kind: CatalogKind::VcpkgBundle,
            url: "https://github.com/microsoft/vcpkg/archive/4a8137c3f270e790e83bf168ca4e7ddd3833e27e.tar.gz".into(),
            sha256: "94c9cb0a8c20ba1b94525b0115654e6e242b14a5f50e264f747772f9b4f2fe24".into(),
            tool_url: Some("https://github.com/microsoft/vcpkg-tool/releases/download/2026-11-30/vcpkg-glibc".into()),
            tool_sha256: Some("3a5511d35669995261b4e9befe2a947d0f30633b5cd7f316cdbe27d21aff7d81".into()),
            ports_commit: Some("4a8137c3f270e790e83bf168ca4e7ddd3833e27e".into()),
            tool_version: Some("2026-11-30-43a535d19973ad34883828ded8ccac274e6905ed".into()),
        },
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToolMode {
    Default,
    Locked,
    Frozen,
}

trait PolyErrorExt {
    fn with_help(self, help: impl Into<String>) -> Self;
    fn with_detail(self, detail: Value) -> Self;
}

impl PolyErrorExt for PolyError {
    fn with_help(mut self, help: impl Into<String>) -> Self {
        self.diagnostic.help = Some(help.into());
        self
    }

    fn with_detail(mut self, detail: Value) -> Self {
        self.diagnostic.detail = Some(detail);
        self
    }
}

impl std::fmt::Display for ToolMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

impl ToolMode {
    fn label(self) -> &'static str {
        match self {
            ToolMode::Default => "default",
            ToolMode::Locked => "locked",
            ToolMode::Frozen => "frozen",
        }
    }
}

fn tool_error(code: &str, message: impl Into<String>) -> PolyError {
    PolyError::validation(Diagnostic::error(code, message))
}

fn forbidden(mode: ToolMode, action: &str) -> PolyError {
    tool_error(
        "POLYORCH_TOOL_INSTALL_FORBIDDEN",
        format!("tool {action} is not allowed in {mode} mode"),
    )
    .with_help("Managed tools are explicit default-mode operations; use `polyorch tool verify` under --locked/--frozen.")
    .with_detail(json!({"mode": mode.label(), "action": action}))
}

fn cache_unsafe(message: impl Into<String>) -> PolyError {
    tool_error("POLYORCH_TOOL_CACHE_UNSAFE", message)
        .with_help("Use a private 0700 cache directory that is not a symlink (POLYORCH_CACHE_DIR).")
}

pub(crate) fn cache_root() -> Result<PathBuf, PolyError> {
    if let Ok(value) = std::env::var("POLYORCH_CACHE_DIR") {
        if !value.is_empty() {
            return Ok(PathBuf::from(value));
        }
    }
    if let Ok(value) = std::env::var("XDG_CACHE_HOME") {
        if !value.is_empty() {
            return Ok(PathBuf::from(value).join("polyorch"));
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            return Ok(PathBuf::from(home).join(".cache").join("polyorch"));
        }
    }
    Err(cache_unsafe(
        "cannot determine cache directory: set HOME or POLYORCH_CACHE_DIR",
    ))
}

fn ensure_private_cache(root: &Path) -> Result<(), PolyError> {
    if let Ok(meta) = fs::symlink_metadata(root) {
        if meta.file_type().is_symlink() {
            return Err(cache_unsafe(format!(
                "cache path must not be a symlink: {}",
                root.display()
            )));
        }
        if !meta.is_dir() {
            return Err(cache_unsafe(format!(
                "cache path is not a directory: {}",
                root.display()
            )));
        }
        if meta.permissions().mode() & 0o777 != 0o700 {
            fs::set_permissions(root, fs::Permissions::from_mode(0o700)).map_err(|e| {
                cache_unsafe(format!(
                    "cannot set cache directory 0700: {}: {e}",
                    root.display()
                ))
            })?;
        }
        return Ok(());
    }
    if let Some(parent) = root.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| PolyError::io("create cache parent directory", &e))?;
        }
    }
    ensure_private_dir(root)?;
    Ok(())
}

fn tools_dir(root: &Path) -> PathBuf {
    root.join("tools")
}

struct ToolLock {
    file: File,
}

impl ToolLock {
    fn acquire(tools: &Path) -> Result<Self, PolyError> {
        if let Ok(meta) = fs::symlink_metadata(tools) {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(cache_unsafe("tools cache path must be a real directory"));
            }
        }
        ensure_private_dir(tools)?;
        let path = tools.join(".lock");
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&path)
            .map_err(|e| PolyError::io("open tool cache lock", &e))?;
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EWOULDBLOCK)
                || err.raw_os_error() == Some(libc::EAGAIN)
            {
                let mut holder = String::new();
                let _ = file.seek(SeekFrom::Start(0));
                let _ = file.read_to_string(&mut holder);
                return Err(tool_error(
                    "POLYORCH_TOOL_CACHE_UNSAFE",
                    format!(
                        "tool cache is locked by another process ({})",
                        holder.trim()
                    ),
                )
                .with_detail(json!({"holder": holder.trim()})));
            }
            return Err(PolyError::io("acquire tool cache lock", &err));
        }
        // Stale lock files are harmless with flock: a fresh acquisition overwrites holder info.
        let _ = file.set_len(0);
        let _ = file.seek(SeekFrom::Start(0));
        let _ = writeln!(file, "pid={}", std::process::id());
        let _ = file.flush();
        Ok(Self { file })
    }
}

impl Drop for ToolLock {
    fn drop(&mut self) {
        unsafe {
            let _ = libc::flock(self.file.as_raw_fd(), libc::LOCK_UN);
        }
    }
}

fn parse_spec(spec: &str) -> Result<(&str, &str), PolyError> {
    let (name, version) = spec.split_once('@').ok_or_else(|| {
        tool_error(
            "POLYORCH_USAGE_INVALID_ARGUMENT",
            "tool spec must be <name>@<version>",
        )
    })?;
    if name.is_empty() || version.is_empty() || version == "latest" {
        return Err(tool_error(
            "POLYORCH_USAGE_INVALID_ARGUMENT",
            "tool install requires exact <name>@<version> (no latest/online resolution)",
        ));
    }
    if !matches!(name, "pixi" | "uv" | "vcpkg") {
        return Err(tool_error(
            "POLYORCH_TOOL_VERSION_MISMATCH",
            format!(
                "managed tool store supports pixi, optional uv, and vcpkg bundle, got `{name}`"
            ),
        ));
    }
    Ok((name, version))
}

fn find_entry<'a>(
    catalog: &'a [CatalogEntry],
    name: &str,
    version: &str,
) -> Result<&'a CatalogEntry, PolyError> {
    if TOOL_PLATFORM != "linux-x64" {
        return Err(tool_error(
            "POLYORCH_PLATFORM_UNSUPPORTED_CAPABILITY",
            format!("managed tool store supports linux-x64, got {TOOL_PLATFORM}"),
        ));
    }
    catalog
        .iter()
        .find(|e| e.name == name && e.version == version && e.platform == TOOL_PLATFORM)
        .ok_or_else(|| {
            tool_error(
                "POLYORCH_TOOL_VERSION_MISMATCH",
                format!("`{name}@{version}` is not in the pinned catalog for {TOOL_PLATFORM}"),
            )
            .with_help("Use an exact version present in the built-in pinned catalog; no online latest lookup is performed.")
            .with_detail(json!({
                "name": name,
                "version": version,
                "platform": TOOL_PLATFORM,
                "catalog": catalog.iter().map(|e| json!({"name": e.name, "version": e.version, "platform": e.platform, "sha256": e.sha256})).collect::<Vec<_>>(),
            }))
        })
}

fn install_dir(tools: &Path, entry: &CatalogEntry) -> PathBuf {
    tools.join(format!(
        "{}-{}-{}",
        entry.name, entry.version, entry.platform
    ))
}

fn metadata_path(dir: &Path) -> PathBuf {
    dir.join("tool.json")
}

fn read_metadata(dir: &Path) -> Result<Value, PolyError> {
    let text = fs::read_to_string(metadata_path(dir)).map_err(|e| {
        tool_error(
            "POLYORCH_TOOL_MISSING",
            format!("installed tool metadata is unreadable: {e}"),
        )
    })?;
    serde_json::from_str(&text).map_err(|e| {
        tool_error(
            "POLYORCH_TOOL_DIGEST_MISMATCH",
            format!("installed tool metadata is invalid JSON: {e}"),
        )
    })
}

fn sha256_hex(path: &Path) -> Result<String, PolyError> {
    let digest = digest_file(path).map_err(|e| {
        tool_error(
            "POLYORCH_TOOL_MISSING",
            format!(
                "cannot digest installed tool executable: {}",
                e.diagnostic.message
            ),
        )
    })?;
    Ok(digest
        .strip_prefix("sha256:")
        .unwrap_or(&digest)
        .to_string())
}

fn validate_metadata_rel(field: &str, rel: &str) -> Result<(), PolyError> {
    let path = Path::new(rel);
    if rel.is_empty()
        || rel.contains('\0')
        || path.is_absolute()
        || path
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(tool_error(
            "POLYORCH_TOOL_DIGEST_MISMATCH",
            format!("installed tool metadata `{field}` is not a safe relative path: `{rel}`"),
        ));
    }
    Ok(())
}

fn vcpkg_snapshot_digest(root_dir: &Path) -> Result<String, PolyError> {
    let paths: Vec<String> = ["ports", "scripts", "triplets", "versions", ".vcpkg-root"]
        .iter()
        .map(|path| (*path).to_string())
        .collect();
    digest_paths(root_dir, &paths).map_err(|error| {
        tool_error(
            "POLYORCH_TOOL_DIGEST_MISMATCH",
            format!(
                "cannot digest installed vcpkg snapshot `{}`: {}",
                root_dir.display(),
                error.diagnostic.message
            ),
        )
    })
}

fn verify_metadata(dir: &Path, entry: Option<&CatalogEntry>) -> Result<Value, PolyError> {
    let meta = read_metadata(dir)?;
    let kind = meta
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("executable");
    if let Some(entry) = entry {
        let expected_kind = match entry.kind {
            CatalogKind::SingleExecutable => "executable",
            CatalogKind::VcpkgBundle => "bundle",
        };
        if kind != expected_kind {
            return Err(tool_error(
                "POLYORCH_TOOL_DIGEST_MISMATCH",
                format!(
                    "installed tool metadata kind `{kind}` differs from pinned catalog kind `{expected_kind}`"
                ),
            )
            .with_detail(json!({
                "name": entry.name,
                "version": entry.version,
                "recorded": kind,
                "expected": expected_kind,
            })));
        }
    }
    let executable_rel = meta
        .get("executable")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            tool_error(
                "POLYORCH_TOOL_DIGEST_MISMATCH",
                "metadata missing executable",
            )
        })?;
    validate_metadata_rel("executable", executable_rel)?;
    let recorded = meta
        .get("executableSha256")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            tool_error(
                "POLYORCH_TOOL_DIGEST_MISMATCH",
                "metadata missing executableSha256",
            )
        })?;
    let catalog_sha = meta
        .get("catalogSha256")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            tool_error(
                "POLYORCH_TOOL_DIGEST_MISMATCH",
                "metadata missing catalogSha256",
            )
        })?;
    if let Some(entry) = entry {
        if catalog_sha != entry.sha256 {
            return Err(tool_error(
                "POLYORCH_TOOL_DIGEST_MISMATCH",
                format!(
                    "installed tool catalog digest {} differs from pinned catalog {}",
                    catalog_sha, entry.sha256
                ),
            )
            .with_detail(json!({"name": entry.name, "version": entry.version, "recorded": catalog_sha, "expected": entry.sha256})));
        }
        if meta.get("name").and_then(Value::as_str) != Some(entry.name.as_str())
            || meta.get("version").and_then(Value::as_str) != Some(entry.version.as_str())
            || meta.get("platform").and_then(Value::as_str) != Some(entry.platform.as_str())
        {
            return Err(tool_error(
                "POLYORCH_TOOL_DIGEST_MISMATCH",
                "installed tool metadata identity differs from pinned catalog",
            )
            .with_detail(json!({
                "recorded": {
                    "name": meta["name"],
                    "version": meta["version"],
                    "platform": meta["platform"],
                },
                "expected": {
                    "name": entry.name,
                    "version": entry.version,
                    "platform": entry.platform,
                },
            })));
        }
    }
    let executable = dir.join(executable_rel);
    if !executable.is_file() {
        return Err(tool_error(
            "POLYORCH_TOOL_MISSING",
            format!("installed tool executable is missing: {executable_rel}"),
        ));
    }
    let actual = sha256_hex(&executable)?;
    if actual != recorded {
        return Err(tool_error(
            "POLYORCH_TOOL_DIGEST_MISMATCH",
            format!(
                "installed tool executable digest mismatch for `{}`",
                meta["name"]
            ),
        )
        .with_detail(json!({"recorded": recorded, "actual": actual})));
    }
    if kind == "bundle" {
        let root_rel = meta.get("root").and_then(Value::as_str).ok_or_else(|| {
            tool_error(
                "POLYORCH_TOOL_DIGEST_MISMATCH",
                "bundle metadata missing root",
            )
        })?;
        validate_metadata_rel("root", root_rel)?;
        let root_dir = dir.join(root_rel);
        if !root_dir.is_dir() {
            return Err(tool_error(
                "POLYORCH_TOOL_MISSING",
                format!("installed vcpkg root is missing: {root_rel}"),
            ));
        }
        if !root_dir.join(".vcpkg-root").is_file() {
            return Err(tool_error(
                "POLYORCH_TOOL_MISSING",
                format!("installed vcpkg root marker is missing: {root_rel}/.vcpkg-root"),
            )
            .with_detail(json!({"root": root_rel, "marker": ".vcpkg-root"})));
        }
        let tool_url = meta.get("toolUrl").and_then(Value::as_str).ok_or_else(|| {
            tool_error(
                "POLYORCH_TOOL_DIGEST_MISMATCH",
                "bundle metadata missing toolUrl",
            )
        })?;
        let tool_sha = meta
            .get("toolSha256")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                tool_error(
                    "POLYORCH_TOOL_DIGEST_MISMATCH",
                    "bundle metadata missing toolSha256",
                )
            })?;
        let ports_commit = meta
            .get("portsCommit")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                tool_error(
                    "POLYORCH_TOOL_DIGEST_MISMATCH",
                    "bundle metadata missing portsCommit",
                )
            })?;
        if recorded != tool_sha {
            return Err(tool_error(
                "POLYORCH_TOOL_DIGEST_MISMATCH",
                "bundle executable digest differs from recorded tool digest",
            )
            .with_detail(json!({"executableSha256": recorded, "toolSha256": tool_sha})));
        }
        let recorded_root_digest =
            meta.get("rootDigest")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    tool_error(
                        "POLYORCH_TOOL_DIGEST_MISMATCH",
                        "bundle metadata missing rootDigest",
                    )
                })?;
        let actual_root_digest = vcpkg_snapshot_digest(&root_dir)?;
        if actual_root_digest != recorded_root_digest {
            return Err(tool_error(
                "POLYORCH_TOOL_DIGEST_MISMATCH",
                format!("installed vcpkg root digest mismatch for `{root_rel}`"),
            )
            .with_detail(json!({
                "recorded": recorded_root_digest,
                "actual": actual_root_digest,
            })));
        }
        if let Some(entry) = entry {
            let entry_tool_url = entry.tool_url.as_deref().ok_or_else(|| {
                tool_error(
                    "POLYORCH_TOOL_VERSION_MISMATCH",
                    "vcpkg bundle catalog entry missing tool_url",
                )
            })?;
            let entry_tool_sha = entry.tool_sha256.as_deref().ok_or_else(|| {
                tool_error(
                    "POLYORCH_TOOL_VERSION_MISMATCH",
                    "vcpkg bundle catalog entry missing tool_sha256",
                )
            })?;
            let entry_commit = entry.ports_commit.as_deref().ok_or_else(|| {
                tool_error(
                    "POLYORCH_TOOL_VERSION_MISMATCH",
                    "vcpkg bundle catalog entry missing ports_commit",
                )
            })?;
            if tool_url != entry_tool_url
                || tool_sha != entry_tool_sha
                || ports_commit != entry_commit
            {
                return Err(tool_error(
                    "POLYORCH_TOOL_DIGEST_MISMATCH",
                    "installed vcpkg bundle metadata differs from pinned catalog",
                )
                .with_detail(json!({
                    "name": entry.name,
                    "version": entry.version,
                    "recorded": {
                        "toolUrl": tool_url,
                        "toolSha256": tool_sha,
                        "portsCommit": ports_commit,
                    },
                    "expected": {
                        "toolUrl": entry_tool_url,
                        "toolSha256": entry_tool_sha,
                        "portsCommit": entry_commit,
                    },
                })));
            }
        }
        return Ok(json!({
            "kind": "bundle",
            "name": meta["name"],
            "version": meta["version"],
            "platform": meta["platform"],
            "root": root_rel,
            "executable": executable_rel,
            "executableSha256": actual,
            "catalogSha256": catalog_sha,
            "portsCommit": ports_commit,
            "toolUrl": tool_url,
            "toolSha256": tool_sha,
            "toolVersion": meta.get("toolVersion").cloned().unwrap_or(Value::Null),
            "rootDigest": recorded_root_digest,
        }));
    }
    Ok(json!({
        "name": meta["name"],
        "version": meta["version"],
        "platform": meta["platform"],
        "executable": executable_rel,
        "executableSha256": actual,
        "catalogSha256": catalog_sha,
    }))
}

fn install_response(entry: &CatalogEntry, verified: &Value, already_installed: bool) -> Value {
    if entry.kind == CatalogKind::VcpkgBundle {
        return json!({
            "action": "install",
            "kind": "bundle",
            "name": entry.name,
            "version": entry.version,
            "platform": entry.platform,
            "root": verified["root"],
            "executable": verified["executable"],
            "executableSha256": verified["executableSha256"],
            "catalogSha256": verified["catalogSha256"],
            "portsCommit": verified["portsCommit"],
            "toolUrl": verified["toolUrl"],
            "toolSha256": verified["toolSha256"],
            "toolVersion": verified["toolVersion"],
            "rootDigest": verified["rootDigest"],
            "alreadyInstalled": already_installed,
        });
    }
    json!({
        "action": "install",
        "name": entry.name,
        "version": entry.version,
        "platform": entry.platform,
        "catalogSha256": entry.sha256,
        "executableSha256": verified["executableSha256"],
        "alreadyInstalled": already_installed,
    })
}

fn installed_summary(meta: &Value) -> Value {
    if meta.get("kind").and_then(Value::as_str) == Some("bundle") {
        return json!({
            "kind": "bundle",
            "name": meta["name"],
            "version": meta["version"],
            "platform": meta["platform"],
            "root": meta["root"],
            "executable": meta["executable"],
            "executableSha256": meta["executableSha256"],
            "catalogSha256": meta["catalogSha256"],
            "portsCommit": meta["portsCommit"],
            "toolUrl": meta["toolUrl"],
            "toolSha256": meta["toolSha256"],
            "toolVersion": meta["toolVersion"],
            "rootDigest": meta["rootDigest"],
        });
    }
    json!({
        "name": meta["name"],
        "version": meta["version"],
        "platform": meta["platform"],
        "executable": meta["executable"],
        "executableSha256": meta["executableSha256"],
        "catalogSha256": meta["catalogSha256"],
    })
}

fn catalog_summary(entry: &CatalogEntry) -> Value {
    if entry.kind == CatalogKind::VcpkgBundle {
        return json!({
            "kind": "bundle",
            "name": entry.name,
            "version": entry.version,
            "platform": entry.platform,
            "sha256": entry.sha256,
            "url": entry.url,
            "toolUrl": entry.tool_url,
            "toolSha256": entry.tool_sha256,
            "portsCommit": entry.ports_commit,
            "toolVersion": entry.tool_version,
        });
    }
    json!({
        "name": entry.name,
        "version": entry.version,
        "platform": entry.platform,
        "sha256": entry.sha256,
        "url": entry.url,
    })
}

fn resolve_download_url(official: &str, mirror: Option<&str>) -> Result<String, PolyError> {
    let Some(mirror) = mirror.filter(|m| !m.is_empty()) else {
        return Ok(official.to_string());
    };
    let prefix = "https://github.com/";
    let rest = official.strip_prefix(prefix).ok_or_else(|| {
        tool_error(
            "POLYORCH_TOOL_VERSION_MISMATCH",
            "mirror override requires an official https://github.com catalog URL",
        )
    })?;
    Ok(format!("{}/{}", mirror.trim_end_matches('/'), rest))
}

fn download_to(url: &str, dest: &Path) -> Result<(), PolyError> {
    let parent = dest.parent().unwrap_or(Path::new("."));
    ensure_private_dir(parent)?;
    if let Some(path) = url.strip_prefix("file://") {
        let source = Path::new(path);
        let meta = fs::metadata(source).map_err(|e| {
            tool_error(
                "POLYORCH_TOOL_DOWNLOAD_FAILED",
                format!("cannot read local tool archive `{path}`: {e}"),
            )
        })?;
        if meta.len() > MAX_ARCHIVE_BYTES {
            return Err(tool_error(
                "POLYORCH_TOOL_ARCHIVE_TOO_LARGE",
                "tool archive exceeds maximum size",
            ));
        }
        fs::copy(source, dest).map_err(|e| PolyError::io("copy local tool archive", &e))?;
        return Ok(());
    }
    if !url.starts_with("https://") {
        return Err(tool_error(
            "POLYORCH_TOOL_DOWNLOAD_FAILED",
            format!("unsupported tool URL scheme: {url}"),
        ));
    }
    let mut parsed_path = None;
    for tool in ["curl", "wget"] {
        if let Some(found) = find_program(tool) {
            parsed_path = Some((tool, found));
            break;
        }
    }
    let (tool, program) = parsed_path.ok_or_else(|| {
        tool_error(
            "POLYORCH_TOOL_DOWNLOAD_FAILED",
            "neither curl nor wget is available to download managed tools",
        )
    })?;
    let mut command = std::process::Command::new(&program);
    if tool == "curl" {
        command.args(["-fsSL", "--max-time", "120", "-o"]);
        command.arg(dest);
        command.arg(url);
    } else {
        command.args(["-q", "-O"]);
        command.arg(dest);
        command.arg(url);
    }
    command.env_clear();
    for key in [
        "PATH",
        "HOME",
        "TMPDIR",
        "TMP",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "NO_PROXY",
        "http_proxy",
        "https_proxy",
        "no_proxy",
    ] {
        if let Ok(value) = std::env::var(key) {
            command.env(key, value);
        }
    }
    let output = command.output().map_err(|e| {
        tool_error(
            "POLYORCH_TOOL_DOWNLOAD_FAILED",
            format!("failed to launch downloader `{tool}`: {e}"),
        )
    })?;
    if !output.status.success() {
        let _ = fs::remove_file(dest);
        return Err(tool_error(
            "POLYORCH_TOOL_DOWNLOAD_FAILED",
            format!(
                "tool download failed with `{tool}` exit {:?}",
                output.status.code()
            ),
        )
        .with_detail(json!({"url": url, "stderr": String::from_utf8_lossy(&output.stderr)})));
    }
    Ok(())
}

fn find_program(name: &str) -> Option<PathBuf> {
    let path = std::env::var("PATH").ok()?;
    for dir in path.split(':') {
        if dir.is_empty() {
            continue;
        }
        let candidate = Path::new(dir).join(name);
        if let Ok(meta) = fs::metadata(&candidate) {
            if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
                return Some(candidate);
            }
        }
    }
    None
}

fn verify_archive_digest(path: &Path, expected: &str) -> Result<String, PolyError> {
    let meta = fs::metadata(path).map_err(|e| PolyError::io("stat downloaded archive", &e))?;
    if meta.len() > MAX_ARCHIVE_BYTES {
        return Err(tool_error(
            "POLYORCH_TOOL_ARCHIVE_TOO_LARGE",
            format!("tool archive exceeds {MAX_ARCHIVE_BYTES} bytes"),
        ));
    }
    let actual = sha256_hex(path)?;
    if actual != expected {
        return Err(tool_error(
            "POLYORCH_TOOL_DIGEST_MISMATCH",
            "downloaded tool archive digest does not match pinned catalog",
        )
        .with_detail(json!({"expected": expected, "actual": actual})));
    }
    Ok(actual)
}

fn find_named_executable(root: &Path, name: &str) -> Result<Option<PathBuf>, PolyError> {
    let mut stack = vec![root.to_path_buf()];
    let mut found: Vec<PathBuf> = Vec::new();
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).map_err(|e| PolyError::io("read extracted archive", &e))? {
            let entry = entry.map_err(|e| PolyError::io("read extracted entry", &e))?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)
                .map_err(|e| PolyError::io("stat extracted entry", &e))?;
            if meta.file_type().is_symlink() {
                return Err(tool_error(
                    "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY",
                    "extracted archive contains symlink",
                ));
            }
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() && entry.file_name() == name {
                found.push(path);
            }
        }
    }
    found.sort();
    if found.len() > 1 {
        return Err(tool_error(
            "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY",
            format!("archive contains multiple `{name}` executables"),
        ));
    }
    Ok(found.into_iter().next())
}

fn find_vcpkg_root_dir(extract_root: &Path) -> Result<PathBuf, PolyError> {
    let mut stack = vec![extract_root.to_path_buf()];
    let mut markers: Vec<PathBuf> = Vec::new();
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).map_err(|e| PolyError::io("read extracted archive", &e))? {
            let entry = entry.map_err(|e| PolyError::io("read extracted entry", &e))?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)
                .map_err(|e| PolyError::io("stat extracted entry", &e))?;
            if meta.file_type().is_symlink() {
                return Err(tool_error(
                    "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY",
                    "extracted archive contains symlink",
                ));
            }
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() && entry.file_name() == ".vcpkg-root" {
                markers.push(path);
            }
        }
    }
    markers.sort();
    if markers.len() != 1 {
        return Err(tool_error(
            "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY",
            format!(
                "vcpkg repository snapshot must contain exactly one .vcpkg-root marker, found {}",
                markers.len()
            ),
        ));
    }
    let marker = &markers[0];
    let root_dir = marker.parent().ok_or_else(|| {
        tool_error(
            "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY",
            "vcpkg repository snapshot marker has no parent directory",
        )
    })?;
    if root_dir.parent() != Some(extract_root) {
        return Err(tool_error(
            "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY",
            "vcpkg repository snapshot must have a single top-level directory",
        ));
    }
    for required in ["ports", "scripts", "triplets", "versions"] {
        if !root_dir.join(required).is_dir() {
            return Err(tool_error(
                "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY",
                format!("vcpkg repository snapshot is missing required directory `{required}`"),
            ));
        }
    }
    Ok(root_dir.to_path_buf())
}

fn install_vcpkg_bundle(
    tools: &Path,
    entry: &CatalogEntry,
    options: &InstallOptions<'_>,
    final_dir: &Path,
) -> Result<Value, PolyError> {
    let tool_url = entry.tool_url.as_deref().ok_or_else(|| {
        tool_error(
            "POLYORCH_TOOL_VERSION_MISMATCH",
            "vcpkg bundle catalog entry missing tool_url",
        )
    })?;
    let tool_sha = entry.tool_sha256.as_deref().ok_or_else(|| {
        tool_error(
            "POLYORCH_TOOL_VERSION_MISMATCH",
            "vcpkg bundle catalog entry missing tool_sha256",
        )
    })?;
    let ports_commit = entry.ports_commit.as_deref().ok_or_else(|| {
        tool_error(
            "POLYORCH_TOOL_VERSION_MISMATCH",
            "vcpkg bundle catalog entry missing ports_commit",
        )
    })?;
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp_repo = tools.join(format!(
        ".download-{}-{unique}-repo.tar.gz",
        std::process::id()
    ));
    let temp_tool = tools.join(format!(".download-{}-{unique}-tool", std::process::id()));
    let temp_extract_rel = format!(".extract-{}-{unique}", std::process::id());
    let temp_extract = tools.join(&temp_extract_rel);
    let temp_install = tools.join(format!(".install-{}-{unique}", std::process::id()));
    let cleanup = |paths: &[PathBuf]| {
        for path in paths {
            if path.is_dir() {
                let _ = fs::remove_dir_all(path);
            } else {
                let _ = fs::remove_file(path);
            }
        }
    };
    let temps = [
        temp_repo.clone(),
        temp_tool.clone(),
        temp_extract.clone(),
        temp_install.clone(),
    ];
    let result = (|| -> Result<Value, PolyError> {
        let repo_url = resolve_download_url(&entry.url, options.mirror)?;
        let resolved_tool_url = resolve_download_url(tool_url, options.mirror)?;
        download_to(&repo_url, &temp_repo)?;
        download_to(&resolved_tool_url, &temp_tool)?;
        verify_archive_digest(&temp_repo, &entry.sha256)?;
        verify_archive_digest(&temp_tool, tool_sha)?;
        let archive_bytes = fs::read(&temp_repo)
            .map_err(|e| PolyError::io("read downloaded vcpkg repository archive", &e))?;
        let fsroot = FsRoot::open(tools)?;
        extract_tar_gz(
            &fsroot,
            &temp_extract_rel,
            &archive_bytes,
            &BUNDLE_ARCHIVE_LIMITS,
        )?;
        let root_source = find_vcpkg_root_dir(&temp_extract)?;
        ensure_private_dir(&temp_install)?;
        let staged_root = temp_install.join("root");
        fs::rename(&root_source, &staged_root)
            .map_err(|e| PolyError::io("stage vcpkg repository snapshot", &e))?;
        let destination = staged_root.join("vcpkg");
        fs::rename(&temp_tool, &destination)
            .or_else(|_| fs::copy(&temp_tool, &destination).map(|_| ()))
            .map_err(|e| PolyError::io("stage vcpkg executable", &e))?;
        fs::set_permissions(&destination, fs::Permissions::from_mode(0o755))
            .map_err(|e| PolyError::io("chmod vcpkg executable", &e))?;
        let executable_sha = sha256_hex(&destination)?;
        if executable_sha != tool_sha {
            return Err(tool_error(
                "POLYORCH_TOOL_DIGEST_MISMATCH",
                "staged vcpkg executable digest differs from pinned catalog",
            )
            .with_detail(json!({"expected": tool_sha, "actual": executable_sha})));
        }
        let root_digest = vcpkg_snapshot_digest(&staged_root)?;
        let meta = json!({
            "schemaVersion": 1,
            "kind": "bundle",
            "name": entry.name,
            "version": entry.version,
            "platform": entry.platform,
            "catalogSha256": entry.sha256,
            "url": entry.url,
            "portsCommit": ports_commit,
            "toolUrl": tool_url,
            "toolSha256": tool_sha,
            "toolVersion": entry.tool_version,
            "root": "root",
            "rootDigest": root_digest,
            "executable": "root/vcpkg",
            "executableSha256": executable_sha,
            "installedAt": crate::util::now_rfc3339(),
        });
        let mut bytes = serde_json::to_vec_pretty(&meta).unwrap_or_default();
        bytes.push(b'\n');
        polyorch_core::provenance::write_private_file(&metadata_path(&temp_install), &bytes)?;
        fs::rename(&temp_install, final_dir)
            .map_err(|e| PolyError::io("install vcpkg bundle into cache", &e))?;
        Ok(json!({
            "action": "install",
            "kind": "bundle",
            "name": entry.name,
            "version": entry.version,
            "platform": entry.platform,
            "root": "root",
            "executable": "root/vcpkg",
            "executableSha256": executable_sha,
            "catalogSha256": entry.sha256,
            "portsCommit": ports_commit,
            "toolUrl": tool_url,
            "toolSha256": tool_sha,
            "toolVersion": entry.tool_version,
            "rootDigest": root_digest,
            "alreadyInstalled": false,
        }))
    })();
    cleanup(&temps);
    if result.is_err() {
        let _ = fs::remove_dir_all(final_dir);
    }
    result
}

pub(crate) struct InstallOptions<'a> {
    pub mode: ToolMode,
    pub mirror: Option<&'a str>,
}

pub(crate) fn install_tool(
    root: &Path,
    catalog: &[CatalogEntry],
    spec: &str,
    options: &InstallOptions<'_>,
) -> Result<Value, PolyError> {
    let (name, version) = parse_spec(spec)?;
    let entry = find_entry(catalog, name, version)?;
    if options.mode != ToolMode::Default {
        return Err(forbidden(options.mode, "install"));
    }
    ensure_private_cache(root)?;
    let tools = tools_dir(root);
    let _lock = ToolLock::acquire(&tools)?;
    let final_dir = install_dir(&tools, entry);
    if final_dir.is_dir() {
        let verified = verify_metadata(&final_dir, Some(entry))?;
        return Ok(install_response(entry, &verified, true));
    }
    if entry.kind == CatalogKind::VcpkgBundle {
        return install_vcpkg_bundle(&tools, entry, options, &final_dir);
    }
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp_download = tools.join(format!(".download-{}-{unique}.tar.gz", std::process::id()));
    let temp_extract_rel = format!(".extract-{}-{unique}", std::process::id());
    let temp_extract = tools.join(&temp_extract_rel);
    let temp_install = tools.join(format!(".install-{}-{unique}", std::process::id()));
    let cleanup = |files: &[PathBuf]| {
        for path in files {
            if path.is_dir() {
                let _ = fs::remove_dir_all(path);
            } else {
                let _ = fs::remove_file(path);
            }
        }
    };
    let url = resolve_download_url(&entry.url, options.mirror)?;
    if let Err(e) = download_to(&url, &temp_download) {
        cleanup(&[
            temp_download.clone(),
            temp_extract.clone(),
            temp_install.clone(),
        ]);
        return Err(e);
    }
    if let Err(e) = verify_archive_digest(&temp_download, &entry.sha256) {
        cleanup(&[
            temp_download.clone(),
            temp_extract.clone(),
            temp_install.clone(),
        ]);
        return Err(e);
    }
    let archive_bytes = match fs::read(&temp_download) {
        Ok(bytes) => bytes,
        Err(e) => {
            cleanup(&[
                temp_download.clone(),
                temp_extract.clone(),
                temp_install.clone(),
            ]);
            return Err(PolyError::io("read downloaded tool archive", &e));
        }
    };
    let extraction = (|| -> Result<(), PolyError> {
        let fsroot = FsRoot::open(&tools)?;
        extract_tar_gz(
            &fsroot,
            &temp_extract_rel,
            &archive_bytes,
            &ArchiveLimits::default(),
        )?;
        Ok(())
    })();
    if let Err(e) = extraction {
        cleanup(&[
            temp_download.clone(),
            temp_extract.clone(),
            temp_install.clone(),
        ]);
        return Err(e);
    }
    let install_result = (|| -> Result<Value, PolyError> {
        let executable = find_named_executable(&temp_extract, &entry.name)?.ok_or_else(|| {
            tool_error(
                "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY",
                format!(
                    "archive does not contain expected executable `{}`",
                    entry.name
                ),
            )
        })?;
        let executable_rel = executable
            .strip_prefix(&temp_extract)
            .map_err(|_| {
                tool_error(
                    "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY",
                    "invalid extracted path",
                )
            })?
            .to_string_lossy()
            .into_owned();
        ensure_private_dir(&temp_install)?;
        let destination = temp_install.join(&executable_rel);
        if let Some(parent) = destination.parent() {
            ensure_private_dir(parent)?;
        }
        fs::rename(&executable, &destination)
            .or_else(|_| fs::copy(&executable, &destination).map(|_| ()))
            .map_err(|e| PolyError::io("stage extracted tool executable", &e))?;
        fs::set_permissions(&destination, fs::Permissions::from_mode(0o755))
            .map_err(|e| PolyError::io("chmod tool executable", &e))?;
        let executable_sha = sha256_hex(&destination)?;
        let meta = json!({
            "schemaVersion": 1,
            "name": entry.name,
            "version": entry.version,
            "platform": entry.platform,
            "catalogSha256": entry.sha256,
            "url": entry.url,
            "executable": executable_rel,
            "executableSha256": executable_sha,
            "installedAt": crate::util::now_rfc3339(),
        });
        let mut bytes = serde_json::to_vec_pretty(&meta).unwrap_or_default();
        bytes.push(b'\n');
        polyorch_core::provenance::write_private_file(&metadata_path(&temp_install), &bytes)?;
        fs::rename(&temp_install, &final_dir)
            .map_err(|e| PolyError::io("install tool into cache", &e))?;
        let verified = json!({
            "executableSha256": executable_sha,
        });
        Ok(install_response(entry, &verified, false))
    })();
    cleanup(&[temp_download, temp_extract, temp_install.clone()]);
    match install_result {
        Ok(value) => Ok(value),
        Err(e) => {
            let _ = fs::remove_dir_all(&final_dir);
            Err(e)
        }
    }
}

pub(crate) fn ensure_managed_tool(
    root: &Path,
    catalog: &[CatalogEntry],
    name: &str,
    version: &str,
    mode: ToolMode,
) -> Result<PathBuf, PolyError> {
    let entry = find_entry(catalog, name, version)?;
    let tools = tools_dir(root);
    let dir = install_dir(&tools, entry);
    match mode {
        ToolMode::Default => {
            let spec = format!("{name}@{version}");
            let mirror = std::env::var(concat!("POLYORCH_", "TOOL_MIRROR")).ok();
            let options = InstallOptions {
                mode,
                mirror: mirror.as_deref(),
            };
            install_tool(root, catalog, &spec, &options)?;
        }
        ToolMode::Locked | ToolMode::Frozen => {
            if !dir.is_dir() {
                return Err(tool_error(
                    "POLYORCH_TOOL_MISSING",
                    format!("`{name}@{version}` is not installed in the managed store"),
                )
                .with_help(format!(
                    "Run `polyorch tool install {name}@{version}` in default mode; PolyOrch never downloads or installs managed tools under --locked/--frozen."
                ))
                .with_detail(json!({
                    "name": name,
                    "version": version,
                    "platform": TOOL_PLATFORM,
                    "mode": mode.label(),
                })));
            }
            verify_metadata(&dir, Some(entry))?;
        }
    }
    if entry.kind == CatalogKind::VcpkgBundle {
        Ok(dir.join("root").join("vcpkg"))
    } else {
        Ok(dir.join(&entry.name))
    }
}

pub(crate) fn inspect_managed_tool(
    root: &Path,
    catalog: &[CatalogEntry],
    name: &str,
    version: &str,
) -> Result<Option<(PathBuf, Value)>, PolyError> {
    let entry = find_entry(catalog, name, version)?;
    let dir = install_dir(&tools_dir(root), entry);
    if !dir.is_dir() {
        return Ok(None);
    }
    let verified = verify_metadata(&dir, Some(entry))?;
    let executable = if entry.kind == CatalogKind::VcpkgBundle {
        dir.join("root").join("vcpkg")
    } else {
        dir.join(&entry.name)
    };
    Ok(Some((executable, verified)))
}

fn installed_dirs(tools: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(tools)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_dir()
                && !path
                    .file_name()
                    .map(|n| n.to_string_lossy().starts_with('.'))
                    .unwrap_or(true)
        })
        .collect();
    dirs.sort();
    dirs
}

pub(crate) fn list_tools(root: &Path, catalog: &[CatalogEntry]) -> Result<Value, PolyError> {
    let tools = tools_dir(root);
    let installed: Vec<Value> = installed_dirs(&tools)
        .into_iter()
        .filter_map(|dir| {
            let meta = read_metadata(&dir).ok()?;
            Some(installed_summary(&meta))
        })
        .collect();
    let catalog_values: Vec<Value> = catalog.iter().map(catalog_summary).collect();
    Ok(json!({
        "action": "list",
        "installed": installed,
        "catalog": catalog_values,
    }))
}

pub(crate) fn verify_tools(
    root: &Path,
    catalog: &[CatalogEntry],
    spec: Option<&str>,
) -> Result<Value, PolyError> {
    let tools = tools_dir(root);
    let mut verified = Vec::new();
    if let Some(spec) = spec {
        let (name, version) = parse_spec(spec)?;
        let entry = find_entry(catalog, name, version)?;
        let dir = install_dir(&tools, entry);
        if !dir.is_dir() {
            return Err(tool_error(
                "POLYORCH_TOOL_MISSING",
                format!("`{name}@{version}` is not installed in the managed store"),
            )
            .with_detail(json!({"name": name, "version": version, "platform": TOOL_PLATFORM})));
        }
        verified.push(verify_metadata(&dir, Some(entry))?);
    } else {
        for dir in installed_dirs(&tools) {
            let meta = read_metadata(&dir)?;
            let name = meta["name"].as_str().unwrap_or("");
            let version = meta["version"].as_str().unwrap_or("");
            let entry = find_entry(catalog, name, version)?;
            verified.push(verify_metadata(&dir, Some(entry))?);
        }
    }
    Ok(json!({"action": "verify", "verified": verified}))
}

pub(crate) fn remove_tool(
    root: &Path,
    catalog: &[CatalogEntry],
    spec: &str,
    mode: ToolMode,
) -> Result<Value, PolyError> {
    let (name, version) = parse_spec(spec)?;
    let entry = find_entry(catalog, name, version)?;
    if mode != ToolMode::Default {
        return Err(forbidden(mode, "remove"));
    }
    if let Ok(meta) = fs::symlink_metadata(root) {
        if meta.file_type().is_symlink() {
            return Err(cache_unsafe("cache path must not be a symlink"));
        }
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(cache_unsafe("cache directory must be private 0700"));
        }
    }
    let tools = tools_dir(root);
    let _lock = ToolLock::acquire(&tools)?;
    let dir = install_dir(&tools, entry);
    if !dir.is_dir() {
        return Err(tool_error(
            "POLYORCH_TOOL_MISSING",
            format!("`{name}@{version}` is not installed in the managed store"),
        ));
    }
    fs::remove_dir_all(&dir).map_err(|e| PolyError::io("remove managed tool", &e))?;
    let mut value = json!({
        "action": "remove",
        "name": name,
        "version": version,
        "platform": TOOL_PLATFORM,
        "removed": true,
    });
    if entry.kind == CatalogKind::VcpkgBundle {
        value["kind"] = json!("bundle");
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use sha2::{Digest, Sha256};
    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "polyorch-tool-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn tar_header(name: &str, size: usize, mode: u32, typeflag: u8) -> [u8; 512] {
        let mut h = [0u8; 512];
        let name_bytes = name.as_bytes();
        h[..name_bytes.len()].copy_from_slice(name_bytes);
        h[100..108].copy_from_slice(format!("{mode:07o}\0").as_bytes());
        h[108..116].copy_from_slice(b"0000000\0");
        h[116..124].copy_from_slice(b"0000000\0");
        h[124..136].copy_from_slice(format!("{size:011o}\0").as_bytes());
        h[136..148].copy_from_slice(b"00000000000\0");
        h[156] = typeflag;
        h[257..263].copy_from_slice(b"ustar\0");
        h[263..265].copy_from_slice(b"00");
        h[148..156].copy_from_slice(b"        ");
        let sum: u32 = h.iter().map(|b| *b as u32).sum();
        h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        h
    }

    fn tar_gz(entries: &[(&str, &[u8], u32, u8)]) -> Vec<u8> {
        let mut tar = Vec::new();
        for (name, data, mode, typeflag) in entries {
            tar.extend_from_slice(&tar_header(name, data.len(), *mode, *typeflag));
            tar.extend_from_slice(data);
            let pad = (512 - (data.len() % 512)) % 512;
            tar.extend(std::iter::repeat_n(0u8, pad));
        }
        tar.extend(std::iter::repeat_n(0u8, 1024));
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&tar).unwrap();
        encoder.finish().unwrap()
    }

    fn hex_digest(bytes: &[u8]) -> String {
        let digest = Sha256::digest(bytes);
        digest.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn local_catalog(name: &str, version: &str, archive: &[u8], dir: &Path) -> Vec<CatalogEntry> {
        let path = dir.join(format!("{name}-{version}.tar.gz"));
        fs::write(&path, archive).unwrap();
        vec![CatalogEntry {
            name: name.into(),
            version: version.into(),
            platform: TOOL_PLATFORM.into(),
            kind: CatalogKind::SingleExecutable,
            url: format!("file://{}", path.display()),
            sha256: hex_digest(archive),
            tool_url: None,
            tool_sha256: None,
            ports_commit: None,
            tool_version: None,
        }]
    }

    fn offline_opts(mode: ToolMode) -> InstallOptions<'static> {
        InstallOptions { mode, mirror: None }
    }

    #[test]
    fn builtin_catalog_entries_are_unique_valid_and_narrow() {
        let catalog = builtin_catalog();
        assert!(!catalog.is_empty());
        let mut keys = std::collections::BTreeSet::new();
        for entry in &catalog {
            assert!(matches!(entry.name.as_str(), "pixi" | "uv" | "vcpkg"));
            assert_eq!(entry.platform, "linux-x64");
            assert!(entry.url.starts_with("https://github.com/"));
            assert_eq!(entry.sha256.len(), 64);
            assert!(entry
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
            match entry.kind {
                CatalogKind::SingleExecutable => {
                    assert!(entry.tool_url.is_none());
                    assert!(entry.tool_sha256.is_none());
                    assert!(entry.ports_commit.is_none());
                    assert!(entry.tool_version.is_none());
                }
                CatalogKind::VcpkgBundle => {
                    assert!(entry.name == "vcpkg");
                    assert!(entry
                        .tool_url
                        .as_deref()
                        .is_some_and(|u| u.starts_with("https://github.com/")));
                    assert!(entry.tool_sha256.as_deref().is_some_and(|s| s.len() == 64));
                    assert!(entry.ports_commit.as_deref().is_some_and(|s| s.len() == 40));
                    assert!(entry.tool_version.is_some());
                }
            }
            assert!(keys.insert((
                entry.name.clone(),
                entry.version.clone(),
                entry.platform.clone()
            )));
        }
        assert!(keys.iter().any(|(name, _, _)| name == "pixi"));
        assert!(keys.iter().any(|(name, _, _)| name == "uv"));
        assert!(keys.iter().any(|(name, _, _)| name == "vcpkg"));
    }

    #[test]
    fn install_verify_list_remove_local_archive_and_permissions() {
        let cache = temp_dir("install-cache");
        let src = temp_dir("archive-src");
        let archive = tar_gz(&[
            ("pixi", b"#!/bin/sh\necho hi\n", 0o755, b'0'),
            ("share/doc.txt", b"doc\n", 0o644, b'0'),
        ]);
        let catalog = local_catalog("pixi", "1.2.3", &archive, &src);
        let result = install_tool(
            &cache,
            &catalog,
            "pixi@1.2.3",
            &offline_opts(ToolMode::Default),
        )
        .unwrap();
        assert_eq!(result["alreadyInstalled"], false);
        assert_eq!(result["name"], "pixi");
        assert_eq!(result["version"], "1.2.3");
        assert_eq!(result["catalogSha256"], catalog[0].sha256);
        assert!(result["executableSha256"].as_str().unwrap().len() == 64);

        assert_eq!(
            fs::metadata(&cache).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let tools = cache.join("tools");
        assert_eq!(
            fs::metadata(&tools).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let dir = tools.join("pixi-1.2.3-linux-x64");
        assert_eq!(
            fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(dir.join("pixi")).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(
            fs::metadata(dir.join("tool.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        // Second install is idempotent and does not touch the archive.
        let again = install_tool(
            &cache,
            &catalog,
            "pixi@1.2.3",
            &offline_opts(ToolMode::Default),
        )
        .unwrap();
        assert_eq!(again["alreadyInstalled"], true);

        let listed = list_tools(&cache, &catalog).unwrap();
        assert_eq!(listed["installed"].as_array().unwrap().len(), 1);
        assert_eq!(listed["catalog"][0]["version"], "1.2.3");

        // Offline verify works after archive source disappears and under frozen mode.
        fs::remove_file(src.join("pixi-1.2.3.tar.gz")).unwrap();
        let verified = verify_tools(&cache, &catalog, Some("pixi@1.2.3")).unwrap();
        assert_eq!(verified["verified"].as_array().unwrap().len(), 1);
        assert!(
            verify_tools(&cache, &catalog, None).unwrap()["verified"]
                .as_array()
                .unwrap()
                .len()
                == 1
        );

        // Tampered cached executable is rejected by offline reverify.
        fs::write(dir.join("pixi"), b"#!/bin/sh\necho tampered\n").unwrap();
        assert_eq!(
            verify_tools(&cache, &catalog, None).unwrap_err().code(),
            "POLYORCH_TOOL_DIGEST_MISMATCH"
        );

        // Reinstall refuses a tampered existing install.
        assert_eq!(
            install_tool(
                &cache,
                &catalog,
                "pixi@1.2.3",
                &offline_opts(ToolMode::Default)
            )
            .unwrap_err()
            .code(),
            "POLYORCH_TOOL_DIGEST_MISMATCH"
        );
        let removed = remove_tool(&cache, &catalog, "pixi@1.2.3", ToolMode::Default).unwrap();
        assert_eq!(removed["removed"], true);
        assert!(!dir.exists());
        assert_eq!(
            verify_tools(&cache, &catalog, Some("pixi@1.2.3"))
                .unwrap_err()
                .code(),
            "POLYORCH_TOOL_MISSING"
        );
    }

    #[test]
    fn digest_mismatch_mirror_and_archive_safety() {
        let cache = temp_dir("digest-cache");
        let src = temp_dir("digest-src");
        let archive = tar_gz(&[("pixi", b"#!/bin/sh\nexit 0\n", 0o755, b'0')]);
        let catalog = local_catalog("pixi", "1.0.0", &archive, &src);
        let mut bad = catalog.clone();
        bad[0].sha256 = "0".repeat(64);
        let err =
            install_tool(&cache, &bad, "pixi@1.0.0", &offline_opts(ToolMode::Default)).unwrap_err();
        assert_eq!(err.code(), "POLYORCH_TOOL_DIGEST_MISMATCH");
        assert!(!cache.join("tools/pixi-1.0.0-linux-x64").exists());
        // Temp artifacts are cleaned up on failure.
        if cache.join("tools").is_dir() {
            let leftovers: Vec<_> = fs::read_dir(cache.join("tools"))
                .unwrap()
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n != ".lock")
                .collect();
            assert!(leftovers.is_empty(), "leftovers: {leftovers:?}");
        }

        // Mirror rewrite must serve the same path suffix and match catalog digest.
        let mirror_root = temp_dir("mirror");
        let rest = "prefix-dev/pixi/releases/download/v1.0.0/pixi.tar.gz";
        let mirror_file = mirror_root.join(rest);
        fs::create_dir_all(mirror_file.parent().unwrap()).unwrap();
        fs::write(&mirror_file, &archive).unwrap();
        let mut official = catalog.clone();
        official[0].url = format!("https://github.com/{rest}");
        let mirror_url = format!("file://{}", mirror_root.display());
        let opts = InstallOptions {
            mode: ToolMode::Default,
            mirror: Some(&mirror_url),
        };
        let cache2 = temp_dir("mirror-cache");
        let installed = install_tool(&cache2, &official, "pixi@1.0.0", &opts).unwrap();
        assert_eq!(installed["alreadyInstalled"], false);

        // Mirror serving different bytes fails the same catalog digest check.
        fs::write(&mirror_file, b"tampered mirror archive").unwrap();
        let cache3 = temp_dir("mirror-bad-cache");
        let err = install_tool(&cache3, &official, "pixi@1.0.0", &opts).unwrap_err();
        assert_eq!(err.code(), "POLYORCH_TOOL_DIGEST_MISMATCH");
        assert_eq!(
            resolve_download_url("https://github.com/u/v", Some("https://m.example/")).unwrap(),
            "https://m.example/u/v"
        );

        // Unsafe archive entry (symlink / parent escape / setuid) is rejected.
        let symlink = tar_gz(&[("pixi", b"target", 0o777, b'2')]);
        let sym_cat = local_catalog("pixi", "2.0.0", &symlink, &src);
        let cache4 = temp_dir("unsafe-cache");
        let err = install_tool(
            &cache4,
            &sym_cat,
            "pixi@2.0.0",
            &offline_opts(ToolMode::Default),
        )
        .unwrap_err();
        assert_eq!(err.code(), "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY");
        let escape = tar_gz(&[("../escape", b"x", 0o644, b'0')]);
        let esc_cat = local_catalog("pixi", "2.1.0", &escape, &src);
        let err = install_tool(
            &cache4,
            &esc_cat,
            "pixi@2.1.0",
            &offline_opts(ToolMode::Default),
        )
        .unwrap_err();
        assert_eq!(err.code(), "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY");
    }

    #[test]
    fn frozen_and_locked_forbid_mutations_and_locks_are_bounded() {
        let cache = temp_dir("mode-cache");
        let src = temp_dir("mode-src");
        let archive = tar_gz(&[("pixi", b"#!/bin/sh\nexit 0\n", 0o755, b'0')]);
        let catalog = local_catalog("pixi", "1.0.0", &archive, &src);
        for mode in [ToolMode::Locked, ToolMode::Frozen] {
            let err =
                install_tool(&cache, &catalog, "pixi@1.0.0", &offline_opts(mode)).unwrap_err();
            assert_eq!(err.code(), "POLYORCH_TOOL_INSTALL_FORBIDDEN");
            assert_eq!(err.diagnostic.detail.unwrap()["mode"], mode.label());
        }
        assert_eq!(
            parse_spec("pixi@latest").unwrap_err().code(),
            "POLYORCH_USAGE_INVALID_ARGUMENT"
        );
        assert_eq!(
            find_entry(&catalog, "pixi", "9.9.9").unwrap_err().code(),
            "POLYORCH_TOOL_VERSION_MISMATCH"
        );

        // Cache permissions are normalized to private 0700; non-directory/symlink are rejected.
        let public = temp_dir("public-cache");
        fs::set_permissions(&public, fs::Permissions::from_mode(0o755)).unwrap();
        install_tool(
            &public,
            &catalog,
            "pixi@1.0.0",
            &offline_opts(ToolMode::Default),
        )
        .unwrap();
        assert_eq!(
            fs::metadata(&public).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let not_dir = temp_dir("not-dir").join("cache-file");
        fs::write(&not_dir, b"x").unwrap();
        let err = install_tool(
            &not_dir,
            &catalog,
            "pixi@1.0.0",
            &offline_opts(ToolMode::Default),
        )
        .unwrap_err();
        assert_eq!(err.code(), "POLYORCH_TOOL_CACHE_UNSAFE");
        let link_parent = temp_dir("link-parent");
        let link = link_parent.join("cache");
        std::os::unix::fs::symlink(&cache, &link).unwrap();
        let err = install_tool(
            &link,
            &catalog,
            "pixi@1.0.0",
            &offline_opts(ToolMode::Default),
        )
        .unwrap_err();
        assert_eq!(err.code(), "POLYORCH_TOOL_CACHE_UNSAFE");

        // Concurrent lock is rejected; stale lock file (dead pid) is recoverable.
        ensure_private_cache(&cache).unwrap();
        let tools = tools_dir(&cache);
        let lock = ToolLock::acquire(&tools).unwrap();
        let err = ToolLock::acquire(&tools).err().expect("locked");
        assert_eq!(err.code(), "POLYORCH_TOOL_CACHE_UNSAFE");
        drop(lock);
        fs::write(tools.join(".lock"), "pid=999999\n").unwrap();
        let lock2 = ToolLock::acquire(&tools).unwrap();
        let text = fs::read_to_string(tools.join(".lock")).unwrap();
        assert!(text.contains(&format!("pid={}", std::process::id())));
        drop(lock2);
        let installed = install_tool(
            &cache,
            &catalog,
            "pixi@1.0.0",
            &offline_opts(ToolMode::Default),
        )
        .unwrap();
        assert_eq!(installed["alreadyInstalled"], false);
        for mode in [ToolMode::Locked, ToolMode::Frozen] {
            assert_eq!(
                remove_tool(&cache, &catalog, "pixi@1.0.0", mode)
                    .unwrap_err()
                    .code(),
                "POLYORCH_TOOL_INSTALL_FORBIDDEN"
            );
        }
    }
    #[test]
    fn builtin_catalog_pixi_matches_pins_json() {
        let pins_path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ci/pins.json");
        let pins: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(pins_path).unwrap()).unwrap();
        let pin = &pins["pixi"];
        let catalog = builtin_catalog();
        let pixi = catalog
            .iter()
            .find(|entry| entry.name == "pixi")
            .expect("pixi catalog entry");
        assert_eq!(pixi.version, pin["version"].as_str().unwrap());
        assert_eq!(pixi.url, pin["url"].as_str().unwrap());
        assert_eq!(pixi.sha256, pin["sha256"].as_str().unwrap());
    }

    fn local_bundle_catalog(
        version: &str,
        repo_archive: &[u8],
        tool_bytes: &[u8],
        dir: &Path,
        tool_sha_override: Option<&str>,
    ) -> Vec<CatalogEntry> {
        let repo_path = dir.join(format!("vcpkg-{version}-repo.tar.gz"));
        let tool_path = dir.join(format!("vcpkg-{version}-tool"));
        fs::write(&repo_path, repo_archive).unwrap();
        fs::write(&tool_path, tool_bytes).unwrap();
        vec![CatalogEntry {
            name: "vcpkg".into(),
            version: version.into(),
            platform: TOOL_PLATFORM.into(),
            kind: CatalogKind::VcpkgBundle,
            url: format!("file://{}", repo_path.display()),
            sha256: hex_digest(repo_archive),
            tool_url: Some(format!("file://{}", tool_path.display())),
            tool_sha256: Some(
                tool_sha_override
                    .map(str::to_string)
                    .unwrap_or_else(|| hex_digest(tool_bytes)),
            ),
            ports_commit: Some("4a8137c3f270e790e83bf168ca4e7ddd3833e27e".into()),
            tool_version: Some("2026-11-30-43a535d19973ad34883828ded8ccac274e6905ed".into()),
        }]
    }

    fn bundle_repo_archive(commit: &str) -> Vec<u8> {
        tar_gz(&[
            (&format!("vcpkg-{commit}/.vcpkg-root"), b"", 0o644, b'0'),
            (
                &format!("vcpkg-{commit}/ports/demo/vcpkg.json"),
                b"{\"name\":\"demo\"}\n",
                0o644,
                b'0',
            ),
            (
                &format!("vcpkg-{commit}/scripts/bootstrap.sh"),
                b"#!/bin/sh\n",
                0o755,
                b'0',
            ),
            (
                &format!("vcpkg-{commit}/triplets/x64-linux.cmake"),
                b"set(VCPKG_TARGET_ARCHITECTURE x64)\n",
                0o644,
                b'0',
            ),
            (
                &format!("vcpkg-{commit}/versions/baseline.json"),
                b"{}\n",
                0o644,
                b'0',
            ),
        ])
    }

    #[test]
    fn tool_vcpkg_bundle_install_verify_remove_local_archive() {
        let cache = temp_dir("bundle-cache");
        let src = temp_dir("bundle-src");
        let commit = "4a8137c3f270e790e83bf168ca4e7ddd3833e27e";
        let repo_archive = bundle_repo_archive(commit);
        let tool_bytes = b"#!/bin/sh\necho fake-vcpkg\n";
        let catalog = local_bundle_catalog("2026-11-30", &repo_archive, tool_bytes, &src, None);
        let installed = install_tool(
            &cache,
            &catalog,
            "vcpkg@2026-11-30",
            &offline_opts(ToolMode::Default),
        )
        .unwrap();
        assert_eq!(installed["kind"], "bundle");
        assert_eq!(installed["name"], "vcpkg");
        assert_eq!(installed["version"], "2026-11-30");
        assert_eq!(installed["root"], "root");
        assert_eq!(installed["executable"], "root/vcpkg");
        assert_eq!(installed["executableSha256"], hex_digest(tool_bytes));
        assert_eq!(installed["catalogSha256"], hex_digest(&repo_archive));
        assert!(installed["rootDigest"]
            .as_str()
            .unwrap()
            .starts_with("sha256:"));
        assert_eq!(installed["portsCommit"], commit);
        assert_eq!(
            installed["toolUrl"],
            format!("file://{}", src.join("vcpkg-2026-11-30-tool").display())
        );
        assert_eq!(installed["alreadyInstalled"], false);

        let dir = cache.join("tools/vcpkg-2026-11-30-linux-x64");
        assert!(dir.join("root/.vcpkg-root").is_file());
        assert!(dir.join("root/ports/demo/vcpkg.json").is_file());
        assert!(dir.join("root/scripts/bootstrap.sh").is_file());
        assert_eq!(
            fs::metadata(dir.join("root/vcpkg"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o755
        );
        assert_eq!(
            fs::metadata(dir.join("tool.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );

        let listed = list_tools(&cache, &catalog).unwrap();
        let installed_list = listed["installed"].as_array().unwrap();
        assert_eq!(installed_list.len(), 1);
        assert_eq!(installed_list[0]["kind"], "bundle");
        assert_eq!(installed_list[0]["root"], "root");
        assert_eq!(installed_list[0]["portsCommit"], commit);
        assert_eq!(installed_list[0]["toolUrl"], installed["toolUrl"]);
        assert_eq!(listed["catalog"][0]["kind"], "bundle");
        assert_eq!(listed["catalog"][0]["portsCommit"], commit);

        // Offline verify works after source artifacts disappear.
        fs::remove_file(src.join("vcpkg-2026-11-30-repo.tar.gz")).unwrap();
        fs::remove_file(src.join("vcpkg-2026-11-30-tool")).unwrap();
        let verified = verify_tools(&cache, &catalog, Some("vcpkg@2026-11-30")).unwrap();
        let item = &verified["verified"][0];
        assert_eq!(item["kind"], "bundle");
        assert_eq!(item["root"], "root");
        assert_eq!(item["executable"], "root/vcpkg");
        assert_eq!(item["executableSha256"], hex_digest(tool_bytes));
        assert_eq!(item["catalogSha256"], hex_digest(&repo_archive));
        assert_eq!(item["portsCommit"], commit);

        // Missing root marker fails offline verify.
        fs::remove_file(dir.join("root/.vcpkg-root")).unwrap();
        assert_eq!(
            verify_tools(&cache, &catalog, None).unwrap_err().code(),
            "POLYORCH_TOOL_MISSING"
        );
        fs::write(dir.join("root/.vcpkg-root"), b"").unwrap();

        // Tampered cached ports snapshot fails offline reverify.
        let ports_file = dir.join("root/ports/demo/vcpkg.json");
        let ports_before = fs::read(&ports_file).unwrap();
        fs::write(&ports_file, b"{\"name\":\"tampered\"}\n").unwrap();
        assert_eq!(
            verify_tools(&cache, &catalog, None).unwrap_err().code(),
            "POLYORCH_TOOL_DIGEST_MISMATCH"
        );
        fs::write(&ports_file, ports_before).unwrap();

        // Tampered cached executable fails offline reverify.
        fs::write(dir.join("root/vcpkg"), b"#!/bin/sh\necho tampered\n").unwrap();
        assert_eq!(
            verify_tools(&cache, &catalog, None).unwrap_err().code(),
            "POLYORCH_TOOL_DIGEST_MISMATCH"
        );
        assert_eq!(
            install_tool(
                &cache,
                &catalog,
                "vcpkg@2026-11-30",
                &offline_opts(ToolMode::Default)
            )
            .unwrap_err()
            .code(),
            "POLYORCH_TOOL_DIGEST_MISMATCH"
        );

        let removed = remove_tool(&cache, &catalog, "vcpkg@2026-11-30", ToolMode::Default).unwrap();
        assert_eq!(removed["removed"], true);
        assert_eq!(removed["kind"], "bundle");
        assert!(!dir.exists());
        assert_eq!(
            verify_tools(&cache, &catalog, Some("vcpkg@2026-11-30"))
                .unwrap_err()
                .code(),
            "POLYORCH_TOOL_MISSING"
        );
    }

    #[test]
    fn tool_vcpkg_bundle_rejects_bad_digest_and_unsafe_entries() {
        let commit = "4a8137c3f270e790e83bf168ca4e7ddd3833e27e";
        let repo_archive = bundle_repo_archive(commit);
        let tool_bytes = b"#!/bin/sh\necho fake-vcpkg\n";

        // Bad tool digest leaves no install or temp artifacts.
        let cache = temp_dir("bundle-bad-tool");
        let src = temp_dir("bundle-bad-tool-src");
        let bad_tool = local_bundle_catalog(
            "2026-11-30",
            &repo_archive,
            tool_bytes,
            &src,
            Some(&"0".repeat(64)),
        );
        assert_eq!(
            install_tool(
                &cache,
                &bad_tool,
                "vcpkg@2026-11-30",
                &offline_opts(ToolMode::Default)
            )
            .unwrap_err()
            .code(),
            "POLYORCH_TOOL_DIGEST_MISMATCH"
        );
        assert!(!cache.join("tools/vcpkg-2026-11-30-linux-x64").exists());
        if cache.join("tools").is_dir() {
            let leftovers: Vec<_> = fs::read_dir(cache.join("tools"))
                .unwrap()
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n != ".lock")
                .collect();
            assert!(leftovers.is_empty(), "leftovers: {leftovers:?}");
        }

        // Bad repo snapshot digest.
        let cache2 = temp_dir("bundle-bad-repo");
        let src2 = temp_dir("bundle-bad-repo-src");
        let mut bad_repo =
            local_bundle_catalog("2026-11-30", &repo_archive, tool_bytes, &src2, None);
        bad_repo[0].sha256 = "0".repeat(64);
        assert_eq!(
            install_tool(
                &cache2,
                &bad_repo,
                "vcpkg@2026-11-30",
                &offline_opts(ToolMode::Default)
            )
            .unwrap_err()
            .code(),
            "POLYORCH_TOOL_DIGEST_MISMATCH"
        );
        assert!(!cache2.join("tools/vcpkg-2026-11-30-linux-x64").exists());

        // Unsafe symlink entry in the repo snapshot.
        let symlink_archive = tar_gz(&[
            (&format!("vcpkg-{commit}/.vcpkg-root"), b"", 0o644, b'0'),
            (
                &format!("vcpkg-{commit}/ports/evil"),
                b"target",
                0o777,
                b'2',
            ),
        ]);
        let cache3 = temp_dir("bundle-symlink");
        let src3 = temp_dir("bundle-symlink-src");
        let symlink_catalog =
            local_bundle_catalog("2026-11-30", &symlink_archive, tool_bytes, &src3, None);
        assert_eq!(
            install_tool(
                &cache3,
                &symlink_catalog,
                "vcpkg@2026-11-30",
                &offline_opts(ToolMode::Default)
            )
            .unwrap_err()
            .code(),
            "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY"
        );
        assert!(!cache3.join("tools/vcpkg-2026-11-30-linux-x64").exists());

        // Path escape entry in the repo snapshot.
        let escape_archive = tar_gz(&[
            (&format!("vcpkg-{commit}/.vcpkg-root"), b"", 0o644, b'0'),
            ("../escape.txt", b"bad\n", 0o644, b'0'),
        ]);
        let cache4 = temp_dir("bundle-escape");
        let src4 = temp_dir("bundle-escape-src");
        let escape_catalog =
            local_bundle_catalog("2026-11-30", &escape_archive, tool_bytes, &src4, None);
        assert_eq!(
            install_tool(
                &cache4,
                &escape_catalog,
                "vcpkg@2026-11-30",
                &offline_opts(ToolMode::Default)
            )
            .unwrap_err()
            .code(),
            "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY"
        );
        assert!(!cache4.join("tools/vcpkg-2026-11-30-linux-x64").exists());

        // Missing root marker in the repo snapshot.
        let no_root_archive = tar_gz(&[(
            &format!("vcpkg-{commit}/ports/demo/vcpkg.json"),
            b"{}\n",
            0o644,
            b'0',
        )]);
        let cache5 = temp_dir("bundle-no-root");
        let src5 = temp_dir("bundle-no-root-src");
        let no_root_catalog =
            local_bundle_catalog("2026-11-30", &no_root_archive, tool_bytes, &src5, None);
        assert_eq!(
            install_tool(
                &cache5,
                &no_root_catalog,
                "vcpkg@2026-11-30",
                &offline_opts(ToolMode::Default)
            )
            .unwrap_err()
            .code(),
            "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY"
        );
        assert!(!cache5.join("tools/vcpkg-2026-11-30-linux-x64").exists());
    }

    #[test]
    fn builtin_catalog_vcpkg_bundle_matches_pins() {
        let catalog = builtin_catalog();
        let entry = catalog
            .iter()
            .find(|e| e.name == "vcpkg")
            .expect("vcpkg catalog entry");
        assert_eq!(entry.version, "2026-11-30");
        assert_eq!(entry.platform, "linux-x64");
        assert_eq!(entry.kind, CatalogKind::VcpkgBundle);
        assert_eq!(entry.sha256.len(), 64);
        assert_eq!(
            entry.ports_commit.as_deref(),
            Some("4a8137c3f270e790e83bf168ca4e7ddd3833e27e")
        );
        let tool_url = entry.tool_url.as_deref().unwrap();
        assert!(tool_url
            .starts_with("https://github.com/microsoft/vcpkg-tool/releases/download/2026-11-30/"));
        assert_eq!(
            entry.tool_sha256.as_deref(),
            Some("3a5511d35669995261b4e9befe2a947d0f30633b5cd7f316cdbe27d21aff7d81")
        );
        assert!(entry
            .tool_version
            .as_deref()
            .is_some_and(|v| v.starts_with("2026-11-30-")));
        assert!(entry
            .url
            .starts_with("https://github.com/microsoft/vcpkg/archive/"));
        assert!(!entry.url.contains("latest"));
        assert!(!tool_url.contains("latest"));
        assert!(!entry.version.contains("latest"));

        let pins_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ci/pins.json");
        let pins: Value = serde_json::from_str(&fs::read_to_string(pins_path).unwrap()).unwrap();
        let pin = &pins["vcpkg"];
        assert_eq!(pin["version"], entry.version);
        assert_eq!(pin["repoUrl"], entry.url);
        assert_eq!(pin["repoSha256"], entry.sha256);
        assert_eq!(pin["portsCommit"], entry.ports_commit.as_deref().unwrap());
        assert_eq!(pin["toolUrl"], tool_url);
        assert_eq!(pin["toolSha256"], entry.tool_sha256.as_deref().unwrap());
        assert_eq!(pin["toolVersion"], entry.tool_version.as_deref().unwrap());
    }
}
