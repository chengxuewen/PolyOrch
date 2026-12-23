//! Canonical platforms, structured prerequisite records, and version comparison.

use crate::diag::{Diagnostic, PolyError, Result};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fmt;

pub const CANONICAL_PLATFORMS: [&str; 7] = [
    "linux-x64",
    "linux-arm64",
    "macos-x64",
    "macos-arm64",
    "windows-x64",
    "android-arm64",
    "ios-arm64",
];

pub fn is_canonical_platform(id: &str) -> bool {
    CANONICAL_PLATFORMS.contains(&id)
}

pub fn host_platform_id() -> &'static str {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "linux-x64"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "linux-arm64"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "macos-x64"
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "macos-arm64"
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "windows-x64"
    }
    #[cfg(all(target_os = "android", target_arch = "aarch64"))]
    {
        "android-arm64"
    }
    #[cfg(all(target_os = "ios", target_arch = "aarch64"))]
    {
        "ios-arm64"
    }
    #[cfg(not(any(
        all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
        all(
            target_os = "macos",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "android", target_arch = "aarch64"),
        all(target_os = "ios", target_arch = "aarch64")
    )))]
    {
        "linux-x64"
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LibcFamily {
    #[default]
    Glibc,
    Musl,
    Static,
}

impl LibcFamily {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "glibc" => Some(Self::Glibc),
            "musl" => Some(Self::Musl),
            "static" => Some(Self::Static),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Glibc => "glibc",
            Self::Musl => "musl",
            Self::Static => "static",
        }
    }
}

impl fmt::Display for LibcFamily {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DistroConstraint {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_min: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_max: Option<String>,
}

/// Structured platform prerequisite record (provenance.schema.json platformPrereqs).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlatformPrereqs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub libc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glibc_min: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub libstdcxx_min: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linux_kernel_min: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distro_constraint: Option<DistroConstraint>,
}

impl PlatformPrereqs {
    pub fn is_empty(&self) -> bool {
        self.libc.is_none()
            && self.glibc_min.is_none()
            && self.libstdcxx_min.is_none()
            && self.linux_kernel_min.is_none()
            && self.distro_constraint.is_none()
    }

    pub fn parse_json(value: &serde_json::Value) -> Result<Self> {
        let parsed: Self = serde_json::from_value(value.clone()).map_err(|err| {
            PolyError::validation(
                Diagnostic::error(
                    "POLYORCH_CONFIG_INVALID_VALUE",
                    format!("invalid platform prerequisites: {err}"),
                )
                .with_detail(value.clone()),
            )
        })?;
        parsed.validate()?;
        Ok(parsed)
    }

    pub fn parse_str(text: &str) -> Result<Self> {
        let value: serde_json::Value = serde_json::from_str(text).map_err(|err| {
            PolyError::validation(Diagnostic::error(
                "POLYORCH_CONFIG_INVALID_SYNTAX",
                format!("invalid platform prerequisites JSON: {err}"),
            ))
        })?;
        Self::parse_json(&value)
    }

    pub fn validate(&self) -> Result<()> {
        if let Some(libc) = &self.libc {
            if LibcFamily::parse(libc).is_none() {
                return Err(invalid_value(format!(
                    "libc must be glibc, musl, or static (got {libc:?})"
                )));
            }
        }
        if let Some(glibc) = &self.glibc_min {
            if !is_short_version(glibc) {
                return Err(invalid_value(format!(
                    "glibc_min must be <major>.<minor>[.<patch>] (got {glibc:?})"
                )));
            }
        }
        if let Some(libstdcxx) = &self.libstdcxx_min {
            let (prefix, version) = libstdcxx.split_once('_').ok_or_else(|| {
                invalid_value(format!(
                    "libstdcxx_min must be GLIBCXX_<v> or CXXABI_<v> (got {libstdcxx:?})"
                ))
            })?;
            if !matches!(prefix, "GLIBCXX" | "CXXABI") || !is_short_version(version) {
                return Err(invalid_value(format!(
                    "libstdcxx_min must be GLIBCXX_<v> or CXXABI_<v> (got {libstdcxx:?})"
                )));
            }
        }
        if let Some(kernel) = &self.linux_kernel_min {
            if !is_short_version(kernel) {
                return Err(invalid_value(format!(
                    "linux_kernel_min must be <major>.<minor>[.<patch>] (got {kernel:?})"
                )));
            }
        }
        if let Some(distro) = &self.distro_constraint {
            if !is_distro_id(&distro.id) {
                return Err(invalid_value(format!(
                    "distro_constraint.id is invalid (got {:?})",
                    distro.id
                )));
            }
            for (field, value) in [
                ("version_min", &distro.version_min),
                ("version_max", &distro.version_max),
            ] {
                if let Some(value) = value {
                    if !is_distro_version(value) {
                        return Err(invalid_value(format!(
                            "distro_constraint.{field} is invalid (got {value:?})"
                        )));
                    }
                }
            }
        }
        Ok(())
    }

    /// Check this prerequisite record against a host profile.
    pub fn check_against(&self, host: &HostPlatform) -> Result<()> {
        self.validate()?;
        let required_libc = self.libc.as_deref().and_then(LibcFamily::parse);
        let static_artifact = required_libc == Some(LibcFamily::Static);
        if let Some(required) = required_libc {
            if !static_artifact {
                let Some(host_libc) = host.libc else {
                    return Err(unsatisfied(
                        format!("requires libc {required}, host libc is unknown"),
                        self,
                    ));
                };
                if required != host_libc {
                    return Err(unsatisfied(
                        format!("requires libc {required}, host provides {host_libc}"),
                        self,
                    ));
                }
            }
        }
        if !static_artifact {
            if let Some(glibc_min) = &self.glibc_min {
                match &host.glibc {
                    Some(host_glibc) => {
                        if version_cmp(host_glibc, glibc_min) == Ordering::Less {
                            return Err(unsatisfied(
                                format!(
                                    "requires glibc >= {glibc_min}, host provides {host_glibc}"
                                ),
                                self,
                            ));
                        }
                    }
                    None => {
                        return Err(unsatisfied(
                            format!("requires glibc >= {glibc_min}, host glibc is unknown"),
                            self,
                        ));
                    }
                }
            }
        }
        if let Some(libstdcxx_min) = &self.libstdcxx_min {
            let (prefix, version) = libstdcxx_min.split_once('_').unwrap_or((libstdcxx_min, ""));
            let host_version = match prefix {
                "GLIBCXX" => host.glibcxx.as_deref(),
                "CXXABI" => host.cxxabi.as_deref(),
                _ => None,
            };
            match host_version {
                Some(host_version) if version_cmp(host_version, version) != Ordering::Less => {}
                Some(host_version) => {
                    return Err(unsatisfied(
                        format!("requires {libstdcxx_min}, host provides {prefix}_{host_version}"),
                        self,
                    ));
                }
                None => {
                    return Err(unsatisfied(
                        format!("requires {libstdcxx_min}, host provides no {prefix}"),
                        self,
                    ));
                }
            }
        }
        if let Some(kernel_min) = &self.linux_kernel_min {
            match &host.kernel {
                Some(host_kernel) if version_cmp(host_kernel, kernel_min) != Ordering::Less => {}
                Some(host_kernel) => {
                    return Err(unsatisfied(
                        format!(
                            "requires Linux kernel >= {kernel_min}, host provides {host_kernel}"
                        ),
                        self,
                    ));
                }
                None => {
                    return Err(unsatisfied(
                        format!("requires Linux kernel >= {kernel_min}, host kernel is unknown"),
                        self,
                    ));
                }
            }
        }
        if let Some(constraint) = &self.distro_constraint {
            let Some((host_id, host_version)) = &host.distro else {
                return Err(unsatisfied(
                    format!("requires distro {}, host distro is unknown", constraint.id),
                    self,
                ));
            };
            if host_id != &constraint.id {
                return Err(unsatisfied(
                    format!("requires distro {}, host provides {host_id}", constraint.id),
                    self,
                ));
            }
            if let Some(min) = &constraint.version_min {
                if version_cmp(host_version, min) == Ordering::Less {
                    return Err(unsatisfied(
                        format!(
                            "requires distro {} >= {min}, host provides {host_version}",
                            constraint.id
                        ),
                        self,
                    ));
                }
            }
            if let Some(max) = &constraint.version_max {
                if version_cmp(host_version, max) != Ordering::Less {
                    return Err(unsatisfied(
                        format!(
                            "requires distro {} < {max}, host provides {host_version}",
                            constraint.id
                        ),
                        self,
                    ));
                }
            }
        }
        Ok(())
    }
}

/// Host facts used to evaluate compatibility requirements.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostPlatform {
    pub libc: Option<LibcFamily>,
    /// Host glibc version (`major.minor`).
    pub glibc: Option<String>,
    /// Maximum GLIBCXX version from the host libstdc++ (without prefix).
    pub glibcxx: Option<String>,
    /// Maximum CXXABI version from the host libstdc++ (without prefix).
    pub cxxabi: Option<String>,
    pub kernel: Option<String>,
    pub distro: Option<(String, String)>,
}

impl HostPlatform {
    pub fn new(libc: LibcFamily) -> Self {
        Self {
            libc: Some(libc),
            ..Self::default()
        }
    }

    /// Probe the current Linux host profile (libc/glibc, libstdc++ symbol
    /// versions, kernel, and os-release id/version). Other hosts return a
    /// minimal profile without invented facts.
    pub fn probe_host() -> Self {
        #[cfg(target_os = "linux")]
        {
            let libc = if cfg!(target_env = "musl") {
                LibcFamily::Musl
            } else {
                LibcFamily::Glibc
            };
            let glibc = probe_glibc_version();
            let (glibcxx, cxxabi) = probe_host_libstdcxx();
            let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
                .ok()
                .and_then(|text| kernel_prefix(text.trim()));
            let distro = std::fs::read_to_string("/etc/os-release")
                .ok()
                .and_then(|text| parse_os_release(&text));
            Self {
                libc: Some(libc),
                glibc,
                glibcxx,
                cxxabi,
                kernel,
                distro,
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            Self::default()
        }
    }
}

impl PlatformPrereqs {
    /// Probe an ELF artifact and check both explicit declarations and derived
    /// ELF requirements against the host. Explicit declarations may raise but
    /// never lower the detected requirements.
    pub fn inspect_binary(
        &self,
        path: &std::path::Path,
        host: &HostPlatform,
        require_elf: bool,
    ) -> Result<Option<crate::elf::ElfInfo>> {
        let elf_required = require_elf
            || self.libc.as_deref().is_some_and(|libc| libc != "static")
            || self.glibc_min.is_some()
            || self.libstdcxx_min.is_some();
        let info = crate::elf::inspect_binary(path, elf_required)?;
        self.check_against(host)?;
        if let Some(info) = &info {
            check_elf_against(info, host, self)?;
        }
        Ok(info)
    }
}

fn host_elf_machine() -> Option<crate::elf::ElfMachine> {
    #[cfg(target_arch = "x86_64")]
    {
        Some(crate::elf::ElfMachine::X86_64)
    }
    #[cfg(target_arch = "aarch64")]
    {
        Some(crate::elf::ElfMachine::Aarch64)
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        None
    }
}

fn check_elf_against(
    info: &crate::elf::ElfInfo,
    host: &HostPlatform,
    declared: &PlatformPrereqs,
) -> Result<()> {
    if let Some(expected) = host_elf_machine() {
        if info.machine != expected {
            return Err(unsatisfied(
                format!(
                    "ELF e_machine {} does not match host e_machine {}",
                    info.machine.as_u16(),
                    expected.as_u16()
                ),
                declared,
            ));
        }
    }
    let elf_prereqs = info.to_prereqs();
    if elf_prereqs.libc.as_deref() != Some("static") {
        if let Some(required) = elf_prereqs.libc.as_deref().and_then(LibcFamily::parse) {
            let Some(host_libc) = host.libc else {
                return Err(unsatisfied(
                    format!("ELF requires libc {required}, host libc is unknown"),
                    declared,
                ));
            };
            if required != host_libc {
                return Err(unsatisfied(
                    format!("ELF requires libc {required}, host provides {host_libc}"),
                    declared,
                ));
            }
        }
        if let Some(glibc_min) = &info.glibc_min {
            match &host.glibc {
                Some(host_glibc) if version_cmp(host_glibc, glibc_min) != Ordering::Less => {}
                Some(host_glibc) => {
                    return Err(unsatisfied(
                        format!("ELF requires glibc >= {glibc_min}, host provides {host_glibc}"),
                        declared,
                    ));
                }
                None => {
                    return Err(unsatisfied(
                        format!("ELF requires glibc >= {glibc_min}, host glibc is unknown"),
                        declared,
                    ));
                }
            }
        }
    }
    for (label, required, found) in [
        (
            "GLIBCXX",
            info.glibcxx_min.as_deref(),
            host.glibcxx.as_deref(),
        ),
        ("CXXABI", info.cxxabi_min.as_deref(), host.cxxabi.as_deref()),
    ] {
        if let Some(required) = required {
            match found {
                Some(found) if version_cmp(found, required) != Ordering::Less => {}
                Some(found) => {
                    return Err(unsatisfied(
                        format!("ELF requires {label}_{required}, host provides {label}_{found}"),
                        declared,
                    ));
                }
                None => {
                    return Err(unsatisfied(
                        format!("ELF requires {label}_{required}, host provides no {label}"),
                        declared,
                    ));
                }
            }
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn probe_glibc_version() -> Option<String> {
    #[cfg(target_env = "gnu")]
    {
        unsafe {
            let ptr = libc::gnu_get_libc_version();
            if !ptr.is_null() {
                let text = std::ffi::CStr::from_ptr(ptr).to_string_lossy();
                let mut parts = text.split('.');
                if let (Some(major), Some(minor)) = (parts.next(), parts.next()) {
                    if !major.is_empty() && !minor.is_empty() {
                        return Some(format!("{major}.{minor}"));
                    }
                }
            }
        }
    }
    None
}

fn probe_host_libstdcxx() -> (Option<String>, Option<String>) {
    for candidate in [
        "/usr/lib/x86_64-linux-gnu/libstdc++.so.6",
        "/usr/lib/aarch64-linux-gnu/libstdc++.so.6",
        "/usr/lib64/libstdc++.so.6",
        "/lib64/libstdc++.so.6",
        "/usr/lib/libstdc++.so.6",
        "/lib/libstdc++.so.6",
    ] {
        let path = std::path::Path::new(candidate);
        if path.is_file() {
            if let Ok(versions) = crate::elf::host_libstdcxx_versions(path) {
                if versions.0.is_some() || versions.1.is_some() {
                    return versions;
                }
            }
        }
    }
    (None, None)
}

fn kernel_prefix(text: &str) -> Option<String> {
    let core = text.split(['-', '+']).next().unwrap_or(text);
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() >= 2
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    {
        Some(parts.join("."))
    } else {
        None
    }
}

/// Parse the `ID` and `VERSION_ID` fields from os-release text.
pub fn parse_os_release(text: &str) -> Option<(String, String)> {
    let mut id = None;
    let mut version = None;
    for line in text.lines() {
        let line = line.trim();
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"').trim_matches('\'');
        match key {
            "ID" => id = Some(value.to_string()),
            "VERSION_ID" => version = Some(value.to_string()),
            _ => {}
        }
    }
    id.zip(version)
}

pub fn satisfied(prereqs: &PlatformPrereqs, host: &HostPlatform) -> bool {
    prereqs.check_against(host).is_ok()
}

fn invalid_value(message: String) -> PolyError {
    PolyError::validation(Diagnostic::error("POLYORCH_CONFIG_INVALID_VALUE", message))
}

fn unsatisfied(message: String, prereqs: &PlatformPrereqs) -> PolyError {
    let detail = serde_json::to_value(prereqs).unwrap_or(serde_json::Value::Null);
    PolyError::validation(
        Diagnostic::error("POLYORCH_PLATFORM_PREREQUISITE_UNSATISFIED", message)
            .with_help("Use a host or artifact built for a compatible platform/libc baseline.")
            .with_detail(detail),
    )
}

fn is_short_version(value: &str) -> bool {
    let parts: Vec<&str> = value.split('.').collect();
    (parts.len() == 2 || parts.len() == 3) && parts.iter().all(|p| is_u64(p))
}

fn is_u64(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

fn is_distro_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        return false;
    }
    let first = bytes[0];
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-'))
}

fn is_distro_version(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes[0].is_ascii_digit()
        && bytes.iter().all(|b| {
            b.is_ascii_digit() || b.is_ascii_alphabetic() || matches!(b, b'.' | b'_' | b'-')
        })
}

/// Compare two dot-separated versions numerically; numeric prefix before letters wins.
pub fn version_cmp(a: &str, b: &str) -> Ordering {
    let mut a_parts = a.split('.');
    let mut b_parts = b.split('.');
    loop {
        match (a_parts.next(), b_parts.next()) {
            (None, None) => return Ordering::Equal,
            (Some(x), Some(y)) => {
                let ord = compare_segment(x, y);
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), None) => {
                let ord = compare_segment(x, "0");
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (None, Some(y)) => {
                let ord = compare_segment("0", y);
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

fn compare_segment(a: &str, b: &str) -> Ordering {
    let (a_num, a_rest) = split_segment(a);
    let (b_num, b_rest) = split_segment(b);
    a_num.cmp(&b_num).then_with(|| a_rest.cmp(b_rest))
}

fn split_segment(s: &str) -> (u64, &str) {
    let idx = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let (num, rest) = s.split_at(idx);
    (num.parse().unwrap_or(0), rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare_handles_dot_segments() {
        assert_eq!(version_cmp("2.38", "2.39"), Ordering::Less);
        assert_eq!(version_cmp("3.4.21", "3.4.9"), Ordering::Greater);
        assert_eq!(version_cmp("2.38", "2.38.0"), Ordering::Equal);
        assert_eq!(version_cmp("24.04", "24.4"), Ordering::Equal);
    }

    #[test]
    fn parser_validates_patterns_and_denies_unknown() {
        let p = PlatformPrereqs::parse_str(
            r#"{"libc":"glibc","glibc_min":"2.34","libstdcxx_min":"GLIBCXX_3.4.21","linux_kernel_min":"5.10","distro_constraint":{"id":"ubuntu","version_min":"22.04","version_max":"24.04"}}"#,
        )
        .unwrap();
        assert_eq!(p.glibc_min.as_deref(), Some("2.34"));
        assert!(PlatformPrereqs::parse_str(r#"{"libc":"uclibc"}"#).is_err());
        assert!(PlatformPrereqs::parse_str(r#"{"libc":"glibc","extra":1}"#).is_err());
        assert!(PlatformPrereqs::parse_str(r#"{"glibc_min":"2"}"#).is_err());
        assert_eq!(
            PlatformPrereqs::parse_str(r#"{"libc":"glibc","glibc_min":"2.2.5"}"#)
                .unwrap()
                .glibc_min
                .as_deref(),
            Some("2.2.5")
        );
        assert!(PlatformPrereqs::parse_str(r#"{"libstdcxx_min":"GLIBC_2.34"}"#).is_err());
    }

    #[test]
    fn host_probe_reports_real_linux_facts() {
        #[cfg(target_os = "linux")]
        {
            let host = HostPlatform::probe_host();
            assert!(matches!(
                host.libc,
                Some(LibcFamily::Glibc | LibcFamily::Musl)
            ));
            assert!(host.kernel.is_some(), "kernel probe");
            if host.libc == Some(LibcFamily::Glibc) {
                assert!(host.glibc.is_some(), "glibc probe");
            }
            assert!(host.distro.is_some() || !std::path::Path::new("/etc/os-release").exists());
        }
    }

    #[test]
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    fn inspect_binary_derives_and_checks_elf_against_host() {
        let host = HostPlatform::probe_host();
        let exe = std::env::current_exe().unwrap();
        let declared = PlatformPrereqs::parse_str(r#"{"libc":"glibc"}"#).unwrap();
        let info = declared.inspect_binary(&exe, &host, false).unwrap();
        if host.libc == Some(LibcFamily::Glibc) {
            assert!(info.is_some());
        }
        let too_new = PlatformPrereqs::parse_str(r#"{"libc":"glibc","glibc_min":"99.0"}"#).unwrap();
        let error = too_new.inspect_binary(&exe, &host, false).unwrap_err();
        assert_eq!(error.code(), "POLYORCH_PLATFORM_PREREQUISITE_UNSATISFIED");

        // A valid ELF64 header for a different e_machine is rejected before use.
        let mut cross = vec![0u8; 64];
        cross[..4].copy_from_slice(&[0x7f, b'E', b'L', b'F']);
        cross[4] = 2;
        cross[5] = 1;
        let other_machine: u16 = if cfg!(target_arch = "aarch64") {
            62
        } else {
            183
        };
        cross[18..20].copy_from_slice(&other_machine.to_le_bytes());
        let cross_path = std::env::temp_dir().join(format!(
            "polyorch-platform-cross-elf-{}",
            std::process::id()
        ));
        std::fs::write(&cross_path, &cross).unwrap();
        let empty = PlatformPrereqs::default();
        let error = empty.inspect_binary(&cross_path, &host, true).unwrap_err();
        assert_eq!(error.code(), "POLYORCH_PLATFORM_PREREQUISITE_UNSATISFIED");
        let _ = std::fs::remove_file(&cross_path);

        let dir =
            std::env::temp_dir().join(format!("polyorch-platform-elf-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("fake-binary");
        std::fs::write(&script, b"#!/bin/sh\nexit 0\n").unwrap();
        let error = declared.inspect_binary(&script, &host, false).unwrap_err();
        assert_eq!(error.code(), "POLYORCH_PLATFORM_NON_ELF_REJECTED");
        let no_elf =
            PlatformPrereqs::parse_str(r#"{"libc":"glibc","linux_kernel_min":"1.0"}"#).unwrap();
        // linux_kernel_min alone does not force ELF inspection, but libc still does here.
        assert!(no_elf.inspect_binary(&script, &host, false).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn static_skips_libc_and_host_probe_parses_os_release() {
        let prereq = PlatformPrereqs::parse_str(r#"{"libc":"static"}"#).unwrap();
        let host = HostPlatform::new(LibcFamily::Glibc);
        assert!(prereq.check_against(&host).is_ok());
        assert_eq!(
            parse_os_release("NAME=\"Ubuntu\"\nID=ubuntu\nVERSION_ID=\"22.04\"\n"),
            Some(("ubuntu".into(), "22.04".into()))
        );
        assert_eq!(kernel_prefix("6.1.0-13-amd64"), Some("6.1.0".into()));
    }

    #[test]
    fn checks_host_satisfaction_and_upper_bound() {
        let prereq = PlatformPrereqs::parse_str(
            r#"{"libc":"glibc","glibc_min":"2.34","libstdcxx_min":"CXXABI_1.3.13","linux_kernel_min":"5.10.0","distro_constraint":{"id":"ubuntu","version_min":"22.04","version_max":"24.04"}}"#,
        )
        .unwrap();
        let host = HostPlatform {
            libc: Some(LibcFamily::Glibc),
            glibc: Some("2.36".into()),
            glibcxx: Some("3.4.30".into()),
            cxxabi: Some("1.3.13".into()),
            kernel: Some("6.1.0".into()),
            distro: Some(("ubuntu".into(), "24.04".into())),
        };
        // version_max is exclusive.
        let err = prereq.check_against(&host).unwrap_err();
        assert_eq!(err.code(), "POLYORCH_PLATFORM_PREREQUISITE_UNSATISFIED");
        let ok_host = HostPlatform {
            distro: Some(("ubuntu".into(), "22.04.4".into())),
            ..host
        };
        assert!(prereq.check_against(&ok_host).is_ok());
    }
}
