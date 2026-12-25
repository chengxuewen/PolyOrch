//! Secure tar / tar.gz extraction with strict allowlists and size limits.

use crate::diag::{Diagnostic, PolyError, Result};
use crate::fs::FsRoot;
use flate2::read::GzDecoder;
use std::io::{Cursor, Read};

#[derive(Clone, Copy, Debug)]
pub struct ArchiveLimits {
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
    pub max_entries: usize,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_file_bytes: 64 * 1024 * 1024,
            max_total_bytes: 256 * 1024 * 1024,
            max_entries: 10_000,
        }
    }
}

/// Extract a tar archive (already decompressed) into `dest` under `root`.
pub fn extract_tar(
    root: &FsRoot,
    dest: &str,
    bytes: &[u8],
    limits: &ArchiveLimits,
) -> Result<Vec<String>> {
    extract_tar_reader(root, dest, Cursor::new(bytes), limits)
}

/// Extract a gzip-compressed tar archive into `dest` under `root`.
pub fn extract_tar_gz(
    root: &FsRoot,
    dest: &str,
    bytes: &[u8],
    limits: &ArchiveLimits,
) -> Result<Vec<String>> {
    let decoder = GzDecoder::new(Cursor::new(bytes));
    extract_tar_reader(root, dest, decoder, limits)
}

enum Rollback {
    RemoveDir(String),
    RemoveFile(String),
    RestoreFile {
        path: String,
        data: Vec<u8>,
        mode: u32,
    },
}

pub fn extract_tar_reader<R: Read>(
    root: &FsRoot,
    dest: &str,
    mut reader: R,
    limits: &ArchiveLimits,
) -> Result<Vec<String>> {
    let mut journal = Vec::new();
    let result = extract_tar_reader_inner(root, dest, &mut reader, limits, &mut journal);
    if result.is_err() {
        for action in journal.into_iter().rev() {
            match action {
                Rollback::RemoveDir(path) => {
                    let _ = root.remove_dir_all(&path);
                }
                Rollback::RemoveFile(path) => {
                    let _ = root.remove(&path);
                }
                Rollback::RestoreFile { path, data, mode } => {
                    let _ = root.write_file_with_mode(&path, &data, mode, true);
                }
            }
        }
    }
    result
}

fn extract_tar_reader_inner<R: Read>(
    root: &FsRoot,
    dest: &str,
    reader: &mut R,
    limits: &ArchiveLimits,
    journal: &mut Vec<Rollback>,
) -> Result<Vec<String>> {
    let dest_comps = root
        .components(dest)
        .map_err(|err| unsafe_error(&err.diagnostic.message))?;
    ensure_dir_tracked(root, dest, journal)?;
    let mut extracted = Vec::new();
    let mut total_bytes: u64 = 0;
    let mut entry_count: usize = 0;
    let mut header = [0u8; 512];
    loop {
        match read_block(reader, &mut header)? {
            ReadBlock::Eof => break,
            ReadBlock::Partial => return Err(unsafe_error("truncated tar header")),
            ReadBlock::Full => {}
        }
        if header.iter().all(|&b| b == 0) {
            break;
        }
        verify_checksum(&header)?;
        entry_count += 1;
        if entry_count > limits.max_entries {
            return Err(too_large("archive entry count exceeds configured limit"));
        }
        let raw_name = header_name(&header)?;
        let mode =
            parse_octal(&header[100..108]).ok_or_else(|| unsafe_error("invalid tar mode"))? as u32;
        let size =
            parse_octal(&header[124..136]).ok_or_else(|| unsafe_error("invalid tar size"))?;
        let typeflag = header[156];
        if mode & 0o7000 != 0 {
            return Err(unsafe_error("archive entry has setuid/setgid/sticky bits"));
        }
        if size > limits.max_file_bytes {
            return Err(too_large("archive entry exceeds per-file size limit"));
        }
        total_bytes = total_bytes
            .checked_add(size)
            .ok_or_else(|| too_large("archive total size overflow"))?;
        if total_bytes > limits.max_total_bytes {
            return Err(too_large("archive exceeds total extraction size limit"));
        }
        let is_dir = match typeflag {
            b'0' | 0 => false,
            b'5' => true,
            b'g' => {
                // Ignore global PAX metadata headers; never apply their keys to paths.
                skip_data_and_padding(reader, size)?;
                continue;
            }
            b'1' | b'2' => return Err(unsafe_error("symlink and hardlink entries are rejected")),
            b'3' | b'4' | b'6' => return Err(unsafe_error("device/FIFO entries are rejected")),
            _ => {
                return Err(unsafe_error(&format!(
                    "unsupported tar type flag {:?}",
                    typeflag as char
                )))
            }
        };
        if is_dir && (raw_name == "." || raw_name == "./") {
            skip_padding(reader, size)?;
            continue;
        }
        let entry_rel = normalize_entry_path(&raw_name)?;
        if !is_dir && raw_name.ends_with('/') {
            return Err(unsafe_error("regular file entry must not end with '/'"));
        }
        let full_rel = join_dest(&dest_comps, &entry_rel);
        if is_dir {
            ensure_dir_tracked(root, &full_rel, journal)?;
            skip_padding(reader, size)?;
        } else {
            let mut data = vec![0u8; size as usize];
            reader
                .read_exact(&mut data)
                .map_err(|err| unsafe_error(&format!("truncated archive entry data: {err}")))?;
            skip_padding(reader, size)?;
            if let Some((parent, _)) = full_rel.rsplit_once('/') {
                ensure_dir_tracked(root, parent, journal)?;
            }
            match root.stat(&full_rel) {
                Ok(st) if st.is_file() => {
                    let prev = root.read_file(&full_rel)?;
                    journal.push(Rollback::RestoreFile {
                        path: full_rel.clone(),
                        data: prev,
                        mode: st.mode & 0o777,
                    });
                }
                Ok(_) => {
                    return Err(unsafe_error(
                        "archive entry would overwrite a non-regular destination path",
                    ));
                }
                Err(_) => journal.push(Rollback::RemoveFile(full_rel.clone())),
            }
            let file_mode = if mode & 0o111 != 0 { 0o755 } else { 0o644 };
            root.write_file_with_mode(&full_rel, &data, file_mode, true)?;
        }
        extracted.push(entry_rel);
    }
    Ok(extracted)
}

fn ensure_dir_tracked(root: &FsRoot, rel: &str, journal: &mut Vec<Rollback>) -> Result<()> {
    let comps = root
        .components(rel)
        .map_err(|err| unsafe_error(&err.diagnostic.message))?;
    let mut prefix = String::new();
    for comp in comps {
        if !prefix.is_empty() {
            prefix.push('/');
        }
        prefix.push_str(&comp);
        if !root.exists(&prefix) {
            root.mkdir(&prefix, false)?;
            journal.push(Rollback::RemoveDir(prefix.clone()));
        }
    }
    Ok(())
}

fn join_dest(dest_comps: &[String], entry: &str) -> String {
    if dest_comps.is_empty() {
        entry.to_string()
    } else {
        format!("{}/{}", dest_comps.join("/"), entry)
    }
}

enum ReadBlock {
    Full,
    Eof,
    Partial,
}

fn read_block<R: Read>(reader: &mut R, buf: &mut [u8; 512]) -> Result<ReadBlock> {
    let mut filled = 0;
    while filled < 512 {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => {
                return Ok(if filled == 0 {
                    ReadBlock::Eof
                } else {
                    ReadBlock::Partial
                });
            }
            Ok(n) => filled += n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => {
                return Err(unsafe_error(&format!("archive read failed: {err}")));
            }
        }
    }
    Ok(ReadBlock::Full)
}

fn skip_data_and_padding<R: Read>(reader: &mut R, size: u64) -> Result<()> {
    let mut remaining = size;
    let mut buf = [0u8; 4096];
    while remaining > 0 {
        let take = remaining.min(buf.len() as u64) as usize;
        reader
            .read_exact(&mut buf[..take])
            .map_err(|err| unsafe_error(&format!("truncated archive entry data: {err}")))?;
        remaining -= take as u64;
    }
    skip_padding(reader, size)
}

fn skip_padding<R: Read>(reader: &mut R, size: u64) -> Result<()> {
    let rem = size % 512;
    if rem == 0 {
        return Ok(());
    }
    let pad = (512 - rem) as usize;
    let mut buf = [0u8; 512];
    reader
        .read_exact(&mut buf[..pad])
        .map_err(|err| unsafe_error(&format!("truncated tar padding: {err}")))?;
    Ok(())
}

fn verify_checksum(header: &[u8; 512]) -> Result<()> {
    let expected =
        parse_octal(&header[148..156]).ok_or_else(|| unsafe_error("invalid tar checksum"))?;
    let mut sum: u64 = 0;
    for (i, &byte) in header.iter().enumerate() {
        sum += if (148..156).contains(&i) {
            b' ' as u64
        } else {
            byte as u64
        };
    }
    if sum != expected {
        return Err(unsafe_error("tar header checksum mismatch"));
    }
    Ok(())
}

fn header_name(header: &[u8; 512]) -> Result<String> {
    let name = c_field(&header[0..100]);
    let prefix = c_field(&header[345..500]);
    let magic = &header[257..263];
    let name = if (magic.starts_with(b"ustar")) && !prefix.is_empty() {
        format!("{prefix}/{name}")
    } else {
        name
    };
    if name.is_empty() {
        return Err(unsafe_error("tar entry has empty path"));
    }
    Ok(name)
}

fn c_field(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn parse_octal(bytes: &[u8]) -> Option<u64> {
    if bytes.first().is_some_and(|b| b & 0x80 != 0) {
        return None; // GNU base-256 sizes are rejected.
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let trimmed = text.trim_matches(|c| c == ' ' || c == '\0');
    if trimmed.is_empty() {
        return Some(0);
    }
    if !trimmed.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
        return None;
    }
    u64::from_str_radix(trimmed, 8).ok()
}

fn normalize_entry_path(raw: &str) -> Result<String> {
    if raw.contains('\0') {
        return Err(unsafe_error("entry path contains NUL"));
    }
    let mut cleaned = raw.replace('\\', "/");
    while let Some(rest) = cleaned.strip_prefix("./") {
        cleaned = rest.to_string();
    }
    cleaned = cleaned.trim_end_matches('/').to_string();
    if cleaned.is_empty() || cleaned == "." {
        return Err(unsafe_error("entry path is empty"));
    }
    if cleaned.starts_with('/') || crate::glob::has_drive_prefix(&cleaned) {
        return Err(unsafe_error("absolute or drive-prefixed entry path"));
    }
    let mut parts = Vec::new();
    for part in cleaned.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(unsafe_error("entry path contains '..'"));
        }
        parts.push(part);
    }
    if parts.is_empty() {
        return Err(unsafe_error("entry path is empty"));
    }
    Ok(parts.join("/"))
}

fn unsafe_error(message: &str) -> PolyError {
    PolyError::validation(
        Diagnostic::error(
            "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY",
            format!("archive entry rejected: {message}"),
        )
        .with_detail(serde_json::json!({ "reason": message })),
    )
}

fn too_large(message: &str) -> PolyError {
    PolyError::validation(
        Diagnostic::error("POLYORCH_TOOL_ARCHIVE_TOO_LARGE", message)
            .with_detail(serde_json::json!({ "reason": message })),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tar_header(name: &str, mode: u32, size: u64, typeflag: u8, linkname: &str) -> [u8; 512] {
        let mut header = [0u8; 512];
        let name_bytes = name.as_bytes();
        let n = name_bytes.len().min(100);
        header[..n].copy_from_slice(&name_bytes[..n]);
        let mode_field = format!("{:07o}\0", mode);
        header[100..108].copy_from_slice(mode_field.as_bytes());
        let size_field = format!("{:011o}\0", size);
        header[124..136].copy_from_slice(size_field.as_bytes());
        header[156] = typeflag;
        let link_bytes = linkname.as_bytes();
        let l = link_bytes.len().min(100);
        header[157..157 + l].copy_from_slice(&link_bytes[..l]);
        header[257..263].copy_from_slice(b"ustar\0");
        header[263..265].copy_from_slice(b"00");
        for b in &mut header[148..156] {
            *b = b' ';
        }
        let sum: u64 = header.iter().map(|&b| b as u64).sum();
        let checksum = format!("{:06o}\0 ", sum);
        header[148..156].copy_from_slice(checksum.as_bytes());
        header
    }

    fn build_tar(entries: &[(&str, u32, u8, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, mode, typeflag, data) in entries {
            out.extend_from_slice(&tar_header(name, *mode, data.len() as u64, *typeflag, ""));
            out.extend_from_slice(data);
            let pad = (512 - data.len() % 512) % 512;
            out.extend(std::iter::repeat_n(0u8, pad));
        }
        out.extend_from_slice(&[0u8; 1024]);
        out
    }

    fn temp_ws(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "polyorch-archive-{name}-{}-{}",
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
    fn extracts_safe_tar_and_gz_with_sanitized_modes() {
        let dir = temp_ws("safe");
        let root = FsRoot::open(&dir).unwrap();
        let tar = build_tar(&[
            (
                "pax_global_header",
                0o644,
                b'g',
                b"52 comment=0123456789abcdef\n",
            ),
            ("./", 0o755, b'5', b""),
            ("bin/", 0o755, b'5', b""),
            ("./bin/tool", 0o755, b'0', b"#!/bin/sh\n"),
            ("share/data.txt", 0o644, b'0', b"hello"),
        ]);
        let extracted = extract_tar(&root, "dest", &tar, &ArchiveLimits::default()).unwrap();
        assert_eq!(extracted, vec!["bin", "bin/tool", "share/data.txt"]);
        assert_eq!(root.read_file("dest/bin/tool").unwrap(), b"#!/bin/sh\n");
        let st = root.stat("dest/bin/tool").unwrap();
        assert_eq!(st.mode & 0o7777, 0o755);
        let st = root.stat("dest/share/data.txt").unwrap();
        assert_eq!(st.mode & 0o7777, 0o644);

        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(&tar).unwrap();
        let gz = gz.finish().unwrap();
        let extracted_gz =
            extract_tar_gz(&root, "dest-gz", &gz, &ArchiveLimits::default()).unwrap();
        assert_eq!(extracted_gz, extracted);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rejects_adversarial_entries() {
        let dir = temp_ws("bad");
        let root = FsRoot::open(&dir).unwrap();
        let limits = ArchiveLimits::default();
        for name in [
            "/etc/passwd",
            "../evil",
            "a/../../evil",
            "C:/evil",
            "a\\..\\evil",
        ] {
            let tar = build_tar(&[(name, 0o644, b'0', b"x")]);
            let err = extract_tar(&root, "out", &tar, &limits).unwrap_err();
            assert_eq!(err.code(), "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY", "{name}");
        }
        // Symlink, hardlink, FIFO, char device, setuid.
        for (mode, typeflag) in [(0o777, b'2'), (0o644, b'1'), (0o644, b'6'), (0o644, b'3')] {
            let tar = build_tar(&[("bad", mode, typeflag, b"")]);
            assert_eq!(
                extract_tar(&root, "out", &tar, &limits).unwrap_err().code(),
                "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY"
            );
        }
        let tar = build_tar(&[("suid", 0o4755, b'0', b"x")]);
        assert_eq!(
            extract_tar(&root, "out", &tar, &limits).unwrap_err().code(),
            "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY"
        );
        // Oversize and zip-bomb totals.
        let small = ArchiveLimits {
            max_file_bytes: 4,
            max_total_bytes: 8,
            max_entries: 2,
        };
        let tar = build_tar(&[("big", 0o644, b'0', b"12345")]);
        assert_eq!(
            extract_tar(&root, "out", &tar, &small).unwrap_err().code(),
            "POLYORCH_TOOL_ARCHIVE_TOO_LARGE"
        );
        let tar = build_tar(&[
            ("a", 0o644, b'0', b"1234"),
            ("b", 0o644, b'0', b"1234"),
            ("c", 0o644, b'0', b"1"),
        ]);
        assert_eq!(
            extract_tar(&root, "out", &tar, &small).unwrap_err().code(),
            "POLYORCH_TOOL_ARCHIVE_TOO_LARGE"
        );
        // Verify no unsafe files escaped or appeared.
        assert!(!dir.join("evil").exists());
        assert!(!root.exists("out/evil"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn failed_extraction_removes_partial_entries() {
        let dir = temp_ws("cleanup");
        let root = FsRoot::open(&dir).unwrap();
        let tar = build_tar(&[
            ("nested/ok.txt", 0o644, b'0', b"partial"),
            ("bad-link", 0o777, b'2', b""),
        ]);
        let err = extract_tar(&root, "out", &tar, &ArchiveLimits::default()).unwrap_err();
        assert_eq!(err.code(), "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY");
        assert!(!root.exists("out/nested/ok.txt"));
        assert!(!root.exists("out/nested"));
        assert!(!root.exists("out"));

        // Preexisting destination content is preserved while new entries are cleaned up.
        root.mkdir("out2", true).unwrap();
        root.write_file("out2/keep.txt", b"keep").unwrap();
        let tar = build_tar(&[
            ("new/ok.txt", 0o644, b'0', b"partial"),
            ("suid", 0o4755, b'0', b"x"),
        ]);
        let err = extract_tar(&root, "out2", &tar, &ArchiveLimits::default()).unwrap_err();
        assert_eq!(err.code(), "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY");
        assert!(!root.exists("out2/new/ok.txt"));
        assert!(!root.exists("out2/new"));
        assert_eq!(root.read_file("out2/keep.txt").unwrap(), b"keep");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn failed_extraction_restores_overwritten_destination_files() {
        let dir = temp_ws("restore");
        let root = FsRoot::open(&dir).unwrap();
        root.mkdir("out", true).unwrap();
        root.write_file_with_mode("out/existing.txt", b"original", 0o751, true)
            .unwrap();
        let tar = build_tar(&[
            ("existing.txt", 0o644, b'0', b"overwritten"),
            ("new/partial.txt", 0o644, b'0', b"new"),
            ("bad-link", 0o777, b'2', b""),
        ]);
        let err = extract_tar(&root, "out", &tar, &ArchiveLimits::default()).unwrap_err();
        assert_eq!(err.code(), "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY");
        assert_eq!(root.read_file("out/existing.txt").unwrap(), b"original");
        let st = root.stat("out/existing.txt").unwrap();
        assert_eq!(st.mode & 0o7777, 0o751);
        assert!(!root.exists("out/new/partial.txt"));
        assert!(!root.exists("out/new"));
        assert!(root.exists("out"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rejects_bad_checksum_and_truncation() {
        let dir = temp_ws("corrupt");
        let root = FsRoot::open(&dir).unwrap();
        let mut tar = build_tar(&[("a", 0o644, b'0', b"xx")]);
        tar[0] ^= 1;
        assert_eq!(
            extract_tar(&root, "out", &tar, &ArchiveLimits::default())
                .unwrap_err()
                .code(),
            "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY"
        );
        let tar = build_tar(&[("a", 0o644, b'0', b"xxxx")]);
        assert_eq!(
            extract_tar(&root, "out", &tar[..600], &ArchiveLimits::default())
                .unwrap_err()
                .code(),
            "POLYORCH_TOOL_ARCHIVE_UNSAFE_ENTRY"
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
