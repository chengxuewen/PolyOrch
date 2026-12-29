//! Transactional managed install destination lifecycle and ownership ledger.
//!
//! Only CMake and bundle installs call this module today. The ledger lives in
//! workspace-private local state; the installed tree contains no hidden marker.

use crate::diag::{Diagnostic, PolyError, Result};
use crate::digest::digest_bytes;
use crate::fs::{FileKind, FsRoot};
use crate::state_fs;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

pub const INSTALL_STATE_DIR: &str = ".polyorch/state/installs";
pub const INSTALL_JOURNAL_DIR: &str = ".polyorch/state/installs/journal";
pub const INSTALL_REPLACE_REQUIRED_CODE: &str = "POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED";
pub const INSTALL_REPLACE_REQUIRED_HELP: &str =
    "Owned unchanged prefixes are replaced automatically; in an interactive terminal confirm the prompt, or in non-interactive runs pass `--replace` or choose a new `--prefix`.";

const LEDGER_SCHEMA_VERSION: u32 = 1;
const MAX_LEDGER_BYTES: u64 = 16 * 1024 * 1024;
const MAX_TREE_FILE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_TREE_ENTRIES: usize = 1_000_000;
const MAX_DIAGNOSTIC_PATHS: usize = 50;

static NONCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallOwner {
    pub target: String,
    pub action: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallEntry {
    pub path: String,
    pub kind: String,
    pub digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallLedger {
    pub schema_version: u32,
    pub prefix: String,
    pub owner: InstallOwner,
    pub generation: String,
    pub tree_digest: String,
    pub entries: Vec<InstallEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallDestinationState {
    Absent,
    Empty,
    OwnedUnchanged {
        generation: String,
    },
    Modified {
        owner: Option<InstallOwner>,
        owner_mismatch: bool,
        missing: Vec<String>,
        extra: Vec<String>,
        modified: Vec<String>,
    },
    Foreign,
    NotDirectory,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallDestinationReport {
    pub prefix: String,
    pub state: InstallDestinationState,
    pub entry_count: usize,
}

impl InstallDestinationReport {
    pub fn needs_replace(&self) -> bool {
        matches!(
            self.state,
            InstallDestinationState::Modified { .. } | InstallDestinationState::Foreign
        )
    }

    pub fn replace_reason(&self) -> Option<&'static str> {
        match self.state {
            InstallDestinationState::Modified { .. } => Some("modified"),
            InstallDestinationState::Foreign => Some("foreign"),
            _ => None,
        }
    }

    pub fn mismatch_counts(&self) -> (usize, usize, usize, bool) {
        match &self.state {
            InstallDestinationState::Modified {
                owner_mismatch,
                missing,
                extra,
                modified,
                ..
            } => (missing.len(), extra.len(), modified.len(), *owner_mismatch),
            InstallDestinationState::Foreign => (0, self.entry_count, 0, false),
            _ => (0, 0, 0, false),
        }
    }

    pub fn summary(&self) -> String {
        match &self.state {
            InstallDestinationState::Absent => "absent".into(),
            InstallDestinationState::Empty => "empty".into(),
            InstallDestinationState::OwnedUnchanged { .. } => "owned and unchanged".into(),
            InstallDestinationState::NotDirectory => "not a regular directory".into(),
            InstallDestinationState::Foreign => {
                format!(
                    "foreign non-empty destination ({} entries)",
                    self.entry_count
                )
            }
            InstallDestinationState::Modified {
                owner_mismatch,
                missing,
                extra,
                modified,
                ..
            } => {
                let mut parts = Vec::new();
                if *owner_mismatch {
                    parts.push("ownership metadata mismatch".to_string());
                }
                if !missing.is_empty() {
                    parts.push(format!("{} missing", missing.len()));
                }
                if !extra.is_empty() {
                    parts.push(format!("{} extra", extra.len()));
                }
                if !modified.is_empty() {
                    parts.push(format!("{} modified", modified.len()));
                }
                if parts.is_empty() {
                    "modified destination".into()
                } else {
                    parts.join(", ")
                }
            }
        }
    }

    pub fn diagnostic_detail(&self) -> Value {
        let mut detail = json!({
            "prefix": self.prefix,
            "reason": self.replace_reason().unwrap_or("modified"),
            "summary": self.summary(),
        });
        match &self.state {
            InstallDestinationState::Modified {
                owner_mismatch,
                missing,
                extra,
                modified,
                ..
            } => {
                detail["mismatch"] = json!({
                    "ownerMismatch": owner_mismatch,
                    "missing": missing.iter().take(MAX_DIAGNOSTIC_PATHS).collect::<Vec<_>>(),
                    "extra": extra.iter().take(MAX_DIAGNOSTIC_PATHS).collect::<Vec<_>>(),
                    "modified": modified.iter().take(MAX_DIAGNOSTIC_PATHS).collect::<Vec<_>>(),
                    "missingCount": missing.len(),
                    "extraCount": extra.len(),
                    "modifiedCount": modified.len(),
                });
            }
            InstallDestinationState::Foreign => {
                detail["mismatch"] = json!({
                    "ownerMismatch": true,
                    "missing": [],
                    "extra": [],
                    "modified": [],
                    "extraCount": self.entry_count,
                });
            }
            _ => {}
        }
        detail
    }

    pub fn replace_required_diagnostic(&self) -> Diagnostic {
        Diagnostic::error(
            INSTALL_REPLACE_REQUIRED_CODE,
            format!(
                "install destination `{}` requires confirmation before replacement ({})",
                self.prefix,
                self.summary()
            ),
        )
        .with_help(INSTALL_REPLACE_REQUIRED_HELP)
        .with_detail(self.diagnostic_detail())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallApplyReport {
    pub prefix: String,
    pub replaced: bool,
    pub generation: String,
    pub tree_digest: String,
    pub entries: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallApplyOutcome {
    Applied(InstallApplyReport),
    ReplaceRequired(InstallDestinationReport),
    NotDirectory(InstallDestinationReport),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstallTxJournal {
    schema_version: u32,
    key: String,
    prefix: String,
    staging: String,
    backup: Option<String>,
    had_existing: bool,
    owner: InstallOwner,
    generation: String,
    tree_digest: String,
    phase: String,
    old_ledger: Option<Value>,
}

fn validation_error(message: impl Into<String>) -> PolyError {
    PolyError::validation(Diagnostic::error(
        "POLYORCH_LOCAL_STATE_UNSAFE_PATH",
        message.into(),
    ))
}

fn normalize_prefix(prefix_rel: &str) -> Result<String> {
    let comps = crate::fs::validate_rel_path(prefix_rel)?;
    if comps.is_empty() {
        return Err(PolyError::validation(Diagnostic::error(
            "POLYORCH_CONFIG_INVALID_PATH",
            "install prefix must name an entry below the workspace root",
        )));
    }
    Ok(comps.join("/"))
}

fn install_key(prefix: &str) -> String {
    let digest = digest_bytes(prefix.as_bytes());
    digest
        .strip_prefix("sha256:")
        .unwrap_or(&digest)
        .to_string()
}

fn ledger_rel(prefix: &str) -> String {
    format!("{INSTALL_STATE_DIR}/{}.json", install_key(prefix))
}

fn journal_rel(key: &str) -> String {
    format!("{INSTALL_JOURNAL_DIR}/{key}.json")
}

fn path_exists(root: &Path, rel: &str) -> Result<bool> {
    state_fs::check_no_symlink(root, rel)?;
    match fs::symlink_metadata(root.join(rel)) {
        Ok(meta) if meta.file_type().is_symlink() => Err(validation_error(format!(
            "install state path `{rel}` must not be a symlink"
        ))),
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(PolyError::io(format!("stat `{rel}`"), &error)),
    }
}

fn remove_path(root: &Path, rel: &str) -> Result<()> {
    if !path_exists(root, rel)? {
        return Ok(());
    }
    let meta = fs::symlink_metadata(root.join(rel))
        .map_err(|error| PolyError::io(format!("stat `{rel}`"), &error))?;
    if meta.file_type().is_symlink() {
        return Err(validation_error(format!(
            "install state path `{rel}` must not be a symlink"
        )));
    }
    if meta.is_dir() {
        state_fs::remove_dir_all(root, rel)
    } else {
        state_fs::remove_file_if_exists(root, rel)
    }
}

fn next_nonce() -> u64 {
    NONCE.fetch_add(1, Ordering::SeqCst)
}

fn unique_suffix() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{}-{nanos}-{}", std::process::id(), next_nonce())
}

fn collect_tree_entries(
    fs_root: &FsRoot,
    base: &str,
    rel: &str,
    out: &mut Vec<InstallEntry>,
) -> Result<()> {
    let fs_rel = if rel.is_empty() {
        base.to_string()
    } else {
        format!("{base}/{rel}")
    };
    let listing = fs_root.read_dir_strict(&fs_rel, MAX_TREE_ENTRIES)?;
    if listing.truncated {
        return Err(validation_error(format!(
            "installed tree `{base}` exceeds the ledger entry limit"
        )));
    }
    for entry in listing.entries {
        if !entry.name_is_utf8 {
            return Err(validation_error(format!(
                "installed tree `{base}` contains a non-UTF-8 entry name"
            )));
        }
        let child_rel = if rel.is_empty() {
            entry.name.clone()
        } else {
            format!("{rel}/{}", entry.name)
        };
        let child_fs = format!("{base}/{child_rel}");
        if out.len() >= MAX_TREE_ENTRIES {
            return Err(validation_error(format!(
                "installed tree `{base}` exceeds the ledger entry limit"
            )));
        }
        match entry.kind {
            FileKind::Dir => {
                out.push(InstallEntry {
                    path: child_rel.clone(),
                    kind: "dir".into(),
                    digest: String::new(),
                });
                collect_tree_entries(fs_root, base, &child_rel, out)?;
            }
            FileKind::File => {
                let bounded = fs_root.read_file_bounded(&child_fs, MAX_TREE_FILE_BYTES)?;
                if bounded.truncated {
                    return Err(validation_error(format!(
                        "installed file `{child_fs}` exceeds the digest size limit"
                    )));
                }
                out.push(InstallEntry {
                    path: child_rel,
                    kind: "file".into(),
                    digest: digest_bytes(&bounded.bytes),
                });
            }
            FileKind::Symlink => {
                let target = fs_root.read_symlink_strict(&child_fs)?;
                out.push(InstallEntry {
                    path: child_rel,
                    kind: "symlink".into(),
                    digest: digest_bytes(&target),
                });
            }
            FileKind::Other => {
                return Err(validation_error(format!(
                    "installed tree `{base}` contains an unsupported file type"
                )));
            }
        }
    }
    Ok(())
}

fn tree_manifest(root: &Path, rel: &str) -> Result<(Vec<InstallEntry>, String)> {
    let fs_root = FsRoot::open(root)?;
    let mut entries = Vec::new();
    collect_tree_entries(&fs_root, rel, "", &mut entries)?;
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    let mut canonical = String::new();
    for entry in &entries {
        canonical.push_str(&entry.path);
        canonical.push('\0');
        canonical.push_str(&entry.kind);
        canonical.push('\0');
        canonical.push_str(&entry.digest);
        canonical.push('\n');
    }
    Ok((entries, digest_bytes(canonical.as_bytes())))
}

fn read_ledger(root: &Path, prefix: &str) -> Result<Option<Option<InstallLedger>>> {
    let rel = ledger_rel(prefix);
    let bytes = match state_fs::read_checked_private_file(root, &rel, MAX_LEDGER_BYTES) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Ok(None),
        Err(error) => return Err(error),
    };
    let parsed = match serde_json::from_slice::<InstallLedger>(&bytes) {
        Ok(ledger) if ledger.schema_version == LEDGER_SCHEMA_VERSION && ledger.prefix == prefix => {
            Some(ledger)
        }
        _ => None,
    };
    Ok(Some(parsed))
}

fn write_ledger(root: &Path, ledger: &InstallLedger) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(ledger)
        .map_err(|error| validation_error(format!("cannot serialize install ledger: {error}")))?;
    bytes.push(b'\n');
    state_fs::write_private_file(root, &ledger_rel(&ledger.prefix), &bytes)
}

fn read_old_ledger_value(root: &Path, prefix: &str) -> Result<Option<Value>> {
    let rel = ledger_rel(prefix);
    match state_fs::read_checked_private_file(root, &rel, MAX_LEDGER_BYTES) {
        Ok(Some(bytes)) => Ok(serde_json::from_slice(&bytes).ok()),
        Ok(None) => Ok(None),
        Err(error) if error.code() == state_fs::UNSAFE_PATH_CODE => Err(error),
        Err(_) => Ok(None),
    }
}

pub fn inspect_install_destination(
    root: &Path,
    prefix_rel: &str,
    owner: &InstallOwner,
) -> Result<InstallDestinationReport> {
    let prefix = normalize_prefix(prefix_rel)?;
    state_fs::check_no_symlink(root, &prefix)?;
    let fs_root = FsRoot::open(root)?;
    let stat = match fs_root.stat_strict(&prefix) {
        Ok(stat) => stat,
        Err(error)
            if error
                .diagnostic
                .message
                .to_ascii_lowercase()
                .contains("no such file") =>
        {
            return Ok(InstallDestinationReport {
                prefix,
                state: InstallDestinationState::Absent,
                entry_count: 0,
            });
        }
        Err(error) => return Err(error),
    };
    if stat.kind != FileKind::Dir {
        return Ok(InstallDestinationReport {
            prefix,
            state: InstallDestinationState::NotDirectory,
            entry_count: 0,
        });
    }
    let listing = fs_root.read_dir_strict(&prefix, 1)?;
    if listing.entries.is_empty() {
        return Ok(InstallDestinationReport {
            prefix,
            state: InstallDestinationState::Empty,
            entry_count: 0,
        });
    }
    let (entries, _digest) = tree_manifest(root, &prefix)?;
    let entry_count = entries.len();
    let Some(ledger_read) = read_ledger(root, &prefix)? else {
        return Ok(InstallDestinationReport {
            prefix,
            state: InstallDestinationState::Foreign,
            entry_count,
        });
    };
    let Some(ledger) = ledger_read else {
        return Ok(InstallDestinationReport {
            prefix,
            state: InstallDestinationState::Modified {
                owner: None,
                owner_mismatch: true,
                missing: Vec::new(),
                extra: Vec::new(),
                modified: Vec::new(),
            },
            entry_count,
        });
    };
    let owner_mismatch = ledger.owner != *owner;
    let actual: std::collections::BTreeMap<&str, &InstallEntry> = entries
        .iter()
        .map(|entry| (entry.path.as_str(), entry))
        .collect();
    let expected: std::collections::BTreeMap<&str, &InstallEntry> = ledger
        .entries
        .iter()
        .map(|entry| (entry.path.as_str(), entry))
        .collect();
    let missing: Vec<String> = expected
        .keys()
        .filter(|path| !actual.contains_key(**path))
        .map(|path| (*path).to_string())
        .collect();
    let extra: Vec<String> = actual
        .keys()
        .filter(|path| !expected.contains_key(**path))
        .map(|path| (*path).to_string())
        .collect();
    let modified: Vec<String> = actual
        .iter()
        .filter_map(|(path, actual_entry)| {
            expected.get(path).and_then(|expected_entry| {
                (actual_entry.kind != expected_entry.kind
                    || actual_entry.digest != expected_entry.digest)
                    .then(|| (*path).to_string())
            })
        })
        .collect();
    if owner_mismatch || !missing.is_empty() || !extra.is_empty() || !modified.is_empty() {
        return Ok(InstallDestinationReport {
            prefix,
            state: InstallDestinationState::Modified {
                owner: Some(ledger.owner),
                owner_mismatch,
                missing,
                extra,
                modified,
            },
            entry_count,
        });
    }
    Ok(InstallDestinationReport {
        prefix,
        state: InstallDestinationState::OwnedUnchanged {
            generation: ledger.generation,
        },
        entry_count,
    })
}

fn write_journal(root: &Path, journal: &InstallTxJournal) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(journal)
        .map_err(|error| validation_error(format!("cannot serialize install journal: {error}")))?;
    bytes.push(b'\n');
    state_fs::write_private_file(root, &journal_rel(&journal.key), &bytes)
}

fn ordered_scaffold_dirs(root: &Path, rel: &str) -> Result<()> {
    state_fs::ensure_private_dir(root, ".polyorch/.tmp")?;
    state_fs::ensure_private_dir(root, ".polyorch/state")?;
    state_fs::ensure_private_dir(root, INSTALL_STATE_DIR)?;
    state_fs::ensure_private_dir(root, INSTALL_JOURNAL_DIR)?;
    if let Some((parent, _)) = rel.rsplit_once('/') {
        if !parent.is_empty() {
            state_fs::ensure_dir(root, parent)?;
        }
    }
    Ok(())
}

fn restore_ledger(root: &Path, prefix: &str, old_ledger: &Option<Value>) -> Result<()> {
    match old_ledger {
        Some(value) => {
            let mut bytes = serde_json::to_vec_pretty(value).map_err(|error| {
                validation_error(format!("cannot serialize old install ledger: {error}"))
            })?;
            bytes.push(b'\n');
            state_fs::write_private_file(root, &ledger_rel(prefix), &bytes)
        }
        None => state_fs::remove_file_if_exists(root, &ledger_rel(prefix)),
    }
}

fn rollback_journal(root: &Path, journal: &InstallTxJournal) -> Result<()> {
    if let Some(backup) = &journal.backup {
        if path_exists(root, backup)? {
            if path_exists(root, &journal.prefix)? {
                remove_path(root, &journal.prefix)?;
            }
            state_fs::rename(root, backup, &journal.prefix)?;
        }
    } else if !journal.had_existing && path_exists(root, &journal.prefix)? {
        remove_path(root, &journal.prefix)?;
    }
    restore_ledger(root, &journal.prefix, &journal.old_ledger)?;
    if path_exists(root, &journal.staging)? {
        remove_path(root, &journal.staging)?;
    }
    state_fs::remove_file_if_exists(root, &journal_rel(&journal.key))?;
    Ok(())
}

fn recover_commit(
    root: &Path,
    journal: &InstallTxJournal,
    entries: Vec<InstallEntry>,
) -> Result<()> {
    let ledger = InstallLedger {
        schema_version: LEDGER_SCHEMA_VERSION,
        prefix: journal.prefix.clone(),
        owner: journal.owner.clone(),
        generation: journal.generation.clone(),
        tree_digest: journal.tree_digest.clone(),
        entries,
    };
    write_ledger(root, &ledger)?;
    if let Some(backup) = &journal.backup {
        if path_exists(root, backup)? {
            remove_path(root, backup)?;
        }
    }
    if path_exists(root, &journal.staging)? {
        remove_path(root, &journal.staging)?;
    }
    state_fs::remove_file_if_exists(root, &journal_rel(&journal.key))?;
    Ok(())
}

fn read_journal(root: &Path, rel: &str) -> Result<InstallTxJournal> {
    let bytes =
        state_fs::read_checked_private_file(root, rel, MAX_LEDGER_BYTES)?.ok_or_else(|| {
            validation_error(format!(
                "install journal `{rel}` disappeared during recovery"
            ))
        })?;
    serde_json::from_slice::<InstallTxJournal>(&bytes)
        .map_err(|error| validation_error(format!("install journal `{rel}` is invalid: {error}")))
}

pub fn recover_pending_install_transactions(root: &Path) -> Result<usize> {
    if !path_exists(root, INSTALL_JOURNAL_DIR)? {
        return Ok(0);
    }
    state_fs::check_no_symlink(root, INSTALL_JOURNAL_DIR)?;
    let fs_root = FsRoot::open(root)?;
    let stat = fs_root.stat_strict(INSTALL_JOURNAL_DIR)?;
    if stat.kind != FileKind::Dir {
        return Err(validation_error(format!(
            "install journal path `{INSTALL_JOURNAL_DIR}` is not a directory"
        )));
    }
    let listing = fs_root.read_dir_strict(INSTALL_JOURNAL_DIR, MAX_TREE_ENTRIES)?;
    let mut names: Vec<String> = listing
        .entries
        .into_iter()
        .filter(|entry| entry.kind == FileKind::File && entry.name.ends_with(".json"))
        .map(|entry| entry.name)
        .collect();
    names.sort();
    let mut recovered = 0usize;
    for name in names {
        let rel = format!("{INSTALL_JOURNAL_DIR}/{name}");
        let journal = read_journal(root, &rel)?;
        // Reject path traversal or forged journal paths before touching state.
        let prefix = normalize_prefix(&journal.prefix)?;
        if prefix != journal.prefix {
            return Err(validation_error("install journal prefix is not normalized"));
        }
        if journal.schema_version != LEDGER_SCHEMA_VERSION {
            return Err(validation_error(format!(
                "install journal `{rel}` has unsupported schemaVersion"
            )));
        }
        let committed = if path_exists(root, &journal.prefix)? {
            let (entries, digest) = tree_manifest(root, &journal.prefix)?;
            if digest == journal.tree_digest {
                recover_commit(root, &journal, entries)?;
                true
            } else {
                false
            }
        } else {
            false
        };
        if !committed {
            rollback_journal(root, &journal)?;
        }
        recovered += 1;
    }
    Ok(recovered)
}

pub fn apply_install_transaction(
    root: &Path,
    staging_rel: &str,
    prefix_rel: &str,
    owner: &InstallOwner,
    replace: bool,
    remove_staging: bool,
) -> Result<InstallApplyOutcome> {
    let prefix = normalize_prefix(prefix_rel)?;
    let staging = normalize_prefix(staging_rel)?;
    state_fs::check_no_symlink(root, &staging)?;
    let fs_root = FsRoot::open(root)?;
    let staging_stat = fs_root.stat_strict(&staging).map_err(|error| {
        PolyError::validation(Diagnostic::error(
            "POLYORCH_TASK_COPY_FAILED",
            format!(
                "install staging `{staging}` is missing or inaccessible: {}",
                error.diagnostic.message
            ),
        ))
    })?;
    if staging_stat.kind != FileKind::Dir {
        return Err(PolyError::validation(Diagnostic::error(
            "POLYORCH_TASK_COPY_FAILED",
            format!("install staging `{staging}` is not a directory"),
        )));
    }

    recover_pending_install_transactions(root)?;
    let report = inspect_install_destination(root, &prefix, owner)?;
    match &report.state {
        InstallDestinationState::NotDirectory => {
            return Ok(InstallApplyOutcome::NotDirectory(report));
        }
        InstallDestinationState::Modified { .. } | InstallDestinationState::Foreign if !replace => {
            return Ok(InstallApplyOutcome::ReplaceRequired(report));
        }
        _ => {}
    }

    ordered_scaffold_dirs(root, &prefix)?;
    let key = install_key(&prefix);
    let suffix = unique_suffix();
    let temp_rel = format!(".polyorch/.tmp/install-new-{key}-{suffix}");
    let backup_rel = format!(".polyorch/.tmp/install-backup-{key}-{suffix}");
    let had_existing = !matches!(report.state, InstallDestinationState::Absent);
    let backup = had_existing.then(|| backup_rel.clone());

    state_fs::copy_tree(root, &staging, &temp_rel, false)?;
    let (entries, tree_digest) = match tree_manifest(root, &temp_rel) {
        Ok(value) => value,
        Err(error) => {
            let _ = remove_path(root, &temp_rel);
            return Err(error);
        }
    };
    let old_ledger = match read_old_ledger_value(root, &prefix) {
        Ok(value) => value,
        Err(error) => {
            let _ = remove_path(root, &temp_rel);
            return Err(error);
        }
    };
    let generation = format!("g-{suffix}");
    let mut journal = InstallTxJournal {
        schema_version: LEDGER_SCHEMA_VERSION,
        key: key.clone(),
        prefix: prefix.clone(),
        staging: temp_rel.clone(),
        backup: backup.clone(),
        had_existing,
        owner: owner.clone(),
        generation: generation.clone(),
        tree_digest: tree_digest.clone(),
        phase: "prepared".into(),
        old_ledger,
    };
    if let Err(error) = write_journal(root, &journal) {
        let _ = remove_path(root, &temp_rel);
        return Err(error);
    }
    let fail_and_rollback = |journal: &mut InstallTxJournal, error: PolyError| {
        let _ = rollback_journal(root, journal);
        Err(error)
    };
    if let Some(backup_rel) = &backup {
        journal.phase = "backing-up".into();
        if let Err(error) = write_journal(root, &journal) {
            return fail_and_rollback(&mut journal, error);
        }
        if let Err(error) = state_fs::rename(root, &prefix, backup_rel) {
            return fail_and_rollback(&mut journal, error);
        }
    }
    journal.phase = "new-installed".into();
    if let Err(error) = write_journal(root, &journal) {
        return fail_and_rollback(&mut journal, error);
    }
    if let Err(error) = state_fs::rename(root, &temp_rel, &prefix) {
        return fail_and_rollback(&mut journal, error);
    }
    let ledger = InstallLedger {
        schema_version: LEDGER_SCHEMA_VERSION,
        prefix: prefix.clone(),
        owner: owner.clone(),
        generation: generation.clone(),
        tree_digest: tree_digest.clone(),
        entries,
    };
    if let Err(error) = write_ledger(root, &ledger) {
        return fail_and_rollback(&mut journal, error);
    }
    journal.phase = "committed".into();
    // Ledger + prefix are committed; recovery can finish cleanup.
    write_journal(root, &journal)?;
    if let Some(backup_rel) = &backup {
        if path_exists(root, backup_rel)? {
            remove_path(root, backup_rel)?;
        }
    }
    state_fs::remove_file_if_exists(root, &journal_rel(&key))?;
    if remove_staging && path_exists(root, &staging)? {
        let _ = remove_path(root, &staging);
    }
    Ok(InstallApplyOutcome::Applied(InstallApplyReport {
        prefix,
        replaced: !matches!(
            report.state,
            InstallDestinationState::Absent | InstallDestinationState::Empty
        ),
        generation,
        tree_digest,
        entries: ledger.entries.len(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn temp_ws(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "polyorch-install-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn owner() -> InstallOwner {
        InstallOwner {
            target: "cpp".into(),
            action: "install".into(),
        }
    }

    fn write_tree(root: &Path, rel: &str, files: &[(&str, &str)]) {
        let dir = root.join(rel);
        fs::create_dir_all(&dir).unwrap();
        for (name, bytes) in files {
            fs::write(dir.join(name), bytes).unwrap();
        }
    }

    fn make_staging(root: &Path, rel: &str, files: &[(&str, &str)]) {
        remove_path(root, rel).unwrap();
        write_tree(root, rel, files);
    }

    fn install(
        root: &Path,
        staging: &str,
        prefix: &str,
        replace: bool,
    ) -> (InstallApplyOutcome, Result<()>) {
        let outcome =
            apply_install_transaction(root, staging, prefix, &owner(), replace, false).unwrap();
        (outcome, Ok(()))
    }

    #[test]
    fn absent_install_writes_ledger_and_private_state() {
        let ws = temp_ws("absent");
        make_staging(&ws, "dist/pack", &[("a.txt", "one")]);
        let (outcome, _) = install(&ws, "dist/pack", "dist/install/cpp", false);
        let InstallApplyOutcome::Applied(report) = outcome else {
            panic!("expected applied: {outcome:?}");
        };
        assert!(!report.replaced);
        assert!(ws.join("dist/install/cpp/a.txt").is_file());
        let ledger = ledger_rel("dist/install/cpp");
        let meta = fs::metadata(ws.join(&ledger)).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        let dir_meta = fs::metadata(ws.join(INSTALL_STATE_DIR)).unwrap();
        assert_eq!(dir_meta.permissions().mode() & 0o777, 0o700);
        assert!(!ws.join("dist/install/cpp/.polyorch").exists());
        fs::remove_dir_all(&ws).ok();
    }

    #[test]
    fn owned_repeat_replaces_and_removes_stale_files() {
        let ws = temp_ws("repeat");
        make_staging(&ws, "dist/pack", &[("one.txt", "1"), ("stale.txt", "old")]);
        assert!(matches!(
            install(&ws, "dist/pack", "dist/install/cpp", false).0,
            InstallApplyOutcome::Applied(_)
        ));
        make_staging(&ws, "dist/pack", &[("one.txt", "2"), ("new.txt", "n")]);
        let (outcome, _) = install(&ws, "dist/pack", "dist/install/cpp", false);
        let InstallApplyOutcome::Applied(report) = outcome else {
            panic!("expected applied");
        };
        assert!(report.replaced);
        assert_eq!(
            fs::read_to_string(ws.join("dist/install/cpp/one.txt")).unwrap(),
            "2"
        );
        assert!(ws.join("dist/install/cpp/new.txt").is_file());
        assert!(!ws.join("dist/install/cpp/stale.txt").exists());
        let after = inspect_install_destination(&ws, "dist/install/cpp", &owner()).unwrap();
        assert!(matches!(
            after.state,
            InstallDestinationState::OwnedUnchanged { .. }
        ));
        fs::remove_dir_all(&ws).ok();
    }

    #[test]
    fn foreign_and_modified_require_replace_and_non_directory_is_distinct() {
        let ws = temp_ws("foreign");
        make_staging(&ws, "dist/pack", &[("one.txt", "1")]);
        fs::create_dir_all(ws.join("dist/install/cpp")).unwrap();
        fs::write(ws.join("dist/install/cpp/user.txt"), "u").unwrap();
        let foreign = inspect_install_destination(&ws, "dist/install/cpp", &owner()).unwrap();
        assert_eq!(foreign.replace_reason(), Some("foreign"));
        let outcome =
            apply_install_transaction(&ws, "dist/pack", "dist/install/cpp", &owner(), false, false)
                .unwrap();
        assert!(matches!(outcome, InstallApplyOutcome::ReplaceRequired(_)));
        assert_eq!(
            fs::read_to_string(ws.join("dist/install/cpp/user.txt")).unwrap(),
            "u"
        );

        assert!(matches!(
            apply_install_transaction(&ws, "dist/pack", "dist/install/cpp", &owner(), true, false,)
                .unwrap(),
            InstallApplyOutcome::Applied(_)
        ));
        // Modified owned tree.
        fs::write(ws.join("dist/install/cpp/one.txt"), "tampered").unwrap();
        fs::write(ws.join("dist/install/cpp/extra.txt"), "e").unwrap();
        let modified = inspect_install_destination(&ws, "dist/install/cpp", &owner()).unwrap();
        assert_eq!(modified.replace_reason(), Some("modified"));
        let (missing_n, extra_n, modified_n, _) = modified.mismatch_counts();
        assert_eq!((missing_n, extra_n, modified_n), (0, 1, 1));
        // Non-directory destination.
        fs::write(ws.join("plain-file"), "x").unwrap();
        let not_dir = inspect_install_destination(&ws, "plain-file", &owner()).unwrap();
        assert_eq!(not_dir.state, InstallDestinationState::NotDirectory);
        assert!(matches!(
            apply_install_transaction(&ws, "dist/pack", "plain-file", &owner(), true, false)
                .unwrap(),
            InstallApplyOutcome::NotDirectory(_)
        ));
        fs::remove_dir_all(&ws).ok();
    }

    #[test]
    fn recovery_restores_old_prefix_and_finishes_commit_window() {
        let ws = temp_ws("recover");
        make_staging(&ws, "dist/pack", &[("old.txt", "old")]);
        assert!(matches!(
            install(&ws, "dist/pack", "dist/install/cpp", false).0,
            InstallApplyOutcome::Applied(_)
        ));
        let old_digest = tree_manifest(&ws, "dist/install/cpp").unwrap().1;
        let key = install_key("dist/install/cpp");
        // Simulate crash after old prefix moved to backup and new staged.
        ordered_scaffold_dirs(&ws, "dist/install/cpp").unwrap();
        make_staging(
            &ws,
            ".polyorch/.tmp/install-new-test",
            &[("new.txt", "new")],
        );
        let (entries, new_digest) = tree_manifest(&ws, ".polyorch/.tmp/install-new-test").unwrap();
        let backup_rel = ".polyorch/.tmp/install-backup-test".to_string();
        state_fs::rename(&ws, "dist/install/cpp", &backup_rel).unwrap();
        let journal = InstallTxJournal {
            schema_version: 1,
            key: key.clone(),
            prefix: "dist/install/cpp".into(),
            staging: ".polyorch/.tmp/install-new-test".into(),
            backup: Some(backup_rel.clone()),
            had_existing: true,
            owner: owner(),
            generation: "g-crash".into(),
            tree_digest: new_digest.clone(),
            phase: "backing-up".into(),
            old_ledger: read_old_ledger_value(&ws, "dist/install/cpp").unwrap(),
        };
        write_journal(&ws, &journal).unwrap();
        assert_eq!(recover_pending_install_transactions(&ws).unwrap(), 1);
        assert!(ws.join("dist/install/cpp/old.txt").is_file());
        assert!(!ws.join(&backup_rel).exists());
        assert!(!ws.join(".polyorch/.tmp/install-new-test").exists());
        assert_eq!(
            tree_manifest(&ws, "dist/install/cpp").unwrap().1,
            old_digest
        );

        // Simulate crash after new tree installed but before backup cleanup.
        state_fs::rename(&ws, "dist/install/cpp", &backup_rel).unwrap();
        state_fs::rename(
            &ws,
            "dist/install/cpp",
            // restore old to rebuild a fresh prefix below
            ".polyorch/.tmp/unused",
        )
        .ok();
        fs::remove_dir_all(ws.join(&backup_rel)).ok();
        fs::remove_dir_all(ws.join(".polyorch/.tmp/unused")).ok();
        make_staging(
            &ws,
            ".polyorch/.tmp/install-new-commit",
            &[("new.txt", "new")],
        );
        let (entries_commit, digest_commit) =
            tree_manifest(&ws, ".polyorch/.tmp/install-new-commit").unwrap();
        fs::rename(
            ws.join(".polyorch/.tmp/install-new-commit"),
            ws.join("dist/install/cpp"),
        )
        .unwrap();
        let journal2 = InstallTxJournal {
            schema_version: 1,
            key,
            prefix: "dist/install/cpp".into(),
            staging: ".polyorch/.tmp/install-new-commit".into(),
            backup: None,
            had_existing: true,
            owner: owner(),
            generation: "g-commit".into(),
            tree_digest: digest_commit.clone(),
            phase: "new-installed".into(),
            old_ledger: None,
        };
        write_journal(&ws, &journal2).unwrap();
        assert_eq!(recover_pending_install_transactions(&ws).unwrap(), 1);
        let ledger = read_ledger(&ws, "dist/install/cpp")
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(ledger.generation, "g-commit");
        assert_eq!(ledger.tree_digest, digest_commit);
        assert_eq!(ledger.entries.len(), entries_commit.len());
        assert_eq!(
            inspect_install_destination(&ws, "dist/install/cpp", &owner())
                .unwrap()
                .state,
            InstallDestinationState::OwnedUnchanged {
                generation: "g-commit".into()
            }
        );
        let _ = entries;
        fs::remove_dir_all(&ws).ok();
    }

    #[test]
    fn ledger_rejects_unsafe_path_and_symlink_prefix() {
        let ws = temp_ws("unsafe");
        make_staging(&ws, "dist/pack", &[("a.txt", "a")]);
        assert!(matches!(
            install(&ws, "dist/pack", "dist/install/cpp", false).0,
            InstallApplyOutcome::Applied(_)
        ));
        let outside = temp_ws("unsafe-outside");
        fs::write(outside.join("keep"), "k").unwrap();
        let ledger = ledger_rel("dist/install/cpp");
        fs::remove_file(ws.join(&ledger)).unwrap();
        std::os::unix::fs::symlink(&outside, ws.join(".polyorch/state/installs/x")).ok();
        // Replace the install prefix with a symlink; inspection must fail closed.
        fs::remove_dir_all(ws.join("dist/install/cpp")).unwrap();
        std::os::unix::fs::symlink(&outside, ws.join("dist/install/cpp")).unwrap();
        let err = inspect_install_destination(&ws, "dist/install/cpp", &owner()).unwrap_err();
        assert_eq!(err.code(), state_fs::UNSAFE_PATH_CODE);
        assert_eq!(fs::read_to_string(outside.join("keep")).unwrap(), "k");
        fs::remove_dir_all(&ws).ok();
        fs::remove_dir_all(&outside).ok();
    }
}
