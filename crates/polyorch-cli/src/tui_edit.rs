//! Bounded in-TUI text edit session with split/join EOL fidelity and safe save.

use crate::tui_files::is_protected_path;
use polyorch_core::fs::FsRoot;

pub(crate) const EDIT_LIMIT_BYTES: u64 = 262_144;
pub(crate) const NEW_FILE_MODE: u32 = 0o644;
pub(crate) const UNDO_STEP_LIMIT: usize = 64;
pub(crate) const UNDO_BYTE_LIMIT: usize = 1_048_576;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LineEnding {
    Lf,
    CrLf,
}

impl LineEnding {
    fn as_str(self) -> &'static str {
        match self {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct EditSession {
    pub(crate) rel: Option<String>,
    pub(crate) parent: Option<String>,
    pub(crate) name: Option<String>,
    pub(crate) new_file: bool,
    pub(crate) mode: u32,
    original_bytes: Vec<u8>,
    pub(crate) line_ending: LineEnding,
    pub(crate) lines: Vec<String>,
    pub(crate) cursor_row: usize,
    pub(crate) cursor_col: usize,
    pub(crate) dirty: bool,
    undo: Vec<Vec<String>>,
    redo: Vec<Vec<String>>,
}

fn valid_component(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
        && !name.chars().any(|c| c.is_control())
}

fn validate_rel(rel: &str) -> Result<(), String> {
    if rel.is_empty() || rel.starts_with('/') || rel.contains('\0') {
        return Err("invalid path".to_string());
    }
    for part in rel.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains('\\') {
            return Err("invalid path".to_string());
        }
    }
    Ok(())
}

fn join_rel(parent: &str, name: &str) -> String {
    if parent.is_empty() || parent == "." {
        name.to_string()
    } else {
        format!("{parent}/{name}")
    }
}

impl EditSession {
    pub(crate) fn open(root: &FsRoot, rel: &str) -> Result<Self, String> {
        validate_rel(rel)?;
        if is_protected_path(rel) {
            return Err("protected state directory is read-only".to_string());
        }
        let bounded = root
            .read_file_bounded(rel, EDIT_LIMIT_BYTES)
            .map_err(|err| err.to_string())?;
        if bounded.truncated {
            return Err("file exceeds edit limit".to_string());
        }
        let bytes = bounded.bytes;
        if bytes.iter().take(8192).any(|b| *b == 0) {
            return Err("binary file is not editable".to_string());
        }
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| "invalid UTF-8 text is not editable".to_string())?;
        let crlf_count = text.matches("\r\n").count();
        let without_crlf = text.replace("\r\n", "");
        if without_crlf.contains('\r') {
            return Err("mixed or unsupported line endings are not editable".to_string());
        }
        let line_ending = if crlf_count > 0 {
            if without_crlf.contains('\n') {
                return Err("mixed line endings are not editable".to_string());
            }
            LineEnding::CrLf
        } else {
            LineEnding::Lf
        };
        let normalized = if crlf_count > 0 {
            text.replace("\r\n", "\n")
        } else {
            text.to_string()
        };
        let lines: Vec<String> = normalized.split('\n').map(str::to_string).collect();
        let mode = root.stat_strict(rel).map_err(|err| err.to_string())?.mode & 0o777;
        Ok(Self {
            rel: Some(rel.to_string()),
            parent: None,
            name: None,
            new_file: false,
            mode,
            original_bytes: bytes,
            line_ending,
            lines,
            cursor_row: 0,
            cursor_col: 0,
            dirty: false,
            undo: Vec::new(),
            redo: Vec::new(),
        })
    }

    pub(crate) fn new_file(parent: &str, name: &str) -> Result<Self, String> {
        if !valid_component(name) {
            return Err("invalid file name".to_string());
        }
        let parent = if parent == "." { "" } else { parent };
        let rel = join_rel(parent, name);
        validate_rel(&rel)?;
        if is_protected_path(&rel) {
            return Err("protected state directory is read-only".to_string());
        }
        Ok(Self {
            rel: None,
            parent: Some(parent.to_string()),
            name: Some(name.to_string()),
            new_file: true,
            mode: NEW_FILE_MODE,
            original_bytes: Vec::new(),
            line_ending: LineEnding::Lf,
            lines: vec![String::new()],
            cursor_row: 0,
            cursor_col: 0,
            dirty: false,
            undo: Vec::new(),
            redo: Vec::new(),
        })
    }

    pub(crate) fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub(crate) fn current_rel(&self) -> Option<String> {
        if let Some(rel) = &self.rel {
            return Some(rel.clone());
        }
        match (&self.parent, &self.name) {
            (Some(parent), Some(name)) => Some(join_rel(parent, name)),
            _ => None,
        }
    }

    fn eol(&self) -> &'static str {
        self.line_ending.as_str()
    }

    pub(crate) fn text(&self) -> String {
        self.lines.join(self.eol())
    }

    pub(crate) fn bytes(&self) -> Vec<u8> {
        self.text().into_bytes()
    }

    fn char_count(&self, row: usize) -> usize {
        self.lines.get(row).map(|s| s.chars().count()).unwrap_or(0)
    }

    fn clamp_cursor(&mut self) {
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        self.cursor_row = self.cursor_row.min(self.lines.len() - 1);
        self.cursor_col = self.cursor_col.min(self.char_count(self.cursor_row));
    }

    fn snapshot(&mut self) {
        let snapshot = self.lines.clone();
        let snapshot_bytes: usize = snapshot.iter().map(|l| l.len() + 1).sum();
        self.undo.push(snapshot);
        self.redo.clear();
        while self.undo.len() > UNDO_STEP_LIMIT {
            self.undo.remove(0);
        }
        loop {
            let total: usize = self
                .undo
                .iter()
                .map(|s| s.iter().map(|l| l.len() + 1).sum::<usize>())
                .sum();
            if total <= UNDO_BYTE_LIMIT || self.undo.len() <= 1 {
                break;
            }
            self.undo.remove(0);
        }
        let _ = snapshot_bytes;
    }

    fn byte_index(line: &str, char_col: usize) -> usize {
        line.char_indices()
            .nth(char_col)
            .map(|(idx, _)| idx)
            .unwrap_or(line.len())
    }

    pub(crate) fn insert_char(&mut self, ch: char) {
        if ch == '\n' || ch == '\r' || ch.is_control() {
            return;
        }
        self.snapshot();
        self.clamp_cursor();
        let row = self.cursor_row;
        let line = &self.lines[row];
        let idx = Self::byte_index(line, self.cursor_col);
        let mut next = String::with_capacity(line.len() + ch.len_utf8());
        next.push_str(&line[..idx]);
        next.push(ch);
        next.push_str(&line[idx..]);
        self.lines[row] = next;
        self.cursor_col += 1;
        self.dirty = true;
    }

    pub(crate) fn insert_newline(&mut self) {
        self.snapshot();
        self.clamp_cursor();
        let row = self.cursor_row;
        let line = &self.lines[row];
        let idx = Self::byte_index(line, self.cursor_col);
        let left = line[..idx].to_string();
        let right = line[idx..].to_string();
        self.lines[row] = left;
        self.lines.insert(row + 1, right);
        self.cursor_row += 1;
        self.cursor_col = 0;
        self.dirty = true;
    }

    pub(crate) fn backspace(&mut self) {
        self.clamp_cursor();
        if self.cursor_col > 0 {
            self.snapshot();
            let row = self.cursor_row;
            let line = &self.lines[row];
            let start = Self::byte_index(line, self.cursor_col - 1);
            let end = Self::byte_index(line, self.cursor_col);
            let mut next = String::with_capacity(line.len());
            next.push_str(&line[..start]);
            next.push_str(&line[end..]);
            self.lines[row] = next;
            self.cursor_col -= 1;
            self.dirty = true;
        } else if self.cursor_row > 0 {
            self.snapshot();
            let row = self.cursor_row;
            let prev_len = self.char_count(row - 1);
            let current = self.lines.remove(row);
            self.lines[row - 1].push_str(&current);
            self.cursor_row = row - 1;
            self.cursor_col = prev_len;
            self.dirty = true;
        }
    }

    pub(crate) fn delete_forward(&mut self) {
        self.clamp_cursor();
        let row = self.cursor_row;
        if self.cursor_col < self.char_count(row) {
            self.snapshot();
            let line = &self.lines[row];
            let start = Self::byte_index(line, self.cursor_col);
            let end = Self::byte_index(line, self.cursor_col + 1);
            let mut next = String::with_capacity(line.len());
            next.push_str(&line[..start]);
            next.push_str(&line[end..]);
            self.lines[row] = next;
            self.dirty = true;
        } else if row + 1 < self.lines.len() {
            self.snapshot();
            let next_line = self.lines.remove(row + 1);
            self.lines[row].push_str(&next_line);
            self.dirty = true;
        }
    }

    pub(crate) fn move_left(&mut self) {
        self.clamp_cursor();
        if self.cursor_col > 0 {
            self.cursor_col -= 1;
        } else if self.cursor_row > 0 {
            self.cursor_row -= 1;
            self.cursor_col = self.char_count(self.cursor_row);
        }
    }

    pub(crate) fn move_right(&mut self) {
        self.clamp_cursor();
        if self.cursor_col < self.char_count(self.cursor_row) {
            self.cursor_col += 1;
        } else if self.cursor_row + 1 < self.lines.len() {
            self.cursor_row += 1;
            self.cursor_col = 0;
        }
    }

    pub(crate) fn move_up(&mut self) {
        self.clamp_cursor();
        if self.cursor_row > 0 {
            self.cursor_row -= 1;
            self.cursor_col = self.cursor_col.min(self.char_count(self.cursor_row));
        }
    }

    pub(crate) fn move_down(&mut self) {
        self.clamp_cursor();
        if self.cursor_row + 1 < self.lines.len() {
            self.cursor_row += 1;
            self.cursor_col = self.cursor_col.min(self.char_count(self.cursor_row));
        }
    }

    pub(crate) fn home(&mut self) {
        self.cursor_col = 0;
    }

    pub(crate) fn end(&mut self) {
        self.clamp_cursor();
        self.cursor_col = self.char_count(self.cursor_row);
    }

    pub(crate) fn page_up(&mut self, viewport: usize) {
        let step = viewport.max(1);
        self.cursor_row = self.cursor_row.saturating_sub(step);
        self.clamp_cursor();
    }

    pub(crate) fn page_down(&mut self, viewport: usize) {
        let step = viewport.max(1);
        self.cursor_row = (self.cursor_row + step).min(self.lines.len().saturating_sub(1));
        self.clamp_cursor();
    }

    pub(crate) fn undo(&mut self) -> bool {
        let Some(prev) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.lines, prev));
        self.clamp_cursor();
        self.dirty = true;
        true
    }

    pub(crate) fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.lines, next));
        self.clamp_cursor();
        self.dirty = true;
        true
    }

    pub(crate) fn save(&mut self, root: &FsRoot) -> Result<(), String> {
        let data = self.bytes();
        if self.new_file {
            let rel = self
                .current_rel()
                .ok_or_else(|| "new file has no path".to_string())?;
            validate_rel(&rel)?;
            if is_protected_path(&rel) {
                return Err("protected state directory is read-only".to_string());
            }
            root.create_file_exclusive(&rel, &data, self.mode)
                .map_err(|err| err.to_string())?;
            self.rel = Some(rel);
            self.parent = None;
            self.name = None;
            self.new_file = false;
            self.original_bytes = data;
            self.dirty = false;
            return Ok(());
        }
        let rel = self
            .rel
            .clone()
            .ok_or_else(|| "edit session has no path".to_string())?;
        validate_rel(&rel)?;
        if is_protected_path(&rel) {
            return Err("protected state directory is read-only".to_string());
        }
        let current = root
            .read_file_bounded(&rel, EDIT_LIMIT_BYTES)
            .map_err(|_| "file changed on disk (conflict)".to_string())?;
        if current.truncated || current.bytes != self.original_bytes {
            return Err("file changed on disk (conflict)".to_string());
        }
        root.write_file_exact_mode(&rel, &data, self.mode)
            .map_err(|err| err.to_string())?;
        self.original_bytes = data;
        self.dirty = false;
        Ok(())
    }

    pub(crate) fn rename_target(&mut self, new_rel: &str) -> Result<(), String> {
        validate_rel(new_rel)?;
        if is_protected_path(new_rel) {
            return Err("protected state directory is read-only".to_string());
        }
        self.rel = Some(new_rel.to_string());
        if self.new_file {
            let (parent, name) = match new_rel.rsplit_once('/') {
                Some((p, n)) => (p.to_string(), n.to_string()),
                None => (String::new(), new_rel.to_string()),
            };
            self.parent = Some(parent);
            self.name = Some(name);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_ws(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "polyorch-tui-edit-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn root(dir: &std::path::Path) -> FsRoot {
        FsRoot::open(dir).unwrap()
    }

    fn type_text(session: &mut EditSession, text: &str) {
        for ch in text.chars() {
            if ch == '\n' {
                session.insert_newline();
            } else {
                session.insert_char(ch);
            }
        }
    }

    #[test]
    fn edit_open_rejects_protected_binary_oversized_invalid_utf8_mixed_eol_and_fifo() {
        let dir = temp_ws("open-reject");
        let r = root(&dir);
        r.mkdir_strict(".git").unwrap();
        std::fs::write(dir.join(".git/x"), b"x").unwrap();
        std::fs::write(dir.join("bin"), [b'a', 0, b'b']).unwrap();
        std::fs::write(dir.join("big"), vec![b'a'; (EDIT_LIMIT_BYTES + 1) as usize]).unwrap();
        std::fs::write(dir.join("bad"), [0xff, 0xfe]).unwrap();
        std::fs::write(dir.join("mixed"), b"a\r\nb\n").unwrap();
        std::fs::write(dir.join("cr"), b"a\rb").unwrap();
        let fifo = dir.join("pipe");
        let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        assert!(EditSession::open(&r, ".git/x").is_err());
        assert!(EditSession::open(&r, "bin").is_err());
        assert!(EditSession::open(&r, "big").is_err());
        assert!(EditSession::open(&r, "bad").is_err());
        assert!(EditSession::open(&r, "mixed").is_err());
        assert!(EditSession::open(&r, "cr").is_err());
        assert!(EditSession::open(&r, "pipe").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn edit_new_draft_discard_creates_no_file() {
        let dir = temp_ws("draft");
        let mut s = EditSession::new_file("sub", "new.txt").unwrap();
        type_text(&mut s, "hello");
        assert!(s.is_dirty());
        assert!(s.new_file);
        assert!(!dir.join("sub/new.txt").exists());
        drop(s);
        assert!(!dir.join("sub/new.txt").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn edit_new_draft_first_save_exclusive_then_second_save_replaces() {
        let dir = temp_ws("draft-save");
        let r = root(&dir);
        r.mkdir_strict("sub").unwrap();
        let mut s = EditSession::new_file("sub", "new.txt").unwrap();
        type_text(&mut s, "hello");
        s.save(&r).unwrap();
        assert!(!s.new_file);
        assert_eq!(s.current_rel().as_deref(), Some("sub/new.txt"));
        assert_eq!(std::fs::read(dir.join("sub/new.txt")).unwrap(), b"hello");
        assert_eq!(s.mode, 0o644);
        s.end();
        type_text(&mut s, "!");
        s.save(&r).unwrap();
        assert_eq!(std::fs::read(dir.join("sub/new.txt")).unwrap(), b"hello!");
        // existing target failure keeps new draft state
        let mut s2 = EditSession::new_file("sub", "new.txt").unwrap();
        type_text(&mut s2, "x");
        assert!(s2.save(&r).is_err());
        assert!(s2.new_file);
        assert!(s2.is_dirty());
        assert_eq!(std::fs::read(dir.join("sub/new.txt")).unwrap(), b"hello!");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn edit_open_save_preserves_bytes_lf_crlf_empty_and_trailing_empty_lines() {
        let dir = temp_ws("fidelity");
        let r = root(&dir);
        for (name, bytes) in [
            ("empty", &b""[..]),
            ("lf", &b"a\nb\n"[..]),
            ("nofinal", &b"a\nb"[..]),
            ("trail", &b"a\n\n\n"[..]),
            ("crlf", &b"a\r\nb\r\n"[..]),
        ] {
            std::fs::write(dir.join(name), bytes).unwrap();
            let mut s = EditSession::open(&r, name).unwrap();
            assert_eq!(s.bytes(), bytes, "{name}");
            s.save(&r).unwrap();
            assert_eq!(std::fs::read(dir.join(name)).unwrap(), bytes, "{name}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn edit_enter_and_backspace_toggle_final_newline_and_preserve_crlf() {
        let dir = temp_ws("newlines");
        let r = root(&dir);
        std::fs::write(dir.join("a.txt"), b"a").unwrap();
        let mut s = EditSession::open(&r, "a.txt").unwrap();
        s.end();
        s.insert_newline();
        assert_eq!(s.text(), "a\n");
        s.backspace();
        assert_eq!(s.text(), "a");
        s.insert_newline();
        s.save(&r).unwrap();
        assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"a\n");
        std::fs::write(dir.join("crlf.txt"), b"a\r\nb\r\n").unwrap();
        let mut c = EditSession::open(&r, "crlf.txt").unwrap();
        c.move_down();
        c.end();
        c.insert_char('!');
        c.save(&r).unwrap();
        assert_eq!(std::fs::read(dir.join("crlf.txt")).unwrap(), b"a\r\nb!\r\n");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn edit_insert_delete_cursor_char_columns_and_overflow_wrap() {
        let dir = temp_ws("edit-nav");
        let r = root(&dir);
        std::fs::write(dir.join("f"), "ab\ncd".as_bytes()).unwrap();
        let mut s = EditSession::open(&r, "f").unwrap();
        s.insert_char('x');
        s.move_right();
        s.insert_char('y');
        s.move_down();
        s.end();
        s.backspace();
        assert_eq!(s.text(), "xayb\nc");
        s.delete_forward();
        s.home();
        s.page_down(10);
        assert_eq!((s.cursor_row, s.cursor_col), (1, 0));
        s.page_up(10);
        assert_eq!(s.cursor_row, 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn edit_undo_redo_bounds_and_byte_cap_policy() {
        let dir = temp_ws("undo");
        let r = root(&dir);
        std::fs::write(dir.join("f"), b"").unwrap();
        let mut s = EditSession::open(&r, "f").unwrap();
        for i in 0..(UNDO_STEP_LIMIT + 5) {
            s.insert_char(char::from(b'a' + (i % 20) as u8));
        }
        assert!(s.undo.len() <= UNDO_STEP_LIMIT);
        let before = s.text();
        assert!(s.undo());
        assert_ne!(s.text(), before);
        assert!(s.redo());
        assert_eq!(s.text(), before);
        // second undo after redo clears redo
        assert!(s.undo());
        s.insert_char('z');
        assert!(!s.redo());
        // byte cap drops oldest snapshots
        std::fs::write(dir.join("big"), vec![b'a'; 150_000]).unwrap();
        let mut b = EditSession::open(&r, "big").unwrap();
        for _ in 0..20 {
            b.insert_char('x');
        }
        let total: usize = b
            .undo
            .iter()
            .map(|snap| snap.iter().map(|l| l.len() + 1).sum::<usize>())
            .sum();
        assert!(total <= UNDO_BYTE_LIMIT);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn edit_save_captures_and_preserves_0444_0600_0755_plain_mode_bits() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_ws("mode");
        let r = root(&dir);
        for (name, mode) in [("ro", 0o444), ("priv", 0o600), ("run", 0o755)] {
            std::fs::write(dir.join(name), b"x").unwrap();
            let mut p = std::fs::metadata(dir.join(name)).unwrap().permissions();
            p.set_mode(mode);
            std::fs::set_permissions(dir.join(name), p).unwrap();
            let mut s = EditSession::open(&r, name).unwrap();
            assert_eq!(s.mode, mode);
            s.insert_char('y');
            s.save(&r).unwrap();
            let got = std::fs::metadata(dir.join(name))
                .unwrap()
                .permissions()
                .mode()
                & 0o7777;
            assert_eq!(got, mode, "{name}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn edit_new_file_default_0644_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_ws("newmode");
        let r = root(&dir);
        let mut s = EditSession::new_file("", "f").unwrap();
        s.insert_char('a');
        s.save(&r).unwrap();
        let got = std::fs::metadata(dir.join("f"))
            .unwrap()
            .permissions()
            .mode()
            & 0o7777;
        assert_eq!(got, NEW_FILE_MODE);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn edit_save_rejects_external_change_deleted_and_truncated_file() {
        let dir = temp_ws("conflict");
        let r = root(&dir);
        std::fs::write(dir.join("f"), b"orig").unwrap();
        let mut s = EditSession::open(&r, "f").unwrap();
        s.insert_char('x');
        std::fs::write(dir.join("f"), b"external").unwrap();
        assert!(s.save(&r).is_err());
        assert_eq!(std::fs::read(dir.join("f")).unwrap(), b"external");
        assert!(s.is_dirty());
        std::fs::remove_file(dir.join("f")).unwrap();
        assert!(s.save(&r).is_err());
        assert!(s.is_dirty());
        // oversized/truncated current file is conflict too
        std::fs::write(dir.join("f"), b"orig").unwrap();
        let mut s2 = EditSession::open(&r, "f").unwrap();
        s2.insert_char('x');
        std::fs::write(dir.join("f"), vec![b'a'; (EDIT_LIMIT_BYTES + 10) as usize]).unwrap();
        assert!(s2.save(&r).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn edit_rename_target_updates_rel_and_protected_check() {
        let dir = temp_ws("rename-target");
        let r = root(&dir);
        std::fs::write(dir.join("f"), b"x").unwrap();
        let mut s = EditSession::open(&r, "f").unwrap();
        s.rename_target("sub/f2").unwrap();
        assert_eq!(s.current_rel().as_deref(), Some("sub/f2"));
        assert!(s.rename_target(".git/f").is_err());
        assert!(s.rename_target("../x").is_err());
        let mut n = EditSession::new_file("", "a").unwrap();
        n.rename_target("dir/b").unwrap();
        assert_eq!(n.parent.as_deref(), Some("dir"));
        assert_eq!(n.name.as_deref(), Some("b"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn edit_rejects_escape_paths() {
        let dir = temp_ws("escape");
        let r = root(&dir);
        assert!(EditSession::open(&r, "../x").is_err());
        assert!(EditSession::open(&r, "/etc/passwd").is_err());
        assert!(EditSession::new_file("..", "x").is_err());
        assert!(EditSession::new_file("", "a/b").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
