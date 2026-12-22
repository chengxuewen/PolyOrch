//! Minimal in-tree ELF64 little-endian parser used for binary prerequisite checks.

use crate::diag::{Diagnostic, PolyError, Result};
use crate::platform::{LibcFamily, PlatformPrereqs};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::path::Path;

const ELF_MAGIC: [u8; 4] = [0x7f, b'E', b'L', b'F'];
const ELFCLASS64: u8 = 2;
const ELFDATA2LSB: u8 = 1;
const EM_X86_64: u16 = 62;
const EM_AARCH64: u16 = 183;
const PT_LOAD: u32 = 1;
const PT_DYNAMIC: u32 = 2;
const PT_INTERP: u32 = 3;
const DT_NULL: i64 = 0;
const DT_STRTAB: i64 = 5;
const DT_STRSZ: i64 = 10;
const DT_VERNEED: i64 = 0x6fff_fffe;
const DT_VERNEEDNUM: i64 = 0x6fff_ffff;
const DT_VERDEF: i64 = 0x6fff_fffc;
const DT_VERDEFNUM: i64 = 0x6fff_fffd;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ElfMachine {
    X86_64,
    Aarch64,
    Other(u16),
}

impl ElfMachine {
    pub fn from_u16(value: u16) -> Self {
        match value {
            EM_X86_64 => Self::X86_64,
            EM_AARCH64 => Self::Aarch64,
            other => Self::Other(other),
        }
    }

    pub fn as_u16(self) -> u16 {
        match self {
            Self::X86_64 => EM_X86_64,
            Self::Aarch64 => EM_AARCH64,
            Self::Other(other) => other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ElfLibc {
    Glibc,
    Musl,
    Static,
}

impl ElfLibc {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Glibc => "glibc",
            Self::Musl => "musl",
            Self::Static => "static",
        }
    }

    pub fn family(self) -> LibcFamily {
        match self {
            Self::Glibc => LibcFamily::Glibc,
            Self::Musl => LibcFamily::Musl,
            Self::Static => LibcFamily::Static,
        }
    }
}

/// Parsed ELF prerequisite facts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElfInfo {
    pub machine: ElfMachine,
    pub libc: ElfLibc,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interpreter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glibc_min: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glibcxx_min: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cxxabi_min: Option<String>,
}

impl ElfInfo {
    /// Strongest libstdc++ symbol-version floor (GLIBCXX or CXXABI), if any.
    pub fn libstdcxx_min(&self) -> Option<String> {
        let mut best: Option<(&str, &str)> = None;
        for (prefix, value) in [
            ("GLIBCXX", self.glibcxx_min.as_deref()),
            ("CXXABI", self.cxxabi_min.as_deref()),
        ] {
            if let Some(value) = value {
                let replace = match best {
                    None => true,
                    Some((_, current)) => {
                        crate::platform::version_cmp(value, current) == Ordering::Greater
                    }
                };
                if replace {
                    best = Some((prefix, value));
                }
            }
        }
        best.map(|(prefix, value)| format!("{prefix}_{value}"))
    }

    pub fn to_prereqs(&self) -> PlatformPrereqs {
        PlatformPrereqs {
            libc: Some(self.libc.as_str().to_string()),
            glibc_min: self.glibc_min.clone(),
            libstdcxx_min: self.libstdcxx_min(),
            linux_kernel_min: None,
            distro_constraint: None,
        }
    }
}

/// True when bytes begin with ELF magic (regardless of class/endianness).
pub fn is_elf(data: &[u8]) -> bool {
    data.len() >= 4 && data[..4] == ELF_MAGIC
}

/// Read only the ELF prefix needed to detect magic/class/machine.
pub fn is_elf_file(path: &Path) -> Result<bool> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|err| PolyError::io("open binary", &err))?;
    let mut magic = [0u8; 4];
    let n = file
        .read(&mut magic)
        .map_err(|err| PolyError::io("read binary header", &err))?;
    Ok(n == 4 && magic == ELF_MAGIC)
}

/// Non-ELF policy from DESIGN §12.2.
/// * when `prereqs_required` is true: non-ELF fails `POLYORCH_PLATFORM_NON_ELF_REJECTED`;
/// * otherwise non-ELF files are accepted and not probed (`Ok(None)`).
pub fn inspect_binary(path: &Path, prereqs_required: bool) -> Result<Option<ElfInfo>> {
    let data = std::fs::read(path).map_err(|err| PolyError::io("read binary", &err))?;
    if !is_elf(&data) {
        if prereqs_required {
            return Err(non_elf_error(path));
        }
        return Ok(None);
    }
    parse_elf64_le(&data).map(Some)
}

fn non_elf_error(path: &Path) -> PolyError {
    PolyError::validation(
        Diagnostic::error(
            "POLYORCH_PLATFORM_NON_ELF_REJECTED",
            format!(
                "binary {} is not a 64-bit little-endian ELF file but declares ELF/libc prerequisites",
                path.display()
            ),
        )
        .with_detail(serde_json::json!({ "path": path.display().to_string() })),
    )
}

/// Parse a minimal ELF64 little-endian image.
pub fn parse_elf64_le(data: &[u8]) -> Result<ElfInfo> {
    if data.len() < 64 || data[..4] != ELF_MAGIC {
        return Err(malformed("not an ELF file"));
    }
    if data[4] != ELFCLASS64 || data[5] != ELFDATA2LSB {
        return Err(malformed("only ELF64 little-endian is supported"));
    }
    let e_machine = read_u16(data, 18)?;
    let e_phoff = read_u64(data, 32)? as usize;
    let e_phentsize = read_u16(data, 54)? as usize;
    let e_phnum = read_u16(data, 56)? as usize;
    if e_phentsize < 56 && e_phnum > 0 {
        return Err(malformed("ELF program header entry is too small"));
    }
    let mut loads: Vec<LoadSegment> = Vec::new();
    let mut interp: Option<String> = None;
    let mut dynamic: Option<(usize, usize)> = None;
    for index in 0..e_phnum {
        let offset = e_phoff
            .checked_add(
                index
                    .checked_mul(e_phentsize)
                    .ok_or_else(|| malformed("phoff overflow"))?,
            )
            .ok_or_else(|| malformed("phoff overflow"))?;
        if offset + 56 > data.len() {
            return Err(malformed("program header outside file"));
        }
        let p_type = read_u32(data, offset)?;
        let p_offset = read_u64(data, offset + 8)? as usize;
        let p_vaddr = read_u64(data, offset + 16)?;
        let p_filesz = read_u64(data, offset + 32)? as usize;
        match p_type {
            PT_LOAD => loads.push(LoadSegment {
                p_offset,
                p_vaddr,
                p_filesz,
            }),
            PT_INTERP => {
                let bytes = slice_checked(data, p_offset, p_filesz)?;
                let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
                if end > 0 {
                    interp = Some(String::from_utf8_lossy(&bytes[..end]).into_owned());
                }
            }
            PT_DYNAMIC => {
                // Size comes from DT_NULL scan; keep start and a bounded max from segment filesz.
                dynamic = Some((p_offset, p_filesz));
            }
            _ => {}
        }
    }

    let mut glibc_min: Option<String> = None;
    let mut glibcxx_min: Option<String> = None;
    let mut cxxabi_min: Option<String> = None;
    if let Some((dyn_off, dyn_size)) = dynamic {
        parse_dynamic(
            data,
            dyn_off,
            dyn_size,
            &loads,
            &mut glibc_min,
            &mut glibcxx_min,
            &mut cxxabi_min,
        )?;
    }

    let libc = match interp.as_deref() {
        None => ElfLibc::Static,
        Some(path) if path.contains("musl") => ElfLibc::Musl,
        Some(_) => ElfLibc::Glibc,
    };
    Ok(ElfInfo {
        machine: ElfMachine::from_u16(e_machine),
        libc,
        interpreter: interp,
        glibc_min,
        glibcxx_min,
        cxxabi_min,
    })
}

#[derive(Clone, Copy)]
struct LoadSegment {
    p_offset: usize,
    p_vaddr: u64,
    p_filesz: usize,
}

impl LoadSegment {
    fn translate(&self, vaddr: u64) -> Option<usize> {
        let end = self.p_vaddr.checked_add(self.p_filesz as u64)?;
        if vaddr >= self.p_vaddr && vaddr < end {
            let delta = vaddr - self.p_vaddr;
            self.p_offset.checked_add(delta as usize)
        } else {
            None
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn parse_dynamic(
    data: &[u8],
    dyn_off: usize,
    dyn_size: usize,
    loads: &[LoadSegment],
    glibc_min: &mut Option<String>,
    glibcxx_min: &mut Option<String>,
    cxxabi_min: &mut Option<String>,
) -> Result<()> {
    if dyn_off > data.len() {
        return Err(malformed("dynamic segment outside file"));
    }
    let max_bytes = dyn_size.min(data.len() - dyn_off);
    let mut strtab_addr: Option<u64> = None;
    let mut strsz: Option<usize> = None;
    let mut verneed_addr: Option<u64> = None;
    let mut verneed_num: Option<usize> = None;
    let mut cursor = dyn_off;
    while cursor + 16 <= dyn_off + max_bytes {
        let tag = read_u64(data, cursor)? as i64;
        let value = read_u64(data, cursor + 8)?;
        if tag == DT_NULL {
            break;
        }
        match tag {
            DT_STRTAB => strtab_addr = Some(value),
            DT_STRSZ => strsz = Some(value as usize),
            DT_VERNEED => verneed_addr = Some(value),
            DT_VERNEEDNUM => verneed_num = Some(value as usize),
            _ => {}
        }
        cursor += 16;
    }
    if let (Some(verneed_addr), Some(strtab_addr)) = (verneed_addr, strtab_addr) {
        let strtab_off = translate(loads, strtab_addr)
            .ok_or_else(|| malformed("DT_STRTAB is not mapped by PT_LOAD"))?;
        let strtab_end = strsz
            .and_then(|sz| strtab_off.checked_add(sz))
            .map(|end| end.min(data.len()))
            .unwrap_or(data.len());
        if strtab_end <= strtab_off || strtab_end > data.len() {
            return Err(malformed("DT_STRTAB outside file"));
        }
        let mut verneed_off = translate(loads, verneed_addr)
            .ok_or_else(|| malformed("DT_VERNEED is not mapped by PT_LOAD"))?;
        let count = verneed_num.unwrap_or(0).min(1024);
        for _ in 0..count {
            if verneed_off + 16 > data.len() {
                return Err(malformed("verneed entry outside file"));
            }
            let vn_cnt = read_u16(data, verneed_off + 2)? as usize;
            let vn_aux = read_u32(data, verneed_off + 8)? as usize;
            let vn_next = read_u32(data, verneed_off + 12)? as usize;
            let mut aux_off = verneed_off
                .checked_add(vn_aux)
                .ok_or_else(|| malformed("verneed aux overflow"))?;
            for _ in 0..vn_cnt.min(4096) {
                if aux_off + 16 > data.len() {
                    return Err(malformed("vernaux entry outside file"));
                }
                let vna_name = read_u32(data, aux_off + 8)? as usize;
                let vna_next = read_u32(data, aux_off + 12)? as usize;
                let name_off = strtab_off
                    .checked_add(vna_name)
                    .ok_or_else(|| malformed("version name offset overflow"))?;
                if name_off < strtab_end {
                    let name = cstr(&data[name_off..strtab_end]);
                    record_version(name, glibc_min, glibcxx_min, cxxabi_min);
                }
                if vna_next == 0 {
                    break;
                }
                aux_off = aux_off
                    .checked_add(vna_next)
                    .ok_or_else(|| malformed("vernaux next overflow"))?;
            }
            if vn_next == 0 {
                break;
            }
            verneed_off = verneed_off
                .checked_add(vn_next)
                .ok_or_else(|| malformed("verneed next overflow"))?;
        }
    }
    Ok(())
}

fn record_version(
    name: &str,
    glibc_min: &mut Option<String>,
    glibcxx_min: &mut Option<String>,
    cxxabi_min: &mut Option<String>,
) {
    if let Some(version) = name.strip_prefix("GLIBC_") {
        if version.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
            update_max(glibc_min, version);
        }
    } else if let Some(version) = name.strip_prefix("GLIBCXX_") {
        if version.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
            update_max(glibcxx_min, version);
        }
    } else if let Some(version) = name.strip_prefix("CXXABI_") {
        if version.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
            update_max(cxxabi_min, version);
        }
    }
}

fn update_max(slot: &mut Option<String>, candidate: &str) {
    let replace = match slot.as_deref() {
        None => true,
        Some(current) => crate::platform::version_cmp(candidate, current) == Ordering::Greater,
    };
    if replace {
        *slot = Some(candidate.to_string());
    }
}

fn translate(loads: &[LoadSegment], addr: u64) -> Option<usize> {
    loads.iter().find_map(|segment| segment.translate(addr))
}

fn cstr(bytes: &[u8]) -> &str {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    std::str::from_utf8(&bytes[..end]).unwrap_or("")
}

fn slice_checked(data: &[u8], offset: usize, len: usize) -> Result<&[u8]> {
    let end = offset
        .checked_add(len)
        .ok_or_else(|| malformed("slice overflow"))?;
    data.get(offset..end)
        .ok_or_else(|| malformed("slice outside file"))
}

fn read_u16(data: &[u8], offset: usize) -> Result<u16> {
    let bytes = slice_checked(data, offset, 2)?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn read_u32(data: &[u8], offset: usize) -> Result<u32> {
    let bytes = slice_checked(data, offset, 4)?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn read_u64(data: &[u8], offset: usize) -> Result<u64> {
    let bytes = slice_checked(data, offset, 8)?;
    Ok(u64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]))
}

fn malformed(message: &str) -> PolyError {
    PolyError::validation(Diagnostic::error(
        "POLYORCH_PLATFORM_NON_ELF_REJECTED",
        format!("malformed ELF64 image: {message}"),
    ))
}

/// Read a shared library's defined GLIBCXX/CXXABI symbol-version maxima
/// from its ELF64 little-endian GNU version-definition table.
pub fn host_libstdcxx_versions(path: &Path) -> Result<(Option<String>, Option<String>)> {
    let data = std::fs::read(path).map_err(|err| PolyError::io("read libstdc++", &err))?;
    if data.len() < 64 || data[..4] != ELF_MAGIC {
        return Err(malformed("not an ELF file"));
    }
    if data[4] != ELFCLASS64 || data[5] != ELFDATA2LSB {
        return Err(malformed("only ELF64 little-endian is supported"));
    }
    let e_phoff = read_u64(&data, 32)? as usize;
    let e_phentsize = read_u16(&data, 54)? as usize;
    let e_phnum = read_u16(&data, 56)? as usize;
    if e_phentsize < 56 && e_phnum > 0 {
        return Err(malformed("ELF program header entry is too small"));
    }
    let mut loads: Vec<LoadSegment> = Vec::new();
    let mut dynamic: Option<(usize, usize)> = None;
    for index in 0..e_phnum {
        let offset = e_phoff
            .checked_add(
                index
                    .checked_mul(e_phentsize)
                    .ok_or_else(|| malformed("phoff overflow"))?,
            )
            .ok_or_else(|| malformed("phoff overflow"))?;
        if offset + 56 > data.len() {
            return Err(malformed("program header outside file"));
        }
        let p_type = read_u32(&data, offset)?;
        let p_offset = read_u64(&data, offset + 8)? as usize;
        let p_vaddr = read_u64(&data, offset + 16)?;
        let p_filesz = read_u64(&data, offset + 32)? as usize;
        match p_type {
            PT_LOAD => loads.push(LoadSegment {
                p_offset,
                p_vaddr,
                p_filesz,
            }),
            PT_DYNAMIC => dynamic = Some((p_offset, p_filesz)),
            _ => {}
        }
    }
    let Some((dyn_off, dyn_size)) = dynamic else {
        return Ok((None, None));
    };
    if dyn_off > data.len() {
        return Err(malformed("dynamic segment outside file"));
    }
    let max_bytes = dyn_size.min(data.len() - dyn_off);
    let mut strtab_addr: Option<u64> = None;
    let mut strsz: Option<usize> = None;
    let mut verdef_addr: Option<u64> = None;
    let mut verdef_num: Option<usize> = None;
    let mut cursor = dyn_off;
    while cursor + 16 <= dyn_off + max_bytes {
        let tag = read_u64(&data, cursor)? as i64;
        let value = read_u64(&data, cursor + 8)?;
        if tag == DT_NULL {
            break;
        }
        match tag {
            DT_STRTAB => strtab_addr = Some(value),
            DT_STRSZ => strsz = Some(value as usize),
            DT_VERDEF => verdef_addr = Some(value),
            DT_VERDEFNUM => verdef_num = Some(value as usize),
            _ => {}
        }
        cursor += 16;
    }
    let (Some(verdef_addr), Some(strtab_addr)) = (verdef_addr, strtab_addr) else {
        return Ok((None, None));
    };
    let strtab_off = translate(&loads, strtab_addr)
        .ok_or_else(|| malformed("DT_STRTAB is not mapped by PT_LOAD"))?;
    let strtab_end = strsz
        .and_then(|sz| strtab_off.checked_add(sz))
        .map(|end| end.min(data.len()))
        .unwrap_or(data.len());
    if strtab_end <= strtab_off || strtab_end > data.len() {
        return Err(malformed("DT_STRTAB outside file"));
    }
    let mut verdef_off = translate(&loads, verdef_addr)
        .ok_or_else(|| malformed("DT_VERDEF is not mapped by PT_LOAD"))?;
    let mut glibcxx: Option<String> = None;
    let mut cxxabi: Option<String> = None;
    let mut dummy_glibc: Option<String> = None;
    let count = verdef_num.unwrap_or(0).min(1024);
    for _ in 0..count {
        if verdef_off + 20 > data.len() {
            return Err(malformed("verdef entry outside file"));
        }
        let vd_cnt = read_u16(&data, verdef_off + 6)? as usize;
        let vd_aux = read_u32(&data, verdef_off + 12)? as usize;
        let vd_next = read_u32(&data, verdef_off + 16)? as usize;
        if vd_cnt > 0 {
            let aux_off = verdef_off
                .checked_add(vd_aux)
                .ok_or_else(|| malformed("verdef aux overflow"))?;
            if aux_off + 8 > data.len() {
                return Err(malformed("verdaux entry outside file"));
            }
            let vda_name = read_u32(&data, aux_off)? as usize;
            let name_off = strtab_off
                .checked_add(vda_name)
                .ok_or_else(|| malformed("version name offset overflow"))?;
            if name_off < strtab_end {
                let name = cstr(&data[name_off..strtab_end]);
                record_version(name, &mut dummy_glibc, &mut glibcxx, &mut cxxabi);
            }
        }
        if vd_next == 0 {
            break;
        }
        verdef_off = verdef_off
            .checked_add(vd_next)
            .ok_or_else(|| malformed("verdef next overflow"))?;
    }
    Ok((glibcxx, cxxabi))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_u16(buf: &mut [u8], off: usize, v: u16) {
        buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn write_u32(buf: &mut [u8], off: usize, v: u32) {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn write_u64(buf: &mut [u8], off: usize, v: u64) {
        buf[off..off + 8].copy_from_slice(&v.to_le_bytes());
    }

    fn synthetic_elf(machine: u16, interp: Option<&str>, versions: &[&str]) -> Vec<u8> {
        // Layout: ehdr(64) phdr(3*56) at 64; interp at 0x200; strtab at 0x300;
        // dynamic at 0x400; verneed at 0x500.
        let mut elf = vec![0u8; 0x800];
        elf[..4].copy_from_slice(&ELF_MAGIC);
        elf[4] = ELFCLASS64;
        elf[5] = ELFDATA2LSB;
        write_u16(&mut elf, 18, machine);
        write_u64(&mut elf, 32, 64);
        write_u16(&mut elf, 54, 56);
        write_u16(&mut elf, 56, 3);
        // PT_LOAD mapping file offsets 0..0x800 to vaddr 0x400000.
        let load = 64;
        write_u32(&mut elf, load, PT_LOAD);
        write_u64(&mut elf, load + 8, 0);
        write_u64(&mut elf, load + 16, 0x400000);
        write_u64(&mut elf, load + 32, 0x800);
        write_u64(&mut elf, load + 40, 0x800);
        // PT_INTERP
        let interp_ph = 64 + 56;
        write_u32(&mut elf, interp_ph, PT_INTERP);
        if let Some(interp) = interp {
            write_u64(&mut elf, interp_ph + 8, 0x200);
            write_u64(&mut elf, interp_ph + 16, 0x400200);
            write_u64(&mut elf, interp_ph + 32, interp.len() as u64 + 1);
            write_u64(&mut elf, interp_ph + 40, interp.len() as u64 + 1);
            elf[0x200..0x200 + interp.len()].copy_from_slice(interp.as_bytes());
        }
        // PT_DYNAMIC
        let dyn_ph = 64 + 112;
        write_u32(&mut elf, dyn_ph, PT_DYNAMIC);
        write_u64(&mut elf, dyn_ph + 8, 0x400);
        write_u64(&mut elf, dyn_ph + 16, 0x400400);
        write_u64(&mut elf, dyn_ph + 32, 0x100);
        write_u64(&mut elf, dyn_ph + 40, 0x100);
        // String table.
        let mut strtab = Vec::new();
        let mut name_offsets = Vec::new();
        strtab.extend_from_slice(b"\0");
        for v in versions {
            name_offsets.push(strtab.len() as u32);
            strtab.extend_from_slice(v.as_bytes());
            strtab.push(0);
        }
        elf[0x300..0x300 + strtab.len()].copy_from_slice(&strtab);
        // Dynamic entries.
        let mut dyn_entries: Vec<(i64, u64)> =
            vec![(DT_STRTAB, 0x400300), (DT_STRSZ, strtab.len() as u64)];
        if !versions.is_empty() {
            dyn_entries.push((DT_VERNEED, 0x400500));
            dyn_entries.push((DT_VERNEEDNUM, 1));
        }
        dyn_entries.push((DT_NULL, 0));
        for (i, (tag, val)) in dyn_entries.iter().enumerate() {
            write_u64(&mut elf, 0x400 + i * 16, *tag as u64);
            write_u64(&mut elf, 0x400 + i * 16 + 8, *val);
        }
        if !versions.is_empty() {
            // One verneed with N aux entries.
            write_u16(&mut elf, 0x500, 1);
            write_u16(&mut elf, 0x502, versions.len() as u16);
            write_u32(&mut elf, 0x508, 16); // vn_aux
            write_u32(&mut elf, 0x50c, 0);
            let mut aux_off = 0x510;
            for (i, name_off) in name_offsets.iter().enumerate() {
                write_u32(&mut elf, aux_off + 8, *name_off);
                if i + 1 == versions.len() {
                    write_u32(&mut elf, aux_off + 12, 0);
                } else {
                    write_u32(&mut elf, aux_off + 12, 16);
                }
                aux_off += 16;
            }
        }
        elf
    }

    #[test]
    fn parses_x86_64_glibc_and_version_maxima() {
        let elf = synthetic_elf(
            EM_X86_64,
            Some("/lib64/ld-linux-x86-64.so.2"),
            &[
                "GLIBC_2.2.5",
                "GLIBC_2.34",
                "GLIBCXX_3.4.21",
                "CXXABI_1.3.13",
            ],
        );
        let info = parse_elf64_le(&elf).unwrap();
        assert_eq!(info.machine, ElfMachine::X86_64);
        assert_eq!(info.libc, ElfLibc::Glibc);
        assert_eq!(info.glibc_min.as_deref(), Some("2.34"));
        assert_eq!(info.glibcxx_min.as_deref(), Some("3.4.21"));
        assert_eq!(info.cxxabi_min.as_deref(), Some("1.3.13"));
        assert_eq!(info.libstdcxx_min(), Some("GLIBCXX_3.4.21".to_string()));
        let prereq = info.to_prereqs();
        assert_eq!(prereq.glibc_min.as_deref(), Some("2.34"));
    }

    #[test]
    fn detects_aarch64_musl_and_static() {
        let musl = parse_elf64_le(&synthetic_elf(
            EM_AARCH64,
            Some("/lib/ld-musl-aarch64.so.1"),
            &[],
        ))
        .unwrap();
        assert_eq!(musl.machine, ElfMachine::Aarch64);
        assert_eq!(musl.libc, ElfLibc::Musl);
        let static_elf = parse_elf64_le(&synthetic_elf(EM_X86_64, None, &[])).unwrap();
        assert_eq!(static_elf.libc, ElfLibc::Static);
        assert!(static_elf.interpreter.is_none());
    }

    #[test]
    fn host_libstdcxx_verdef_probe_reads_real_versions() {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        {
            let path = Path::new("/usr/lib/x86_64-linux-gnu/libstdc++.so.6");
            if path.is_file() {
                let (glibcxx, cxxabi) = host_libstdcxx_versions(path).unwrap();
                assert!(glibcxx.is_some(), "GLIBCXX versions");
                assert!(cxxabi.is_some(), "CXXABI versions");
            }
        }
    }

    #[test]
    fn derived_elf_requirements_raise_not_lower_explicit_declarations() {
        use crate::platform::{HostPlatform, LibcFamily, PlatformPrereqs};
        let elf = synthetic_elf(
            EM_X86_64,
            Some("/lib64/ld-linux-x86-64.so.2"),
            &["GLIBC_2.99", "GLIBCXX_3.4.21"],
        );
        let dir =
            std::env::temp_dir().join(format!("polyorch-elf-derived-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("binary");
        std::fs::write(&path, elf).unwrap();
        let host = HostPlatform {
            libc: Some(LibcFamily::Glibc),
            glibc: Some("2.31".into()),
            glibcxx: Some("3.4.28".into()),
            cxxabi: Some("1.3.12".into()),
            kernel: Some("5.15.0".into()),
            distro: Some(("ubuntu".into(), "20.04".into())),
        };
        // Explicit declaration only states libc=glibc; the ELF's GLIBC_2.99 must still fail.
        let declared = PlatformPrereqs::parse_str(r#"{"libc":"glibc"}"#).unwrap();
        let error = declared.inspect_binary(&path, &host, false).unwrap_err();
        assert_eq!(error.code(), "POLYORCH_PLATFORM_PREREQUISITE_UNSATISFIED");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_non_elf_and_malformed() {
        assert!(parse_elf64_le(b"not an elf").is_err());
        let mut elf = synthetic_elf(EM_X86_64, None, &[]);
        elf[4] = 1; // ELF32
        assert!(parse_elf64_le(&elf).is_err());
        let dir = std::env::temp_dir().join(format!("polyorch-elf-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("script.sh");
        std::fs::write(&script, b"#!/bin/sh\necho hi\n").unwrap();
        assert!(inspect_binary(&script, false).unwrap().is_none());
        let err = inspect_binary(&script, true).unwrap_err();
        assert_eq!(err.code(), "POLYORCH_PLATFORM_NON_ELF_REJECTED");
        std::fs::remove_dir_all(&dir).ok();
    }
}
