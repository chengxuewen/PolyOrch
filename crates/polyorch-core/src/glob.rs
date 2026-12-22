//! Workspace-relative glob dialect: `/` separated, `*`, `**`, `?`, `[chars]`.
//! Case-sensitive on Linux; no brace or extglob expansion.

use crate::diag::{Diagnostic, PolyError, Result};
use std::path::Path;

pub fn validate_glob(pattern: &str) -> Result<()> {
    if pattern.is_empty() || pattern.contains('\0') {
        return Err(glob_invalid(
            pattern,
            "glob pattern is empty or contains NUL",
        ));
    }
    if pattern.starts_with('/') || has_drive_prefix(pattern) {
        return Err(glob_escape(pattern));
    }
    for segment in pattern.split('/') {
        if segment == ".." {
            return Err(glob_escape(pattern));
        }
        let bytes = segment.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'[' {
                let mut j = i + 1;
                if j < bytes.len() && (bytes[j] == b'!' || bytes[j] == b'^') {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b']' {
                    j += 1;
                }
                let mut closed = false;
                while j < bytes.len() {
                    if bytes[j] == b']' {
                        closed = true;
                        break;
                    }
                    j += 1;
                }
                if !closed {
                    return Err(glob_invalid(pattern, "unclosed character class"));
                }
                i = j + 1;
            } else {
                i += 1;
            }
        }
    }
    Ok(())
}

pub fn has_drive_prefix(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn glob_escape(pattern: &str) -> PolyError {
    PolyError::validation(
        Diagnostic::error(
            "POLYORCH_TASK_GLOB_ESCAPE",
            format!("glob pattern {pattern:?} escapes the workspace"),
        )
        .with_detail(serde_json::json!({ "pattern": pattern })),
    )
}

fn glob_invalid(pattern: &str, reason: &str) -> PolyError {
    PolyError::validation(
        Diagnostic::error(
            "POLYORCH_TASK_GLOB_INVALID",
            format!("invalid glob pattern {pattern:?}: {reason}"),
        )
        .with_detail(serde_json::json!({ "pattern": pattern, "reason": reason })),
    )
}

/// Match a validated pattern against a workspace-relative path.
pub fn glob_match(pattern: &str, path: &str) -> Result<bool> {
    validate_glob(pattern)?;
    let path = normalize_candidate(path);
    Ok(match_segments(
        &pattern.split('/').collect::<Vec<_>>(),
        &path.split('/').collect::<Vec<_>>(),
    ))
}

/// Match against any pattern in `patterns`.
pub fn glob_match_any(patterns: &[String], path: &str) -> Result<bool> {
    for pattern in patterns {
        if glob_match(pattern, path)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn normalize_candidate(path: &str) -> String {
    let mut parts = Vec::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        parts.push(part);
    }
    parts.join("/")
}

fn match_segments(pattern: &[&str], path: &[&str]) -> bool {
    let mut pi = 0;
    let mut si = 0;
    // Iterative backtracking over `**` segments.
    let mut star_pattern: Option<usize> = None;
    let mut star_path = 0;
    while si < path.len() {
        if pi < pattern.len() && pattern[pi] == "**" {
            star_pattern = Some(pi);
            pi += 1;
            star_path = si;
        } else if pi < pattern.len() && match_segment(pattern[pi], path[si]) {
            pi += 1;
            si += 1;
        } else if let Some(star) = star_pattern {
            pi = star + 1;
            star_path += 1;
            si = star_path;
        } else {
            return false;
        }
    }
    while pi < pattern.len() && pattern[pi] == "**" {
        pi += 1;
    }
    pi == pattern.len()
}

fn match_segment(pattern: &str, text: &str) -> bool {
    let p = pattern.as_bytes();
    let t = text.as_bytes();
    let mut memo = vec![None; (p.len() + 1) * (t.len() + 1)];
    match_here(p, t, 0, 0, &mut memo)
}

fn match_here(p: &[u8], t: &[u8], pi: usize, ti: usize, memo: &mut Vec<Option<bool>>) -> bool {
    let width = t.len() + 1;
    let idx = pi * width + ti;
    if let Some(cached) = memo[idx] {
        return cached;
    }
    let result = if pi == p.len() {
        ti == t.len()
    } else {
        match p[pi] {
            b'*' => {
                let next = pi + 1;
                (ti == t.len() && match_here(p, t, next, ti, memo))
                    || (ti < t.len() && match_here(p, t, next, ti, memo))
                    || (ti < t.len() && match_here(p, t, pi, ti + 1, memo))
            }
            b'?' => ti < t.len() && match_here(p, t, pi + 1, ti + 1, memo),
            b'[' => {
                if let Some((matched, next_pi)) = match_class(p, pi, t.get(ti).copied()) {
                    matched && match_here(p, t, next_pi, ti + 1, memo)
                } else {
                    // Should be rejected by validate_glob; treat '[' literally defensively.
                    ti < t.len() && t[ti] == b'[' && match_here(p, t, pi + 1, ti + 1, memo)
                }
            }
            literal => ti < t.len() && t[ti] == literal && match_here(p, t, pi + 1, ti + 1, memo),
        }
    };
    memo[idx] = Some(result);
    result
}

/// Returns (matched, index after closing bracket).
fn match_class(p: &[u8], start: usize, ch: Option<u8>) -> Option<(bool, usize)> {
    let mut i = start + 1;
    let negate = if i < p.len() && (p[i] == b'!' || p[i] == b'^') {
        i += 1;
        true
    } else {
        false
    };
    let mut matched = false;
    let mut first = true;
    while i < p.len() {
        if p[i] == b']' && !first {
            let result = if negate { !matched } else { matched };
            return Some((result, i + 1));
        }
        first = false;
        let part = p[i];
        if i + 2 < p.len() && p[i + 1] == b'-' && p[i + 2] != b']' {
            let end = p[i + 2];
            if let Some(c) = ch {
                if part <= c && c <= end {
                    matched = true;
                }
            }
            i += 3;
        } else {
            if let Some(c) = ch {
                if c == part {
                    matched = true;
                }
            }
            i += 1;
        }
    }
    None
}

/// Expand a pattern under `root` in deterministic sorted order. Does not follow
/// directory symlinks and skips the top-level `.polyorch` state directory.
pub fn expand_glob(root: &Path, pattern: &str) -> Result<Vec<String>> {
    validate_glob(pattern)?;
    let mut matches = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    walk(root, "", &mut stack)?;
    for path in stack {
        if glob_match(pattern, &path)? {
            matches.push(path);
        }
    }
    matches.sort();
    matches.dedup();
    Ok(matches)
}

fn walk(root: &Path, rel: &str, out: &mut Vec<String>) -> Result<()> {
    let dir_path = if rel.is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    };
    let entries =
        std::fs::read_dir(&dir_path).map_err(|err| PolyError::io("read directory", &err))?;
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| PolyError::io("read directory entry", &err))?;
        names.push(entry.file_name());
    }
    names.sort();
    for name in names {
        let name_string = name.to_string_lossy().into_owned();
        if rel.is_empty() && name_string == ".polyorch" {
            continue;
        }
        let child_rel = if rel.is_empty() {
            name_string.clone()
        } else {
            format!("{rel}/{name_string}")
        };
        let child_path = root.join(&child_rel);
        let meta = std::fs::symlink_metadata(&child_path)
            .map_err(|err| PolyError::io("stat path during glob expansion", &err))?;
        out.push(child_rel.clone());
        if meta.is_dir() {
            walk(root, &child_rel, out)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialect_matching() {
        assert!(glob_match("**/*.idl", "a/b/c.idl").unwrap());
        assert!(glob_match("**/*.idl", "c.idl").unwrap());
        assert!(glob_match("idl/*.idl", "idl/a.idl").unwrap());
        assert!(!glob_match("idl/*.idl", "idl/sub/a.idl").unwrap());
        assert!(glob_match("src/?.rs", "src/a.rs").unwrap());
        assert!(!glob_match("src/?.rs", "src/ab.rs").unwrap());
        assert!(glob_match("src/[a-c].rs", "src/b.rs").unwrap());
        assert!(!glob_match("src/[!a-c].rs", "src/b.rs").unwrap());
        assert!(glob_match("src/[!a-c].rs", "src/z.rs").unwrap());
        assert!(!glob_match("src/*.RS", "src/a.rs").unwrap());
    }

    #[test]
    fn rejects_escape_and_invalid() {
        assert_eq!(
            glob_match("/etc/passwd", "etc/passwd").unwrap_err().code(),
            "POLYORCH_TASK_GLOB_ESCAPE"
        );
        assert_eq!(
            glob_match("../x", "x").unwrap_err().code(),
            "POLYORCH_TASK_GLOB_ESCAPE"
        );
        assert_eq!(
            validate_glob("a/[bc").unwrap_err().code(),
            "POLYORCH_TASK_GLOB_INVALID"
        );
        assert_eq!(
            validate_glob("C:/x").unwrap_err().code(),
            "POLYORCH_TASK_GLOB_ESCAPE"
        );
    }

    #[test]
    fn expansion_sorted_and_skips_state_dir() {
        let dir = std::env::temp_dir().join(format!("polyorch-glob-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("idl/sub")).unwrap();
        std::fs::create_dir_all(dir.join(".polyorch")).unwrap();
        std::fs::write(dir.join("idl/b.idl"), "b").unwrap();
        std::fs::write(dir.join("idl/sub/a.idl"), "a").unwrap();
        std::fs::write(dir.join(".polyorch/x.idl"), "x").unwrap();
        let found = expand_glob(&dir, "**/*.idl").unwrap();
        assert_eq!(found, vec!["idl/b.idl", "idl/sub/a.idl"]);
        std::fs::remove_dir_all(&dir).ok();
    }
}
