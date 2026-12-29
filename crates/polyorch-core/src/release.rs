//! Release guard using exact git porcelain-v2 status and origin markers.

use crate::diag::{Diagnostic, PolyError, Result};
use crate::glob::glob_match;
use crate::provenance::{Origin, RunMode};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const RELEASE_STATUS_ARGS: [&str; 5] = [
    "status",
    "--porcelain=v2",
    "-z",
    "--untracked-files=all",
    "--ignore-submodules=none",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusKind {
    Ordinary,
    Renamed,
    Unmerged,
    Untracked,
    Ignored,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitStatusEntry {
    pub kind: StatusKind,
    pub xy: String,
    pub sub: String,
    pub path: String,
    pub orig_path: Option<String>,
}

impl GitStatusEntry {
    pub fn is_untracked(&self) -> bool {
        self.kind == StatusKind::Untracked
    }

    pub fn submodule_changed(&self) -> bool {
        self.sub.starts_with('S') && self.sub.bytes().skip(1).any(|b| b != b'.')
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DevOverrideSource {
    Cli,
    Env,
    LocalFile,
}

/// Resolve dev override precedence: CLI `--source` > `POLYORCH_DEV_SOURCE` > `.polyorch.local.toml`.
pub fn resolve_dev_override(
    cli: Option<String>,
    env: Option<String>,
    local_file_present: bool,
) -> Option<(DevOverrideSource, String)> {
    if let Some(value) = cli.filter(|v| !v.is_empty()) {
        return Some((DevOverrideSource::Cli, value));
    }
    if let Some(value) = env.filter(|v| !v.is_empty()) {
        return Some((DevOverrideSource::Env, value));
    }
    if local_file_present {
        return Some((DevOverrideSource::LocalFile, ".polyorch.local.toml".into()));
    }
    None
}

/// Reject any active dev override under `--locked` or `--frozen`.
pub fn reject_dev_override_under_mode(
    dev_override: Option<&(DevOverrideSource, String)>,
    mode: RunMode,
) -> Result<()> {
    if dev_override.is_some() && matches!(mode, RunMode::Locked | RunMode::Frozen) {
        return Err(PolyError::validation(
            Diagnostic::error(
                "POLYORCH_FROZEN_DEV_OVERRIDE_REJECTED",
                "dev override is not allowed under --locked or --frozen",
            )
            .with_help("Unset --source/POLYORCH_DEV_SOURCE and remove .polyorch.local.toml."),
        ));
    }
    Ok(())
}

/// Release guard for one repository root.
#[derive(Clone, Debug)]
pub struct ReleaseGuard {
    repo_root: PathBuf,
    dev_override: Option<String>,
    protected_paths: Vec<String>,
}

impl ReleaseGuard {
    pub fn new(repo_root: impl Into<PathBuf>) -> Self {
        Self {
            repo_root: repo_root.into(),
            dev_override: None,
            protected_paths: vec![
                "polyorch.toml".into(),
                "polyorch.lock".into(),
                ".polyorch-version".into(),
            ],
        }
    }

    pub fn with_dev_override(mut self, dev_override: Option<String>) -> Self {
        self.dev_override = dev_override;
        self
    }

    pub fn with_protected_paths<I, S>(mut self, paths: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        for path in paths {
            let path = path.into();
            if !self.protected_paths.contains(&path) {
                self.protected_paths.push(path);
            }
        }
        self
    }

    pub fn repo_root(&self) -> &Path {
        &self.repo_root
    }

    fn git_output(&self, args: &[&str]) -> std::io::Result<std::process::Output> {
        Command::new("git")
            .current_dir(&self.repo_root)
            .args(args)
            .output()
    }

    /// Run the exact porcelain-v2 status command. `None` means no git repository/command.
    pub fn status_entries(&self) -> Result<Option<Vec<GitStatusEntry>>> {
        let output = match self.git_output(&RELEASE_STATUS_ARGS) {
            Ok(output) => output,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(PolyError::io("run git status", &err)),
        };
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            // Locale-independent repository detection: if rev-parse also fails
            // this is not a git repository. Otherwise report the real status failure.
            let probe = self.git_output(&["rev-parse", "--is-inside-work-tree"]);
            let inside = matches!(probe, Ok(probe) if probe.status.success());
            if !inside {
                return Ok(None);
            }
            return Err(PolyError::runtime(Diagnostic::error(
                "POLYORCH_INTERNAL_IO_ERROR",
                format!("git status failed: {}", stderr.trim()),
            )));
        }
        Ok(Some(parse_porcelain_v2(&output.stdout)))
    }

    pub fn has_git(&self) -> bool {
        matches!(self.status_entries(), Ok(Some(_)))
    }

    /// Inspect the worktree before a run.
    ///
    /// Cleanliness is provenance information, not an execution gate: dirty,
    /// untracked, submodule, protected-input, and dev-override states return
    /// warning diagnostics and mark the run as non-release.
    pub fn check_start(&self) -> Result<Vec<Diagnostic>> {
        if let Some(dev) = &self.dev_override {
            return Ok(vec![dev_override_warning(dev)]);
        }
        let Some(entries) = self.status_entries()? else {
            return Ok(vec![no_git_warning()]);
        };
        Ok(self.check_entries(entries, &[]))
    }

    pub fn check_end(&self, declared_outputs: &[String]) -> Result<Vec<Diagnostic>> {
        if let Some(dev) = &self.dev_override {
            return Ok(vec![dev_override_warning(dev)]);
        }
        let Some(entries) = self.status_entries()? else {
            return Ok(vec![no_git_warning()]);
        };
        Ok(self.check_entries(entries, declared_outputs))
    }

    fn check_entries(
        &self,
        entries: Vec<GitStatusEntry>,
        declared_outputs: &[String],
    ) -> Vec<Diagnostic> {
        let mut protected = Vec::new();
        let mut submodules = Vec::new();
        let mut untracked = Vec::new();
        let mut dirty = Vec::new();
        for entry in entries {
            if entry.kind == StatusKind::Ignored {
                continue;
            }
            if self.is_protected(&entry.path) {
                protected.push(entry.path);
                continue;
            }
            if is_ignored_path(&entry.path, declared_outputs) {
                continue;
            }
            if entry.submodule_changed() {
                submodules.push((entry.path, entry.sub));
                continue;
            }
            if entry.is_untracked() {
                untracked.push(entry.path);
                continue;
            }
            dirty.push((entry.path, entry.xy));
        }
        let mut warnings = Vec::new();
        if !protected.is_empty() {
            let first = &protected[0];
            let message = if protected.len() == 1 {
                format!("tracked config/lock/script changed: {first}")
            } else {
                format!(
                    "tracked config/lock/script changed: {} files (first: {first})",
                    protected.len()
                )
            };
            warnings.push(release_warning_count(
                "POLYORCH_RELEASE_TRACKED_INPUT_CHANGED",
                message,
                first,
                protected.len(),
            ));
        }
        if !submodules.is_empty() {
            let (first, sub) = &submodules[0];
            let message = if submodules.len() == 1 {
                format!("submodule {first} has changes ({sub})")
            } else {
                format!(
                    "{} submodules have changes (first: {first})",
                    submodules.len()
                )
            };
            warnings.push(release_warning_count(
                "POLYORCH_RELEASE_SUBMODULE_DIRTY",
                message,
                first,
                submodules.len(),
            ));
        }
        if !untracked.is_empty() {
            let first = &untracked[0];
            let message = if untracked.len() == 1 {
                format!("untracked non-ignored file: {first}")
            } else {
                format!(
                    "untracked non-ignored files: {} (first: {first})",
                    untracked.len()
                )
            };
            warnings.push(release_warning_count(
                "POLYORCH_RELEASE_UNTRACKED_FILE",
                message,
                first,
                untracked.len(),
            ));
        }
        if !dirty.is_empty() {
            let (first, xy) = &dirty[0];
            let message = if dirty.len() == 1 {
                format!("worktree is not clean: {first} ({xy})")
            } else {
                format!(
                    "worktree is not clean: {} files (first: {first} {xy})",
                    dirty.len()
                )
            };
            warnings.push(release_warning_count(
                "POLYORCH_RELEASE_DIRTY_WORKTREE",
                message,
                first,
                dirty.len(),
            ));
        }
        warnings
    }

    fn is_protected(&self, path: &str) -> bool {
        self.protected_paths.iter().any(|protected| {
            let normalized = protected.trim_start_matches("./").trim_end_matches('/');
            !normalized.is_empty()
                && (path == normalized || path.starts_with(&format!("{normalized}/")))
        })
    }

    /// `git describe --exact-match --tags HEAD`; `None` when no exact tag or no git.
    pub fn exact_tag(&self) -> Result<Option<String>> {
        let output = match self.git_output(&["describe", "--exact-match", "--tags", "HEAD"]) {
            Ok(output) => output,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(PolyError::io("run git describe", &err)),
        };
        if output.status.success() {
            let tag = String::from_utf8_lossy(&output.stdout).trim().to_string();
            return Ok(if tag.is_empty() { None } else { Some(tag) });
        }
        Ok(None)
    }

    pub fn is_exact_tagged(&self) -> Result<bool> {
        Ok(self.exact_tag()?.is_some())
    }

    pub fn origin_marker(
        &self,
        start_ok: bool,
        end_ok: bool,
        lock_matches: bool,
    ) -> Result<Origin> {
        let has_git = self.has_git();
        let tagged = if has_git {
            self.is_exact_tagged()?
        } else {
            false
        };
        Ok(compute_origin(
            has_git,
            start_ok && end_ok,
            lock_matches,
            tagged,
            self.dev_override.is_some(),
        ))
    }
}

/// Pure origin marker matrix.
pub fn compute_origin(
    has_git: bool,
    guards_ok: bool,
    lock_matches: bool,
    exact_tag: bool,
    dev_override: bool,
) -> Origin {
    if !has_git {
        return Origin::Unverified;
    }
    if dev_override || !guards_ok || !lock_matches || !exact_tag {
        Origin::Dev
    } else {
        Origin::Release
    }
}

/// Parse `git status --porcelain=v2 -z` output.
pub fn parse_porcelain_v2(bytes: &[u8]) -> Vec<GitStatusEntry> {
    let tokens: Vec<&[u8]> = bytes.split(|&b| b == 0).filter(|t| !t.is_empty()).collect();
    let mut entries = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let token = String::from_utf8_lossy(tokens[i]).into_owned();
        if token.starts_with("# ") {
            i += 1;
            continue;
        }
        let entry = if let Some(rest) = token.strip_prefix("1 ") {
            let fields: Vec<&str> = rest.splitn(8, ' ').collect();
            if fields.len() == 8 {
                Some(GitStatusEntry {
                    kind: StatusKind::Ordinary,
                    xy: fields[0].to_string(),
                    sub: fields[1].to_string(),
                    path: fields[7].to_string(),
                    orig_path: None,
                })
            } else {
                None
            }
        } else if let Some(rest) = token.strip_prefix("2 ") {
            let fields: Vec<&str> = rest.splitn(9, ' ').collect();
            let orig_path = tokens
                .get(i + 1)
                .map(|t| String::from_utf8_lossy(t).into_owned());
            if fields.len() == 9 {
                i += 1;
                Some(GitStatusEntry {
                    kind: StatusKind::Renamed,
                    xy: fields[0].to_string(),
                    sub: fields[1].to_string(),
                    path: fields[8].to_string(),
                    orig_path,
                })
            } else {
                None
            }
        } else if let Some(rest) = token.strip_prefix("u ") {
            let fields: Vec<&str> = rest.splitn(10, ' ').collect();
            if fields.len() == 10 {
                Some(GitStatusEntry {
                    kind: StatusKind::Unmerged,
                    xy: fields[0].to_string(),
                    sub: fields[1].to_string(),
                    path: fields[9].to_string(),
                    orig_path: None,
                })
            } else {
                None
            }
        } else if let Some(path) = token.strip_prefix("? ") {
            Some(GitStatusEntry {
                kind: StatusKind::Untracked,
                xy: "??".into(),
                sub: "N...".into(),
                path: path.to_string(),
                orig_path: None,
            })
        } else {
            token.strip_prefix("! ").map(|path| GitStatusEntry {
                kind: StatusKind::Ignored,
                xy: "!!".into(),
                sub: "N...".into(),
                path: path.to_string(),
                orig_path: None,
            })
        };
        if let Some(entry) = entry {
            entries.push(entry);
        }
        i += 1;
    }
    entries
}

fn is_ignored_path(path: &str, declared_outputs: &[String]) -> bool {
    let path = path.trim_start_matches("./");
    if path == ".polyorch" || path.starts_with(".polyorch/") {
        return true;
    }
    declared_outputs.iter().any(|output| {
        let output = output.trim_start_matches("./").trim_end_matches('/');
        if output.is_empty() {
            return false;
        }
        if output.contains(['*', '?', '[']) {
            glob_match(output, path).unwrap_or(false)
        } else {
            path == output || path.starts_with(&format!("{output}/"))
        }
    })
}

fn no_git_warning() -> Diagnostic {
    Diagnostic::warning(
        "POLYORCH_RELEASE_NO_GIT",
        "no git repository found; provenance is marked unverified",
    )
}

fn dev_override_warning(value: &str) -> Diagnostic {
    Diagnostic::warning(
        "POLYORCH_RELEASE_DEV_OVERRIDE",
        format!("dev override {value:?} is active; provenance will be marked dev"),
    )
    .with_help("Remove the dev override before producing release artifacts.")
}

fn release_warning_count(code: &str, message: String, path: &str, count: usize) -> Diagnostic {
    let mut detail = serde_json::json!({ "path": path });
    if count > 1 {
        detail["count"] = serde_json::json!(count);
    }
    Diagnostic::warning(code, message).with_detail(detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn git_available() -> bool {
        Command::new("git")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    fn temp_repo(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "polyorch-release-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        run_git(&dir, &["init", "-q"]);
        run_git(&dir, &["config", "user.email", "test@example.com"]);
        run_git(&dir, &["config", "user.name", "Test"]);
        fs::write(dir.join(".gitignore"), "ignored.txt\n").unwrap();
        fs::write(dir.join("polyorch.toml"), "a = 1\n").unwrap();
        fs::write(dir.join("polyorch.lock"), "{}\n").unwrap();
        fs::write(dir.join("tracked.txt"), "v1\n").unwrap();
        fs::create_dir_all(dir.join("scripts")).unwrap();
        fs::write(dir.join("scripts/gen.js"), "// v1\n").unwrap();
        run_git(&dir, &["add", "."]);
        run_git(&dir, &["commit", "-q", "-m", "init"]);
        dir
    }

    fn run_git(dir: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    #[test]
    fn parser_handles_all_porcelain_records() {
        let raw = b"1 .M N... 100644 100644 100644 abc abc polyorch.toml\0\
2 R. N... 100644 100644 100644 abc abc R100 new.txt\0old.txt\0\
u UU N... 100644 100644 100644 100644 abc abc abc conflict.txt\0\
? untracked.txt\0! ignored.txt\0";
        let entries = parse_porcelain_v2(raw);
        assert_eq!(entries.len(), 5);
        assert_eq!(entries[0].path, "polyorch.toml");
        assert_eq!(entries[0].xy, ".M");
        assert_eq!(entries[1].kind, StatusKind::Renamed);
        assert_eq!(entries[1].path, "new.txt");
        assert_eq!(entries[1].orig_path.as_deref(), Some("old.txt"));
        assert_eq!(entries[2].kind, StatusKind::Unmerged);
        assert_eq!(entries[3].kind, StatusKind::Untracked);
        assert_eq!(entries[4].kind, StatusKind::Ignored);

        let sub = parse_porcelain_v2(b"1 .M S.M. 100644 100644 100644 abc abc vendor/sub\0");
        assert_eq!(sub.len(), 1);
        assert!(sub[0].submodule_changed());
        assert_eq!(sub[0].sub, "S.M.");
    }

    #[test]
    fn origin_matrix() {
        assert_eq!(
            compute_origin(false, true, true, true, false),
            Origin::Unverified
        );
        assert_eq!(
            compute_origin(true, true, true, true, false),
            Origin::Release
        );
        assert_eq!(compute_origin(true, true, true, false, false), Origin::Dev);
        assert_eq!(compute_origin(true, true, true, true, true), Origin::Dev);
        assert_eq!(compute_origin(true, false, true, true, false), Origin::Dev);
        assert_eq!(compute_origin(true, true, false, true, false), Origin::Dev);
    }

    #[test]
    fn release_guard_matrix() {
        if !git_available() {
            return;
        }
        let dir = temp_repo("matrix");
        let guard = ReleaseGuard::new(&dir);
        assert!(guard.check_start().unwrap().is_empty());
        assert!(guard.check_end(&[]).unwrap().is_empty());
        assert!(!guard.is_exact_tagged().unwrap());

        // Untracked non-ignored file warns (downgrades provenance) but does not block.
        fs::write(dir.join("new.txt"), "new").unwrap();
        let warnings = guard.check_start().unwrap();
        assert_eq!(warnings[0].code, "POLYORCH_RELEASE_UNTRACKED_FILE");
        assert_eq!(warnings[0].severity, crate::diag::Severity::Warning);
        fs::write(dir.join("ignored.txt"), "ignored").unwrap();
        fs::remove_file(dir.join("new.txt")).unwrap();
        assert!(guard.check_start().unwrap().is_empty());

        // Tracked config change is distinguished as a warning.
        fs::write(dir.join("polyorch.toml"), "a = 2\n").unwrap();
        let warnings = guard.check_start().unwrap();
        assert_eq!(warnings[0].code, "POLYORCH_RELEASE_TRACKED_INPUT_CHANGED");
        assert_eq!(warnings[0].severity, crate::diag::Severity::Warning);
        fs::write(dir.join("polyorch.toml"), "a = 1\n").unwrap();

        // Ordinary tracked change warns; declared output is ignored at end check.
        fs::write(dir.join("tracked.txt"), "v2\n").unwrap();
        let warnings = guard.check_start().unwrap();
        assert_eq!(warnings[0].code, "POLYORCH_RELEASE_DIRTY_WORKTREE");
        assert_eq!(warnings[0].severity, crate::diag::Severity::Warning);
        assert!(guard.check_end(&["tracked.txt".into()]).unwrap().is_empty());
        fs::write(dir.join("tracked.txt"), "v1\n").unwrap();

        // Staged change warns start and end.
        fs::write(dir.join("tracked.txt"), "staged\n").unwrap();
        run_git(&dir, &["add", "tracked.txt"]);
        let warnings = guard.check_start().unwrap();
        assert_eq!(warnings[0].code, "POLYORCH_RELEASE_DIRTY_WORKTREE");
        run_git(&dir, &["commit", "-q", "-m", "staged change"]);

        // Dev override warns and downgrades provenance.
        let dev = ReleaseGuard::new(&dir).with_dev_override(Some("--source".into()));
        let warnings = dev.check_start().unwrap();
        assert_eq!(warnings[0].code, "POLYORCH_RELEASE_DEV_OVERRIDE");
        assert_eq!(warnings[0].severity, crate::diag::Severity::Warning);

        // Exact tag + clean end => release origin.
        run_git(&dir, &["tag", "v0.1.0"]);
        assert_eq!(guard.exact_tag().unwrap().as_deref(), Some("v0.1.0"));
        assert_eq!(
            guard.origin_marker(true, true, true).unwrap(),
            Origin::Release
        );
        assert_eq!(guard.origin_marker(true, true, false).unwrap(), Origin::Dev);

        // .polyorch writes are ignored at end.
        fs::create_dir_all(dir.join(".polyorch/runs/r1")).unwrap();
        fs::write(dir.join(".polyorch/runs/r1/log"), "x").unwrap();
        assert!(guard.check_end(&[]).unwrap().is_empty());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn task_script_changes_are_protected_and_end_check_excludes_outputs() {
        if !git_available() {
            return;
        }
        let dir = temp_repo("scripts");
        let guard = ReleaseGuard::new(&dir).with_protected_paths(["scripts/gen.js"]);
        assert!(guard.check_start().unwrap().is_empty());

        // Task script modification is reported as a protected input warning.
        fs::write(dir.join("scripts/gen.js"), "// v2\n").unwrap();
        let warnings = guard.check_start().unwrap();
        assert_eq!(warnings[0].code, "POLYORCH_RELEASE_TRACKED_INPUT_CHANGED");
        let warnings = guard.check_end(&[]).unwrap();
        assert_eq!(warnings[0].code, "POLYORCH_RELEASE_TRACKED_INPUT_CHANGED");
        // Protected paths are not bypassed by declaring them as outputs.
        let warnings = guard.check_end(&["scripts".into()]).unwrap();
        assert_eq!(warnings[0].code, "POLYORCH_RELEASE_TRACKED_INPUT_CHANGED");
        fs::write(dir.join("scripts/gen.js"), "// v1\n").unwrap();

        // with_protected_paths keeps the default protected paths as well.
        fs::write(dir.join("polyorch.toml"), "a = 2\n").unwrap();
        let warnings = guard.check_start().unwrap();
        assert_eq!(warnings[0].code, "POLYORCH_RELEASE_TRACKED_INPUT_CHANGED");
        fs::write(dir.join("polyorch.toml"), "a = 1\n").unwrap();

        // check_end ignores declared outputs, .polyorch/, and gitignored files.
        fs::create_dir_all(dir.join("out/nested")).unwrap();
        fs::write(dir.join("out/generated.txt"), "generated").unwrap();
        fs::write(dir.join("out/nested/extra.txt"), "generated").unwrap();
        fs::write(dir.join("ignored.txt"), "ignored").unwrap();
        fs::create_dir_all(dir.join(".polyorch/runs/r2")).unwrap();
        fs::write(dir.join(".polyorch/runs/r2/log"), "log").unwrap();
        assert!(guard.check_end(&["out".into()]).unwrap().is_empty());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn no_git_repo_is_unverified_and_dev_override_rules() {
        let dir =
            std::env::temp_dir().join(format!("polyorch-release-nogit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let guard = ReleaseGuard::new(&dir);
        let warnings = guard.check_start().unwrap();
        assert_eq!(warnings[0].code, "POLYORCH_RELEASE_NO_GIT");
        assert_eq!(
            guard.origin_marker(true, true, true).unwrap(),
            Origin::Unverified
        );
        fs::remove_dir_all(&dir).ok();

        let resolved = resolve_dev_override(Some("cli".into()), Some("env".into()), true).unwrap();
        assert_eq!(resolved, (DevOverrideSource::Cli, "cli".into()));
        let env_only = resolve_dev_override(None, Some("env".into()), true).unwrap();
        assert_eq!(env_only.0, DevOverrideSource::Env);
        let local = resolve_dev_override(None, None, true).unwrap();
        assert_eq!(local.0, DevOverrideSource::LocalFile);
        let err = reject_dev_override_under_mode(Some(&env_only), RunMode::Frozen).unwrap_err();
        assert_eq!(err.code(), "POLYORCH_FROZEN_DEV_OVERRIDE_REJECTED");
        assert!(reject_dev_override_under_mode(Some(&env_only), RunMode::Default).is_ok());
    }
}
