//! Built-in official-tool device providers (Android adb/emulator, Apple xcrun).
//! All calls use fixed argv, no shell, clean env from the selected profile binding.

use polyorch_config::DeviceProfile;
use polyorch_core::device::{
    canonical_identity, map_android_state, map_ios_state, normalize_model, normalize_runtime,
    DeviceInventoryItem, DeviceResolution, DeviceState,
};
use polyorch_core::device_spawn::spawn_detached;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct DeviceError {
    pub code: String,
    pub message: String,
}

impl DeviceError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for DeviceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for DeviceError {}

#[derive(Debug, Clone)]
pub struct DeviceContext {
    pub env: BTreeMap<String, String>,
    pub workspace_root: PathBuf,
    pub host_platform: String,
}

const MAX_DEVICE_LINE_BYTES: usize = 8 * 1024;
const MAX_DEVICE_LINES: usize = 4096;
const MAX_DEVICE_ID_BYTES: usize = 256;
const MAX_DEVICE_NAME_BYTES: usize = 512;

fn sanitize_control_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\n' | '\t' => out.push(ch),
            _ if ch.is_control() => {
                let code = ch as u32;
                if code <= 0xff {
                    out.push_str(&format!("\\x{code:02x}"));
                } else {
                    out.push_str(&format!("\\u{{{code:x}}}"));
                }
            }
            _ => out.push(ch),
        }
    }
    out
}

fn bounded_tool_text(bytes: &[u8], program: &str) -> Result<String, DeviceError> {
    let text = String::from_utf8_lossy(bytes);
    let mut lines = 0usize;
    for line in text.split('\n') {
        lines += 1;
        if line.len() > MAX_DEVICE_LINE_BYTES {
            return Err(DeviceError::new(
                "POLYORCH_DEVICE_OPERATION_FAILED",
                format!(
                    "`{program}` output line exceeds {MAX_DEVICE_LINE_BYTES} bytes; refusing to parse"
                ),
            ));
        }
    }
    if lines > MAX_DEVICE_LINES {
        return Err(DeviceError::new(
            "POLYORCH_DEVICE_OPERATION_FAILED",
            format!("`{program}` output exceeds {MAX_DEVICE_LINES} lines; refusing to parse"),
        ));
    }
    Ok(sanitize_control_text(&text))
}

fn sanitize_optional(value: &Option<String>) -> Option<String> {
    value.as_deref().map(sanitize_control_text)
}

fn validate_inventory_bounds(items: &mut [DeviceInventoryItem]) -> Result<(), DeviceError> {
    for item in items {
        item.avd = sanitize_optional(&item.avd);
        item.serial = sanitize_optional(&item.serial);
        item.udid = sanitize_optional(&item.udid);
        item.model = sanitize_optional(&item.model);
        item.name = sanitize_optional(&item.name);
        item.runtime = sanitize_optional(&item.runtime);
        item.os_version = sanitize_optional(&item.os_version);
        for (field, value, limit) in [
            ("avd", item.avd.as_deref(), MAX_DEVICE_NAME_BYTES),
            ("serial", item.serial.as_deref(), MAX_DEVICE_ID_BYTES),
            ("udid", item.udid.as_deref(), MAX_DEVICE_ID_BYTES),
            ("model", item.model.as_deref(), MAX_DEVICE_ID_BYTES),
            ("name", item.name.as_deref(), MAX_DEVICE_NAME_BYTES),
            ("runtime", item.runtime.as_deref(), MAX_DEVICE_NAME_BYTES),
            ("osVersion", item.os_version.as_deref(), MAX_DEVICE_ID_BYTES),
        ] {
            if let Some(value) = value {
                if value.len() > limit {
                    return Err(DeviceError::new(
                        "POLYORCH_DEVICE_OPERATION_FAILED",
                        format!("device inventory field `{field}` exceeds {limit} bytes"),
                    ));
                }
            }
        }
    }
    Ok(())
}

fn run_tool(program: &str, args: &[String], ctx: &DeviceContext) -> Result<Output, DeviceError> {
    let out = Command::new(program)
        .args(args)
        .env_clear()
        .envs(&ctx.env)
        .current_dir(&ctx.workspace_root)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                DeviceError::new(
                    "POLYORCH_DEVICE_TOOL_MISSING",
                    format!(
                        "required device tool `{program}` was not found in the selected env PATH"
                    ),
                )
            } else {
                DeviceError::new(
                    "POLYORCH_DEVICE_OPERATION_FAILED",
                    format!("cannot run `{program}`: {err}"),
                )
            }
        })?;
    Ok(out)
}

fn run_ok(program: &str, args: &[String], ctx: &DeviceContext) -> Result<String, DeviceError> {
    let out = run_tool(program, args, ctx)?;
    if out.status.success() {
        bounded_tool_text(&out.stdout, program)
    } else {
        let stderr = bounded_tool_text(&out.stderr, program)?.trim().to_string();
        let stdout = bounded_tool_text(&out.stdout, program)?.trim().to_string();
        let detail = if stderr.is_empty() { stdout } else { stderr };
        Err(DeviceError::new(
            "POLYORCH_DEVICE_OPERATION_FAILED",
            format!("`{program} {}` failed: {detail}", args.join(" ")),
        )
        .with_detail(detail))
    }
}

impl DeviceError {
    fn with_detail(mut self, detail: String) -> Self {
        let lower = detail.to_ascii_lowercase();
        if detail.contains("INSTALL_FAILED_UPDATE_INCOMPATIBLE")
            || detail.contains("INSTALL_FAILED_NO_MATCHING_ABIS")
        {
            self.code = "POLYORCH_DEVICE_OPERATION_FAILED".into();
        } else if lower.contains("not signed")
            || lower.contains("signing")
            || lower.contains("provisioning")
            || lower.contains("code sign")
        {
            self.code = "POLYORCH_DEVICE_SIGNING_REQUIRED".into();
        } else if lower.contains("unauthorized") {
            self.code = "POLYORCH_DEVICE_UNAUTHORIZED".into();
        } else if lower.contains("not found") && lower.contains("device") {
            self.code = "POLYORCH_DEVICE_NOT_FOUND".into();
        }
        self
    }
}

fn parse_adb_devices(text: &str) -> Vec<(String, String, Option<String>)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("List of devices") || line.starts_with('*') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(serial) = parts.next() else { continue };
        let Some(state) = parts.next() else { continue };
        let rest = line;
        let model = rest
            .split_whitespace()
            .find_map(|tok| tok.strip_prefix("model:"))
            .map(|m| m.replace('_', " "));
        out.push((serial.to_string(), state.to_string(), model));
    }
    out
}

fn adb_serial_for(item: &DeviceInventoryItem) -> Option<String> {
    item.serial.clone()
}

pub fn android_inventory(ctx: &DeviceContext) -> Result<Vec<DeviceInventoryItem>, DeviceError> {
    let devices = run_ok("adb", &["devices".into(), "-l".into()], ctx)?;
    let mut items = Vec::new();
    let mut running_avds = Vec::new();
    for (serial, state, model) in parse_adb_devices(&devices) {
        let norm = map_android_state(&state);
        let mut avd = None;
        if norm == DeviceState::Ready {
            if let Ok(out) = run_ok(
                "adb",
                &[
                    "-s".into(),
                    serial.clone(),
                    "emu".into(),
                    "avd".into(),
                    "name".into(),
                ],
                ctx,
            ) {
                let name = out.trim().lines().next().unwrap_or("").trim();
                if !name.is_empty() && name != "OK" {
                    avd = Some(name.to_string());
                }
            }
        }
        let is_emulator = avd.is_some() || serial.starts_with("emulator-");
        let kind = if is_emulator { "emulator" } else { "physical" };
        let id_key = avd.clone().unwrap_or_else(|| serial.clone());
        if let Some(name) = &avd {
            running_avds.push(name.clone());
        }
        items.push(DeviceInventoryItem {
            identity: canonical_identity("android", kind, &id_key),
            provider: "android".into(),
            kind: kind.into(),
            state: norm,
            avd,
            serial: Some(serial),
            udid: None,
            model: model.map(|m| normalize_model(&m)),
            api_level: None,
            name: None,
            runtime: None,
            os_version: None,
        });
    }
    if let Ok(avds) = run_ok("emulator", &["-list-avds".into()], ctx) {
        for avd in avds
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("INFO"))
        {
            if running_avds.iter().any(|r| r == avd) {
                continue;
            }
            items.push(DeviceInventoryItem {
                identity: canonical_identity("android", "emulator", avd),
                provider: "android".into(),
                kind: "emulator".into(),
                state: DeviceState::Stopped,
                avd: Some(avd.to_string()),
                serial: None,
                udid: None,
                model: None,
                api_level: None,
                name: None,
                runtime: None,
                os_version: None,
            });
        }
    }
    validate_inventory_bounds(&mut items)?;
    Ok(items)
}

fn host_is_macos(ctx: &DeviceContext) -> bool {
    ctx.host_platform == "macos"
}

fn parse_simctl_devices(value: &Value) -> Vec<DeviceInventoryItem> {
    let mut out = Vec::new();
    if let Some(map) = value.get("devices").and_then(Value::as_object) {
        for (runtime, list) in map {
            if let Some(arr) = list.as_array() {
                for dev in arr {
                    let udid = dev.get("udid").and_then(Value::as_str).unwrap_or("");
                    if udid.is_empty() {
                        continue;
                    }
                    let name = dev.get("name").and_then(Value::as_str).unwrap_or("");
                    let state_raw = dev.get("state").and_then(Value::as_str).unwrap_or("");
                    out.push(DeviceInventoryItem {
                        identity: canonical_identity("ios", "simulator", udid),
                        provider: "ios".into(),
                        kind: "simulator".into(),
                        state: map_ios_state(state_raw),
                        avd: None,
                        serial: None,
                        udid: Some(udid.to_string()),
                        model: None,
                        api_level: None,
                        name: Some(name.to_string()),
                        runtime: Some(normalize_runtime(runtime)),
                        os_version: None,
                    });
                }
            }
        }
    }
    out
}

fn parse_devicectl_devices(value: &Value) -> Vec<DeviceInventoryItem> {
    let mut out = Vec::new();
    let arr = value
        .get("devices")
        .and_then(Value::as_array)
        .or_else(|| value.pointer("/result/devices").and_then(Value::as_array));
    let Some(arr) = arr else { return out };
    for dev in arr {
        let id = dev
            .get("identifier")
            .or_else(|| dev.get("udid"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if id.is_empty() {
            continue;
        }
        let name = dev.get("name").and_then(Value::as_str).unwrap_or("");
        let state_raw = dev
            .get("state")
            .or_else(|| dev.get("connectionState"))
            .and_then(Value::as_str)
            .unwrap_or("available");
        let os_version = dev
            .get("osVersion")
            .or_else(|| dev.get("osVersionNumber"))
            .and_then(Value::as_str)
            .map(str::to_string);
        out.push(DeviceInventoryItem {
            identity: canonical_identity("ios", "physical", id),
            provider: "ios".into(),
            kind: "physical".into(),
            state: map_ios_state(state_raw),
            avd: None,
            serial: None,
            udid: Some(id.to_string()),
            model: None,
            api_level: None,
            name: Some(name.to_string()),
            runtime: None,
            os_version,
        });
    }
    out
}

pub fn ios_inventory(ctx: &DeviceContext) -> Result<Vec<DeviceInventoryItem>, DeviceError> {
    if !host_is_macos(ctx) {
        return Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_HOST",
            "iOS device provider requires a macOS host",
        ));
    }
    let out = run_ok(
        "xcrun",
        &[
            "simctl".into(),
            "list".into(),
            "devices".into(),
            "--json".into(),
        ],
        ctx,
    )?;
    let value: Value = serde_json::from_str(&out).map_err(|e| {
        DeviceError::new(
            "POLYORCH_DEVICE_OPERATION_FAILED",
            format!("simctl list devices --json is not valid JSON: {e}"),
        )
    })?;
    let mut items = parse_simctl_devices(&value);
    let temp_dir = ctx.workspace_root.join(".polyorch").join("tmp");
    std::fs::create_dir_all(&temp_dir).map_err(|e| {
        DeviceError::new(
            "POLYORCH_DEVICE_OPERATION_FAILED",
            format!("cannot create temp dir: {e}"),
        )
    })?;
    let temp = temp_dir.join(format!("devicectl-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&temp);
    let out = run_tool(
        "xcrun",
        &[
            "devicectl".into(),
            "list".into(),
            "devices".into(),
            "--json-output".into(),
            temp.to_string_lossy().to_string(),
        ],
        ctx,
    )?;
    let physical = if out.status.success() {
        match std::fs::metadata(&temp) {
            Ok(meta) if meta.len() as usize > MAX_DEVICE_LINES * MAX_DEVICE_LINE_BYTES => {
                let _ = std::fs::remove_file(&temp);
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_OPERATION_FAILED",
                    "devicectl inventory output exceeds bounds",
                ));
            }
            _ => {}
        }
        if let Ok(text) = std::fs::read_to_string(&temp) {
            serde_json::from_str::<Value>(&text)
                .map(|v| parse_devicectl_devices(&v))
                .unwrap_or_default()
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };
    let _ = std::fs::remove_file(&temp);
    items.extend(physical);
    validate_inventory_bounds(&mut items)?;
    Ok(items)
}

pub fn inventory_for(
    profile: &DeviceProfile,
    ctx: &DeviceContext,
) -> Result<Vec<DeviceInventoryItem>, DeviceError> {
    match profile.provider.as_str() {
        "android" => android_inventory(ctx),
        "ios" => ios_inventory(ctx),
        other => Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
            format!("unsupported provider `{other}`"),
        )),
    }
}

fn resolve_ready(
    profile: &DeviceProfile,
    ctx: &DeviceContext,
) -> Result<DeviceInventoryItem, DeviceError> {
    let inv = inventory_for(profile, ctx)?;
    match polyorch_core::device::resolve_device(profile, &inv) {
        DeviceResolution::Single(item) => {
            if item.state != DeviceState::Ready {
                let code = polyorch_core::device::precondition_error(
                    polyorch_core::device::DeviceOperation::Install,
                    item.state,
                )
                .unwrap_or("POLYORCH_DEVICE_NOT_READY");
                return Err(DeviceError::new(
                    code,
                    format!("device state is {}", item.state.as_str()),
                ));
            }
            Ok(item)
        }
        DeviceResolution::NotFound => Err(DeviceError::new(
            "POLYORCH_DEVICE_NOT_FOUND",
            "no device matched the profile selector",
        )),
        DeviceResolution::Ambiguous(items) => Err(DeviceError::new(
            "POLYORCH_DEVICE_AMBIGUOUS",
            format!("{} devices matched the profile selector", items.len()),
        )),
        DeviceResolution::UnsupportedHost => Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_HOST",
            "host is unsupported for this provider",
        )),
    }
}

fn find_avd_item(
    profile: &DeviceProfile,
    ctx: &DeviceContext,
) -> Result<DeviceInventoryItem, DeviceError> {
    let inv = inventory_for(profile, ctx)?;
    match polyorch_core::device::resolve_device(profile, &inv) {
        DeviceResolution::Single(item) => Ok(item),
        DeviceResolution::NotFound => Err(DeviceError::new(
            "POLYORCH_DEVICE_NOT_FOUND",
            "no AVD matched the profile selector",
        )),
        DeviceResolution::Ambiguous(items) => Err(DeviceError::new(
            "POLYORCH_DEVICE_AMBIGUOUS",
            format!("{} devices matched", items.len()),
        )),
        DeviceResolution::UnsupportedHost => Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_HOST",
            "unsupported host",
        )),
    }
}

pub fn start_device(
    profile: &DeviceProfile,
    ctx: &DeviceContext,
    raw_log: &Path,
) -> Result<(), DeviceError> {
    match profile.provider.as_str() {
        "android" => {
            if profile.kind != "emulator" {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
                    "android physical devices cannot be started",
                ));
            }
            let item = find_avd_item(profile, ctx)?;
            if item.state == DeviceState::Ready {
                return Ok(());
            }
            let avd = item
                .avd
                .clone()
                .or_else(|| profile.selector.avd.clone())
                .ok_or_else(|| {
                    DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "profile has no AVD name")
                })?;
            let mut args = vec!["-avd".to_string(), avd.clone()];
            args.extend(profile.boot_args.iter().cloned());
            spawn_detached(
                Path::new("emulator"),
                &args,
                &ctx.workspace_root,
                &ctx.env,
                raw_log,
            )
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    DeviceError::new(
                        "POLYORCH_DEVICE_TOOL_MISSING",
                        "required device tool `emulator` was not found in the selected env PATH",
                    )
                } else {
                    DeviceError::new(
                        "POLYORCH_DEVICE_OPERATION_FAILED",
                        format!("cannot spawn emulator: {e}"),
                    )
                }
            })?;
            let timeout = Duration::from_secs(profile.timeout_secs.unwrap_or(300) as u64);
            let deadline = Instant::now() + timeout;
            loop {
                let inv = inventory_for(profile, ctx)?;
                if let DeviceResolution::Single(cur) =
                    polyorch_core::device::resolve_device(profile, &inv)
                {
                    if cur.state == DeviceState::Ready {
                        if let Some(serial) = cur.serial.as_deref() {
                            let out = run_ok(
                                "adb",
                                &[
                                    "-s".into(),
                                    serial.to_string(),
                                    "shell".into(),
                                    "getprop".into(),
                                    "sys.boot_completed".into(),
                                ],
                                ctx,
                            )?;
                            if out.trim() == "1" {
                                return Ok(());
                            }
                        }
                    }
                }
                if Instant::now() >= deadline {
                    return Err(DeviceError::new(
                        "POLYORCH_DEVICE_BOOT_TIMEOUT",
                        format!(
                            "emulator `{avd}` did not finish booting within {}s",
                            timeout.as_secs()
                        ),
                    ));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        "ios" => {
            if !host_is_macos(ctx) {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_HOST",
                    "iOS device provider requires a macOS host",
                ));
            }
            if profile.kind != "simulator" {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
                    "iOS physical devices cannot be started",
                ));
            }
            let item = find_avd_item(profile, ctx)?;
            if item.state == DeviceState::Ready {
                return Ok(());
            }
            let udid = item.udid.clone().ok_or_else(|| {
                DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "simulator has no UDID")
            })?;
            run_ok(
                "xcrun",
                &["simctl".into(), "boot".into(), udid.clone()],
                ctx,
            )?;
            let timeout = Duration::from_secs(profile.timeout_secs.unwrap_or(300) as u64);
            let out = run_tool(
                "xcrun",
                &[
                    "simctl".into(),
                    "bootstatus".into(),
                    udid.clone(),
                    "-b".into(),
                ],
                ctx,
            )?;
            if !out.status.success() {
                let _ = timeout;
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_BOOT_TIMEOUT",
                    format!("simctl bootstatus failed for `{udid}`"),
                ));
            }
            Ok(())
        }
        other => Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
            format!("unsupported provider `{other}`"),
        )),
    }
}

pub fn stop_device(profile: &DeviceProfile, ctx: &DeviceContext) -> Result<(), DeviceError> {
    match profile.provider.as_str() {
        "android" => {
            if profile.kind != "emulator" {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
                    "android physical devices cannot be stopped",
                ));
            }
            let item = find_avd_item(profile, ctx)?;
            if item.state == DeviceState::Stopped {
                return Ok(());
            }
            let serial = adb_serial_for(&item).ok_or_else(|| {
                DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "running AVD has no serial")
            })?;
            run_ok(
                "adb",
                &["-s".into(), serial, "emu".into(), "kill".into()],
                ctx,
            )?;
            Ok(())
        }
        "ios" => {
            if !host_is_macos(ctx) {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_HOST",
                    "iOS device provider requires a macOS host",
                ));
            }
            if profile.kind != "simulator" {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
                    "iOS physical devices cannot be stopped",
                ));
            }
            let item = find_avd_item(profile, ctx)?;
            if item.state == DeviceState::Stopped {
                return Ok(());
            }
            let udid = item.udid.ok_or_else(|| {
                DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "simulator has no UDID")
            })?;
            run_ok("xcrun", &["simctl".into(), "shutdown".into(), udid], ctx)?;
            Ok(())
        }
        other => Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
            format!("unsupported provider `{other}`"),
        )),
    }
}

pub fn install_app(
    profile: &DeviceProfile,
    ctx: &DeviceContext,
    artifact_abs: &Path,
) -> Result<(), DeviceError> {
    match profile.provider.as_str() {
        "android" => {
            let item = resolve_ready(profile, ctx)?;
            let serial = adb_serial_for(&item).ok_or_else(|| {
                DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "device has no serial")
            })?;
            run_ok(
                "adb",
                &[
                    "-s".into(),
                    serial,
                    "install".into(),
                    "-r".into(),
                    artifact_abs.to_string_lossy().to_string(),
                ],
                ctx,
            )?;
            Ok(())
        }
        "ios" => {
            if !host_is_macos(ctx) {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_HOST",
                    "iOS device provider requires a macOS host",
                ));
            }
            let item = resolve_ready(profile, ctx)?;
            if profile.kind == "simulator" {
                let udid = item.udid.ok_or_else(|| {
                    DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "simulator has no UDID")
                })?;
                run_ok(
                    "xcrun",
                    &[
                        "simctl".into(),
                        "install".into(),
                        udid,
                        artifact_abs.to_string_lossy().to_string(),
                    ],
                    ctx,
                )?;
            } else {
                let id = item.udid.ok_or_else(|| {
                    DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "device has no UDID")
                })?;
                run_ok(
                    "xcrun",
                    &[
                        "devicectl".into(),
                        "device".into(),
                        "install".into(),
                        "app".into(),
                        "--device".into(),
                        id,
                        artifact_abs.to_string_lossy().to_string(),
                    ],
                    ctx,
                )?;
            }
            Ok(())
        }
        other => Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
            format!("unsupported provider `{other}`"),
        )),
    }
}

fn compose_android_component(
    app_id: &str,
    activity: Option<&str>,
) -> Result<Option<String>, DeviceError> {
    match activity {
        None => Ok(None),
        Some(a) if a.starts_with('.') => Ok(Some(format!("{app_id}/{a}"))),
        Some(a) if a.contains('/') => {
            if a.starts_with(&format!("{app_id}/")) {
                Ok(Some(a.to_string()))
            } else {
                Err(DeviceError::new(
                    "POLYORCH_DEVICE_ARTIFACT_MISMATCH",
                    format!("activity `{a}` crosses package boundary for `{app_id}`"),
                ))
            }
        }
        Some(a) => Err(DeviceError::new(
            "POLYORCH_DEVICE_ARTIFACT_MISMATCH",
            format!("activity `{a}` must be relative (.Name) or {app_id}/Name"),
        )),
    }
}

pub fn run_app(
    profile: &DeviceProfile,
    ctx: &DeviceContext,
    artifact_abs: &Path,
    app_id: &str,
    activity: Option<&str>,
) -> Result<(), DeviceError> {
    install_app(profile, ctx, artifact_abs)?;
    match profile.provider.as_str() {
        "android" => {
            let item = resolve_ready(profile, ctx)?;
            let serial = adb_serial_for(&item).ok_or_else(|| {
                DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "device has no serial")
            })?;
            let component = match compose_android_component(app_id, activity)? {
                Some(c) => c,
                None => {
                    let out = run_ok(
                        "adb",
                        &[
                            "-s".into(),
                            serial.clone(),
                            "shell".into(),
                            "cmd".into(),
                            "package".into(),
                            "resolve-activity".into(),
                            "--brief".into(),
                            app_id.to_string(),
                        ],
                        ctx,
                    )?;
                    let candidates: Vec<&str> = out
                        .lines()
                        .map(str::trim)
                        .filter(|l| l.contains('/'))
                        .collect();
                    if candidates.len() != 1 {
                        return Err(DeviceError::new(
                            "POLYORCH_DEVICE_OPERATION_FAILED",
                            format!(
                                "default entry resolution for `{app_id}` returned {} components",
                                candidates.len()
                            ),
                        ));
                    }
                    candidates[0].to_string()
                }
            };
            run_ok(
                "adb",
                &[
                    "-s".into(),
                    serial,
                    "shell".into(),
                    "am".into(),
                    "start".into(),
                    "-W".into(),
                    "-S".into(),
                    "-n".into(),
                    component,
                ],
                ctx,
            )?;
            Ok(())
        }
        "ios" => {
            if !host_is_macos(ctx) {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_HOST",
                    "iOS device provider requires a macOS host",
                ));
            }
            let item = resolve_ready(profile, ctx)?;
            let id = item.udid.ok_or_else(|| {
                DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "device has no UDID")
            })?;
            if profile.kind == "simulator" {
                run_ok(
                    "xcrun",
                    &[
                        "simctl".into(),
                        "launch".into(),
                        "--terminate-running-process".into(),
                        id,
                        app_id.to_string(),
                    ],
                    ctx,
                )?;
            } else {
                run_ok(
                    "xcrun",
                    &[
                        "devicectl".into(),
                        "device".into(),
                        "process".into(),
                        "launch".into(),
                        "--device".into(),
                        id,
                        "--terminate-existing".into(),
                        app_id.to_string(),
                    ],
                    ctx,
                )?;
            }
            Ok(())
        }
        other => Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
            format!("unsupported provider `{other}`"),
        )),
    }
}

pub fn stop_app(
    profile: &DeviceProfile,
    ctx: &DeviceContext,
    app_id: &str,
) -> Result<(), DeviceError> {
    match profile.provider.as_str() {
        "android" => {
            let item = resolve_ready(profile, ctx)?;
            let serial = adb_serial_for(&item).ok_or_else(|| {
                DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "device has no serial")
            })?;
            run_ok(
                "adb",
                &[
                    "-s".into(),
                    serial,
                    "shell".into(),
                    "am".into(),
                    "force-stop".into(),
                    app_id.to_string(),
                ],
                ctx,
            )?;
            Ok(())
        }
        "ios" => {
            if !host_is_macos(ctx) {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_HOST",
                    "iOS device provider requires a macOS host",
                ));
            }
            if profile.kind == "physical" {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
                    "iOS physical device stop-app is unsupported by this version",
                ));
            }
            let item = resolve_ready(profile, ctx)?;
            let id = item.udid.ok_or_else(|| {
                DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "simulator has no UDID")
            })?;
            run_ok(
                "xcrun",
                &["simctl".into(), "terminate".into(), id, app_id.to_string()],
                ctx,
            )?;
            Ok(())
        }
        other => Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
            format!("unsupported provider `{other}`"),
        )),
    }
}

// ---- P2/P3 operations ----

use std::io::{BufRead, IsTerminal, Write};

fn run_with_stdin(
    program: &str,
    args: &[String],
    ctx: &DeviceContext,
    input: &str,
) -> Result<Output, DeviceError> {
    let mut child = Command::new(program)
        .args(args)
        .env_clear()
        .envs(&ctx.env)
        .current_dir(&ctx.workspace_root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                DeviceError::new(
                    "POLYORCH_DEVICE_TOOL_MISSING",
                    format!(
                        "required device tool `{program}` was not found in the selected env PATH"
                    ),
                )
            } else {
                DeviceError::new(
                    "POLYORCH_DEVICE_OPERATION_FAILED",
                    format!("cannot run `{program}`: {err}"),
                )
            }
        })?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    child.wait_with_output().map_err(|e| {
        DeviceError::new(
            "POLYORCH_DEVICE_OPERATION_FAILED",
            format!("`{program}` wait failed: {e}"),
        )
    })
}

fn run_interactive(program: &str, args: &[String], ctx: &DeviceContext) -> Result<(), DeviceError> {
    let status = Command::new(program)
        .args(args)
        .env_clear()
        .envs(&ctx.env)
        .current_dir(&ctx.workspace_root)
        .status()
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                DeviceError::new(
                    "POLYORCH_DEVICE_TOOL_MISSING",
                    format!(
                        "required device tool `{program}` was not found in the selected env PATH"
                    ),
                )
            } else {
                DeviceError::new(
                    "POLYORCH_DEVICE_OPERATION_FAILED",
                    format!("cannot run `{program}`: {err}"),
                )
            }
        })?;
    if !status.success() {
        return Err(DeviceError::new(
            "POLYORCH_DEVICE_OPERATION_FAILED",
            format!("`{program} {}` failed", args.join(" ")),
        ));
    }
    Ok(())
}

pub fn logs_device(
    profile: &DeviceProfile,
    ctx: &DeviceContext,
    app_id: Option<&str>,
    follow: bool,
    lines: u32,
) -> Result<String, DeviceError> {
    match profile.provider.as_str() {
        "android" => {
            let item = resolve_ready(profile, ctx)?;
            let serial = adb_serial_for(&item).ok_or_else(|| {
                DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "device has no serial")
            })?;
            let mut args: Vec<String> = if follow {
                vec![
                    "-s".into(),
                    serial.clone(),
                    "logcat".into(),
                    "-v".into(),
                    "threadtime".into(),
                ]
            } else {
                vec![
                    "-s".into(),
                    serial.clone(),
                    "logcat".into(),
                    "-d".into(),
                    "-t".into(),
                    lines.to_string(),
                    "-v".into(),
                    "threadtime".into(),
                ]
            };
            if let Some(app) = app_id {
                let pid_out = run_ok(
                    "adb",
                    &[
                        "-s".into(),
                        serial,
                        "shell".into(),
                        "pidof".into(),
                        app.to_string(),
                    ],
                    ctx,
                )?;
                let pid = pid_out
                    .trim()
                    .lines()
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if pid.is_empty() {
                    return Err(DeviceError::new(
                        "POLYORCH_DEVICE_APP_NOT_RUNNING",
                        format!("app `{app}` is not running"),
                    ));
                }
                args.push(format!("--pid={pid}"));
            }
            if follow {
                run_interactive("adb", &args, ctx)?;
                return Ok(String::new());
            }
            run_ok("adb", &args, ctx)
        }
        "ios" => {
            if !host_is_macos(ctx) {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_HOST",
                    "iOS device provider requires a macOS host",
                ));
            }
            if profile.kind != "simulator" {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
                    "iOS physical device logs are unsupported by this version",
                ));
            }
            let item = resolve_ready(profile, ctx)?;
            let udid = item.udid.ok_or_else(|| {
                DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "simulator has no UDID")
            })?;
            let mut args = vec![
                "simctl".to_string(),
                "spawn".to_string(),
                udid,
                "log".to_string(),
            ];
            if follow {
                args.push("stream".into());
                run_interactive("xcrun", &args, ctx)?;
                return Ok(String::new());
            }
            args.push("show".into());
            args.push("--last".into());
            args.push(format!("{}s", lines.max(1)));
            run_ok("xcrun", &args, ctx)
        }
        other => Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
            format!("unsupported provider `{other}`"),
        )),
    }
}

pub fn uninstall_app(
    profile: &DeviceProfile,
    ctx: &DeviceContext,
    app_id: &str,
) -> Result<(), DeviceError> {
    match profile.provider.as_str() {
        "android" => {
            let item = resolve_ready(profile, ctx)?;
            let serial = adb_serial_for(&item).ok_or_else(|| {
                DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "device has no serial")
            })?;
            run_ok(
                "adb",
                &["-s".into(), serial, "uninstall".into(), app_id.to_string()],
                ctx,
            )?;
            Ok(())
        }
        "ios" => {
            if !host_is_macos(ctx) {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_HOST",
                    "iOS device provider requires a macOS host",
                ));
            }
            if profile.kind == "physical" {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
                    "iOS physical device uninstall is unsupported by this version",
                ));
            }
            let item = resolve_ready(profile, ctx)?;
            let udid = item.udid.ok_or_else(|| {
                DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "simulator has no UDID")
            })?;
            run_ok(
                "xcrun",
                &[
                    "simctl".into(),
                    "uninstall".into(),
                    udid,
                    app_id.to_string(),
                ],
                ctx,
            )?;
            Ok(())
        }
        other => Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
            format!("unsupported provider `{other}`"),
        )),
    }
}

pub fn forward_list(
    profile: &DeviceProfile,
    ctx: &DeviceContext,
) -> Result<Vec<(u16, u16)>, DeviceError> {
    if profile.provider != "android" {
        return Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
            "port forwarding is only supported for Android devices",
        ));
    }
    let item = find_avd_item(profile, ctx)?;
    let serial = adb_serial_for(&item)
        .ok_or_else(|| DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "device has no serial"))?;
    let out = run_ok(
        "adb",
        &[
            "-s".into(),
            serial.clone(),
            "forward".into(),
            "--list".into(),
        ],
        ctx,
    )?;
    let mut outv = Vec::new();
    for line in out.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 3 && parts[0] == serial {
            let parse_port = |s: &str| s.strip_prefix("tcp:").and_then(|p| p.parse::<u16>().ok());
            if let (Some(l), Some(r)) = (parse_port(parts[1]), parse_port(parts[2])) {
                outv.push((l, r));
            }
        }
    }
    Ok(outv)
}

pub fn forward_add(
    profile: &DeviceProfile,
    ctx: &DeviceContext,
    local: u16,
    remote: u16,
) -> Result<(), DeviceError> {
    if profile.provider != "android" {
        return Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
            "port forwarding is only supported for Android devices",
        ));
    }
    let item = find_avd_item(profile, ctx)?;
    let serial = adb_serial_for(&item)
        .ok_or_else(|| DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "device has no serial"))?;
    for (l, r) in forward_list(profile, ctx)? {
        if l == local && r != remote {
            return Err(DeviceError::new(
                "POLYORCH_DEVICE_FORWARD_CONFLICT",
                format!("local port {local} is already forwarded to remote port {r}"),
            ));
        }
        if l == local && r == remote {
            return Ok(());
        }
    }
    run_ok(
        "adb",
        &[
            "-s".into(),
            serial,
            "forward".into(),
            format!("tcp:{local}"),
            format!("tcp:{remote}"),
        ],
        ctx,
    )?;
    Ok(())
}

pub fn forward_remove(
    profile: &DeviceProfile,
    ctx: &DeviceContext,
    local: u16,
) -> Result<(), DeviceError> {
    if profile.provider != "android" {
        return Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
            "port forwarding is only supported for Android devices",
        ));
    }
    let item = find_avd_item(profile, ctx)?;
    let serial = adb_serial_for(&item)
        .ok_or_else(|| DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "device has no serial"))?;
    run_ok(
        "adb",
        &[
            "-s".into(),
            serial,
            "forward".into(),
            "--remove".into(),
            format!("tcp:{local}"),
        ],
        ctx,
    )?;
    Ok(())
}

pub fn create_device(profile: &DeviceProfile, ctx: &DeviceContext) -> Result<String, DeviceError> {
    match profile.provider.as_str() {
        "android" => {
            let prov = profile.provision.as_ref().ok_or_else(|| {
                DeviceError::new("POLYORCH_COMPAT", "profile has no provision table")
            })?;
            let avd = profile.selector.avd.clone().ok_or_else(|| {
                DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
                    "AVD profile requires avd selector",
                )
            })?;
            if let Ok(avds) = run_ok("emulator", &["-list-avds".into()], ctx) {
                if avds.lines().any(|l| l.trim() == avd) {
                    return Err(DeviceError::new(
                        "POLYORCH_DEVICE_ALREADY_EXISTS",
                        format!("AVD `{avd}` already exists"),
                    ));
                }
            }
            let device = prov.device.clone().unwrap_or_default();
            let image = prov.system_image.clone().unwrap_or_default();
            let out = run_with_stdin(
                "avdmanager",
                &[
                    "create".into(),
                    "avd".into(),
                    "-n".into(),
                    avd.clone(),
                    "-k".into(),
                    image,
                    "-d".into(),
                    device,
                ],
                ctx,
                "no\n",
            )?;
            if !out.status.success() {
                let detail = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_OPERATION_FAILED",
                    format!("avdmanager create failed: {detail}"),
                ));
            }
            Ok(avd)
        }
        "ios" => {
            if !host_is_macos(ctx) {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_HOST",
                    "iOS device provider requires a macOS host",
                ));
            }
            let prov = profile.provision.as_ref().ok_or_else(|| {
                DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
                    "profile has no provision table",
                )
            })?;
            let name = profile
                .selector
                .match_
                .as_ref()
                .and_then(|m| m.name.clone())
                .ok_or_else(|| {
                    DeviceError::new(
                        "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
                        "simulator provision requires name selector",
                    )
                })?;
            let out = run_ok(
                "xcrun",
                &[
                    "simctl".into(),
                    "create".into(),
                    name.clone(),
                    prov.device_type.clone().unwrap_or_default(),
                    prov.runtime.clone().unwrap_or_default(),
                ],
                ctx,
            )?;
            Ok(out.trim().to_string())
        }
        other => Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
            format!("unsupported provider `{other}`"),
        )),
    }
}

pub fn delete_device(profile: &DeviceProfile, ctx: &DeviceContext) -> Result<(), DeviceError> {
    match profile.provider.as_str() {
        "android" => {
            let item = find_avd_item(profile, ctx)?;
            if item.state != DeviceState::Stopped {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_DEVICE_RUNNING",
                    "device must be stopped before deletion",
                ));
            }
            let avd = item
                .avd
                .ok_or_else(|| DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "AVD has no name"))?;
            run_ok(
                "avdmanager",
                &["delete".into(), "avd".into(), "-n".into(), avd],
                ctx,
            )?;
            Ok(())
        }
        "ios" => {
            if !host_is_macos(ctx) {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_HOST",
                    "iOS device provider requires a macOS host",
                ));
            }
            let item = find_avd_item(profile, ctx)?;
            if item.state != DeviceState::Stopped {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_DEVICE_RUNNING",
                    "device must be stopped before deletion",
                ));
            }
            let udid = item.udid.ok_or_else(|| {
                DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "simulator has no UDID")
            })?;
            run_ok("xcrun", &["simctl".into(), "delete".into(), udid], ctx)?;
            Ok(())
        }
        other => Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
            format!("unsupported provider `{other}`"),
        )),
    }
}

pub fn erase_device(
    profile: &DeviceProfile,
    ctx: &DeviceContext,
    raw_log: &Path,
) -> Result<(), DeviceError> {
    match profile.provider.as_str() {
        "android" => {
            let item = find_avd_item(profile, ctx)?;
            if item.state != DeviceState::Stopped {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_DEVICE_RUNNING",
                    "device must be stopped before erase",
                ));
            }
            let avd = item
                .avd
                .ok_or_else(|| DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "AVD has no name"))?;
            spawn_detached(
                Path::new("emulator"),
                &[
                    "-avd".into(),
                    avd.clone(),
                    "-wipe-data".into(),
                    "-no-window".into(),
                ],
                &ctx.workspace_root,
                &ctx.env,
                raw_log,
            )
            .map_err(|e| {
                DeviceError::new(
                    "POLYORCH_DEVICE_OPERATION_FAILED",
                    format!("spawn erase emulator: {e}"),
                )
            })?;
            let timeout = Duration::from_secs(profile.timeout_secs.unwrap_or(300) as u64);
            let deadline = Instant::now() + timeout;
            let mut serial_to_kill = None;
            loop {
                if let Ok(inv) = inventory_for(profile, ctx) {
                    if let DeviceResolution::Single(cur) =
                        polyorch_core::device::resolve_device(profile, &inv)
                    {
                        if cur.state == DeviceState::Ready {
                            if let Some(serial) = cur.serial.clone() {
                                if let Ok(out) = run_ok(
                                    "adb",
                                    &[
                                        "-s".into(),
                                        serial.clone(),
                                        "shell".into(),
                                        "getprop".into(),
                                        "sys.boot_completed".into(),
                                    ],
                                    ctx,
                                ) {
                                    if out.trim() == "1" {
                                        serial_to_kill = Some(serial);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
                if Instant::now() >= deadline {
                    return Err(DeviceError::new(
                        "POLYORCH_DEVICE_ERASE_PARTIAL",
                        format!(
                            "emulator `{avd}` erase did not complete within {}s",
                            timeout.as_secs()
                        ),
                    ));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            if let Some(serial) = serial_to_kill {
                run_ok(
                    "adb",
                    &["-s".into(), serial, "emu".into(), "kill".into()],
                    ctx,
                )?;
            }
            Ok(())
        }
        "ios" => {
            if !host_is_macos(ctx) {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_HOST",
                    "iOS device provider requires a macOS host",
                ));
            }
            let item = find_avd_item(profile, ctx)?;
            if item.state != DeviceState::Stopped {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_DEVICE_RUNNING",
                    "device must be stopped before erase",
                ));
            }
            let udid = item.udid.ok_or_else(|| {
                DeviceError::new("POLYORCH_DEVICE_NOT_FOUND", "simulator has no UDID")
            })?;
            run_ok("xcrun", &["simctl".into(), "erase".into(), udid], ctx)?;
            Ok(())
        }
        other => Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
            format!("unsupported provider `{other}`"),
        )),
    }
}

pub fn pair_device(
    profile: &DeviceProfile,
    ctx: &DeviceContext,
    pair_code_stdin: bool,
) -> Result<(), DeviceError> {
    match profile.provider.as_str() {
        "android" => {
            let addr = profile.address.clone().ok_or_else(|| {
                DeviceError::new(
                    "POLYORCH_DEVICE_ADDRESS_REQUIRED",
                    "Android wireless profile requires address for pairing",
                )
            })?;
            if pair_code_stdin {
                let mut line = String::new();
                std::io::stdin().lock().read_line(&mut line).map_err(|e| {
                    DeviceError::new(
                        "POLYORCH_DEVICE_OPERATION_FAILED",
                        format!("read pairing code: {e}"),
                    )
                })?;
                let code = line.trim().to_string();
                if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(DeviceError::new(
                        "POLYORCH_DEVICE_OPERATION_FAILED",
                        "pairing code must be 6 digits",
                    ));
                }
                let out = run_ok("adb", &["pair".into(), addr, code], ctx)?;
                if !out.to_ascii_lowercase().contains("success") {
                    return Err(DeviceError::new(
                        "POLYORCH_DEVICE_OPERATION_FAILED",
                        "adb pair failed",
                    ));
                }
                Ok(())
            } else {
                if !std::io::stdin().is_terminal() {
                    return Err(DeviceError::new(
                        "POLYORCH_DEVICE_PAIR_TTY_REQUIRED",
                        "interactive pairing requires a terminal; use --pair-code-stdin for non-interactive pairing",
                    ));
                }
                run_interactive("adb", &["pair".into(), addr], ctx)
            }
        }
        "ios" => {
            if !host_is_macos(ctx) {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_UNSUPPORTED_HOST",
                    "iOS device provider requires a macOS host",
                ));
            }
            if !std::io::stdin().is_terminal() {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_PAIR_TTY_REQUIRED",
                    "interactive pairing requires a terminal",
                ));
            }
            run_interactive(
                "xcrun",
                &["devicectl".into(), "manage".into(), "pair".into()],
                ctx,
            )
        }
        other => Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
            format!("unsupported provider `{other}`"),
        )),
    }
}

pub fn connect_device(profile: &DeviceProfile, ctx: &DeviceContext) -> Result<(), DeviceError> {
    match profile.provider.as_str() {
        "android" => {
            let addr = profile.address.clone().ok_or_else(|| {
                DeviceError::new(
                    "POLYORCH_DEVICE_ADDRESS_REQUIRED",
                    "Android wireless profile requires address for connect",
                )
            })?;
            let out = run_ok("adb", &["connect".into(), addr], ctx)?;
            if out.to_ascii_lowercase().contains("failed")
                || out.to_ascii_lowercase().contains("unable")
            {
                return Err(DeviceError::new(
                    "POLYORCH_DEVICE_OPERATION_FAILED",
                    format!("adb connect failed: {out}"),
                ));
            }
            Ok(())
        }
        "ios" => Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
            "iOS device connect is unsupported; use pairing/inventory",
        )),
        other => Err(DeviceError::new(
            "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
            format!("unsupported provider `{other}`"),
        )),
    }
}
