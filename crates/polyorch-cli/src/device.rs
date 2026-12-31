//! `polyorch device ...` command flow (P1 core slice).

use crate::{load_config, pre_run_error, usage_err, Flags};
use polyorch_adapters::device::{self, DeviceContext, DeviceError};
use polyorch_config::{Config, DeviceProfile, TargetDeviceBinding};
use polyorch_core::device::{
    artifact_kind_compatible, exit_code_for_code, profile_selector_summary, resolve_device,
    DeviceResolution,
};
use polyorch_core::device_artifact::{
    resolve_device_artifact, validate_app_bundle, DeviceArtifactError, DeviceArtifactRecord,
};
use polyorch_core::device_lock::{acquire_device_lease, DeviceLockError};
use polyorch_core::diag::{Diagnostic, PolyError};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn exit_error(flags: &Flags, cmd: &str, code: &str, message: impl Into<String>) -> ! {
    let code = code.to_string();
    let ec = exit_code_for_code(&code);
    let diag = Diagnostic::error(&code, message.into());
    let err = match ec {
        1 => PolyError::runtime(diag),
        3 => PolyError::unsupported(diag),
        _ => PolyError::validation(diag),
    };
    pre_run_error(flags, cmd, &err)
}

fn device_secret_names(cfg: &Config) -> std::collections::BTreeSet<String> {
    let mut names = std::collections::BTreeSet::new();
    for task in cfg.tasks.values() {
        names.extend(task.secrets.iter().cloned());
    }
    for action in cfg.actions.values() {
        names.extend(action.secrets.iter().cloned());
    }
    for plugin in cfg.plugins.values() {
        names.extend(plugin.secrets.iter().cloned());
    }
    for target in cfg.targets.values() {
        for binding in target.actions.values() {
            names.extend(binding.secrets.iter().cloned());
        }
    }
    names
}

fn device_redactor(flags: &Flags) -> polyorch_core::redact::SecretRedactor {
    let mut secrets = Vec::new();
    if let Ok((_root, _manifest, cfg)) = load_config(flags) {
        for name in device_secret_names(&cfg) {
            if let Ok(value) = std::env::var(&name) {
                if !value.is_empty() {
                    secrets.push((name, value));
                }
            }
        }
    }
    polyorch_core::redact::SecretRedactor::new(secrets)
}

fn device_error(flags: &Flags, err: DeviceError) -> ! {
    let message = device_redactor(flags).redact(&err.message);
    exit_error(flags, "device", &err.code, message)
}

fn build_context(
    cfg: &Config,
    root: &Path,
    profile: &DeviceProfile,
) -> Result<DeviceContext, PolyError> {
    let env_id = profile
        .env
        .as_deref()
        .or(cfg.defaults.env.as_deref())
        .ok_or_else(|| {
            PolyError::validation(Diagnostic::error(
                "POLYORCH_CONFIG_MISSING_KEY",
                "device profile requires an env binding",
            ))
        })?;
    if !cfg.env.contains_key(env_id) {
        return Err(PolyError::validation(Diagnostic::error(
            "POLYORCH_CONFIG_UNKNOWN_REF",
            format!("device profile env binding `{env_id}` is not declared"),
        )));
    }
    let mut env = BTreeMap::new();
    for key in ["PATH", "HOME", "TMPDIR"] {
        if let Ok(v) = std::env::var(key) {
            env.insert(key.to_string(), v);
        }
    }
    if let Some(sdk) = &profile.sdk_root {
        env.insert("ANDROID_HOME".into(), sdk.clone());
        env.insert("ANDROID_SDK_ROOT".into(), sdk.clone());
    }
    if let Some(dir) = &profile.developer_dir {
        env.insert("DEVELOPER_DIR".into(), dir.clone());
    }
    let host_platform = std::env::var("POLYORCH_TEST_HOST_PLATFORM").unwrap_or_else(|_| {
        if cfg!(target_os = "macos") {
            "macos".into()
        } else {
            "linux".into()
        }
    });
    Ok(DeviceContext {
        env,
        workspace_root: root.to_path_buf(),
        host_platform,
    })
}

fn lease_timeout(flags: &Flags) -> Duration {
    Duration::from_secs(flags.device_lock_timeout.unwrap_or(30))
}

fn acquire_lease(flags: &Flags, key: &str) -> polyorch_core::device_lock::DeviceLease {
    acquire_device_lease(key, lease_timeout(flags)).unwrap_or_else(|err| match err {
        DeviceLockError::Timeout { .. } => exit_error(
            flags,
            "device",
            "POLYORCH_DEVICE_LOCKED",
            format!("device lease is held for `{key}`"),
        ),
        other => exit_error(
            flags,
            "device",
            "POLYORCH_DEVICE_OPERATION_FAILED",
            other.to_string(),
        ),
    })
}

fn resolve_target<'a>(cfg: &'a Config, raw: &'a str) -> (&'a str, &'a TargetDeviceBinding) {
    if raw.starts_with("task:")
        || raw.starts_with("artifact:")
        || raw.starts_with("bundle:")
        || raw.contains('#')
    {
        let flags = Flags::default();
        exit_error(
            &flags,
            "device",
            "POLYORCH_DEVICE_UNSUPPORTED_SELECTOR",
            format!("device app commands require a target selector, got `{raw}`"),
        );
    }
    let id = raw.strip_prefix("target:").unwrap_or(raw);
    let Some(target) = cfg.targets.get(id) else {
        exit_error(
            &Flags::default(),
            "device",
            "POLYORCH_DEVICE_NOT_FOUND",
            format!("unknown target `{id}`"),
        );
    };
    let Some(binding) = &target.device else {
        exit_error(
            &Flags::default(),
            "device",
            "POLYORCH_DEVICE_UNSUPPORTED_SELECTOR",
            format!("target `{id}` has no [targets.{id}.device] binding"),
        );
    };
    (id, binding)
}

fn effective_device_id(flags: &Flags, binding: &TargetDeviceBinding) -> String {
    flags
        .device
        .clone()
        .or_else(|| binding.device.clone())
        .unwrap_or_else(|| {
            exit_error(
                flags,
                "device",
                "POLYORCH_DEVICE_UNSUPPORTED_SELECTOR",
                "no device selected: pass --device <device-id> or set [targets.<id>.device].device",
            )
        })
}

fn artifact_locator(target_id: &str, ref_: &str) -> String {
    if let Some(rest) = ref_.strip_prefix("artifact:") {
        if let Some((target, id)) = rest.split_once('/') {
            if target == target_id {
                return id.to_string();
            }
        }
    }
    ref_.to_string()
}

fn binding_context(
    cfg: &Config,
    flags: &Flags,
    raw: &str,
) -> (String, TargetDeviceBinding, DeviceProfile) {
    let (target_id, binding) = resolve_target(cfg, raw);
    let device_id = effective_device_id(flags, binding);
    let Some(profile) = cfg.devices.get(&device_id).cloned() else {
        exit_error(
            flags,
            "device",
            "POLYORCH_DEVICE_NOT_FOUND",
            format!("unknown device profile `{device_id}`"),
        );
    };
    if !artifact_kind_compatible(&binding.artifact.kind, &profile.provider) {
        exit_error(
            flags,
            "device",
            "POLYORCH_DEVICE_ARTIFACT_MISMATCH",
            format!(
                "artifact kind `{}` is incompatible with device `{device_id}` provider `{}`",
                binding.artifact.kind, profile.provider
            ),
        );
    }
    if profile.provider == "ios" && binding.activity.is_some() {
        exit_error(
            flags,
            "device",
            "POLYORCH_DEVICE_ARTIFACT_MISMATCH",
            "activity is only valid for Android devices",
        );
    }
    (target_id.to_string(), binding.clone(), profile)
}

fn device_profile(cfg: &Config, flags: &Flags, id: &str) -> DeviceProfile {
    cfg.devices.get(id).cloned().unwrap_or_else(|| {
        exit_error(
            flags,
            "device",
            "POLYORCH_DEVICE_NOT_FOUND",
            format!("unknown device profile `{id}`"),
        )
    })
}

fn raw_log_path(root: &Path, prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    root.join(".polyorch")
        .join("runs")
        .join(format!("device-{prefix}-{}-{nanos}", std::process::id()))
        .join("logs")
        .join("device-detached.raw.log")
}

fn device_task_ids(op: &str) -> Vec<&'static str> {
    match op {
        "run" => vec!["device-resolve", "device-install", "device-launch"],
        "install" => vec!["device-resolve", "device-install"],
        "stop-app" => vec!["device-resolve", "device-stop-app"],
        "start" => vec!["device-resolve", "device-start"],
        "stop" => vec!["device-resolve", "device-stop"],
        "uninstall" => vec!["device-resolve", "device-uninstall"],
        "forward-add" | "forward-remove" => vec!["device-forward"],
        "create" => vec!["device-create"],
        "delete" => vec!["device-delete"],
        "erase" => vec!["device-erase"],
        "pair" => vec!["device-pair"],
        "connect" => vec!["device-connect"],
        _ => vec!["device-resolve"],
    }
}

fn record_device_run(
    flags: &Flags,
    root: &Path,
    op: &str,
    profile_id: &str,
    target_id: Option<&str>,
    app_id: Option<&str>,
    outcome: &str,
) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let run_id = format!("device-{op}-{}-{nanos}", std::process::id());
    let dir = root.join(".polyorch").join("runs").join(&run_id);
    let logs = dir.join("logs");
    if std::fs::create_dir_all(&logs).is_err() {
        return;
    }
    let ts = crate::util::now_rfc3339();
    let mode = if flags.frozen {
        "frozen"
    } else if flags.locked {
        "locked"
    } else {
        "default"
    };
    let platform = polyorch_core::platform::host_platform_id();
    let plan_digest = {
        use polyorch_core::digest::digest_bytes;
        digest_bytes(format!("device:{op}:{profile_id}:{}", target_id.unwrap_or("")).as_bytes())
    };
    let ok = outcome == "ok";
    let status = if ok { "success" } else { "failed" };
    let exit_code = if ok { 0 } else { 1 };
    let ref_ = match target_id {
        Some(target) => format!("target:{target}#device-{op}"),
        None => format!("device:{profile_id}#{op}"),
    };
    let task_ids = device_task_ids(op);
    let mut events = Vec::new();
    let mut seq = 1u64;
    events.push(serde_json::json!({
        "schemaVersion": 1, "seq": seq, "type": "runStarted", "timestamp": ts,
        "command": format!("device-{op}"), "mode": mode, "platform": platform,
        "runId": run_id, "planDigest": plan_digest,
    }));
    seq += 1;
    for task_id in &task_ids {
        events.push(serde_json::json!({
            "schemaVersion": 1, "seq": seq, "type": "taskStarted", "timestamp": ts,
            "taskId": task_id, "kind": "device", "ref": ref_,
        }));
        seq += 1;
        events.push(serde_json::json!({
            "schemaVersion": 1, "seq": seq, "type": "taskFinished", "timestamp": ts,
            "taskId": task_id, "status": status, "exitCode": exit_code,
            "durationMs": 0, "ref": ref_,
        }));
        seq += 1;
    }
    let tasks = task_ids.len();
    events.push(serde_json::json!({
        "schemaVersion": 1, "seq": seq, "type": "runFinished", "timestamp": ts,
        "status": status, "exitCode": exit_code,
        "counts": {
            "tasks": tasks, "succeeded": if ok { tasks } else { 0 },
            "failed": if ok { 0 } else { 1 }, "skipped": 0,
            "cancelled": 0, "timedOut": 0,
        },
        "diagnostics": [],
        "runDir": format!(".polyorch/runs/{run_id}"),
        "provenancePath": format!(".polyorch/runs/{run_id}/provenance.json"),
    }));
    let body = events
        .iter()
        .map(|e| e.to_string())
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let _ = std::fs::write(dir.join("events.ndjson"), body);
    let (provider, device_kind, env_binding, secret_names) = match load_config(flags) {
        Ok((_r, _m, cfg)) => {
            let (provider, kind) = cfg
                .devices
                .get(profile_id)
                .map(|profile| (profile.provider.clone(), profile.kind.clone()))
                .unwrap_or_default();
            let env = cfg
                .devices
                .get(profile_id)
                .and_then(|profile| profile.env.clone())
                .or_else(|| cfg.defaults.env.clone());
            let secrets: Vec<String> = device_secret_names(&cfg).into_iter().collect();
            (provider, kind, env, secrets)
        }
        Err(_) => (String::new(), String::new(), None, Vec::new()),
    };
    let run_mode = if flags.frozen {
        polyorch_core::provenance::RunMode::Frozen
    } else if flags.locked {
        polyorch_core::provenance::RunMode::Locked
    } else {
        polyorch_core::provenance::RunMode::Default
    };
    let run_status = if ok {
        polyorch_core::provenance::RunStatus::Success
    } else {
        polyorch_core::provenance::RunStatus::Failed
    };
    let builder = polyorch_core::provenance::ProvenanceBuilder::new(
        &run_id,
        format!("device-{op}"),
        run_mode,
        platform,
    )
    .source(polyorch_core::provenance::Origin::Unverified, false, None)
    .secrets(secret_names)
    .env_bindings(env_binding.clone().into_iter())
    .determinism(Some(&ts), Some("0"));
    let builder = builder
        .run_result(run_status, exit_code, Some(&ts), Some(&ts))
        .unwrap_or_else(|_| {
            polyorch_core::provenance::ProvenanceBuilder::new(
                &run_id,
                format!("device-{op}"),
                run_mode,
                platform,
            )
        });
    let mut builder = builder;
    for task_id in &task_ids {
        builder = builder.add_task(serde_json::json!({
            "taskId": task_id,
            "kind": "device",
            "classification": {"coreComputed": [], "reported": ["outcome"]},
        }));
    }
    let mut prov = builder.build();
    prov["device"] = serde_json::json!({
        "op": op,
        "profileId": profile_id,
        "provider": if provider.is_empty() { serde_json::Value::Null } else { serde_json::json!(provider) },
        "kind": if device_kind.is_empty() { serde_json::Value::Null } else { serde_json::json!(device_kind) },
        "env": env_binding,
        "targetId": target_id,
        "appId": app_id,
        "outcome": outcome,
    });
    let _ = polyorch_core::provenance::write_private_json(&dir.join("provenance.json"), &prov);
    if flags.json {
        for event in &events {
            println!("{}", event);
        }
    }
}

fn run_device(flags: &Flags) -> i32 {
    let args = &flags.args;
    let sub = args.get(1).map(String::as_str).unwrap_or("");
    if sub.is_empty() {
        pre_run_error(
            flags,
            "device",
            &usage_err("device requires a subcommand (list/start/stop/install/run/stop-app)"),
        );
    }
    if flags.frozen {
        exit_error(
            flags,
            "device",
            "POLYORCH_DEVICE_FROZEN_UNSUPPORTED",
            "device commands are rejected under --frozen",
        );
    }
    let (root, _manifest, cfg) = match load_config(flags) {
        Ok(v) => v,
        Err(e) => pre_run_error(flags, "device", &e),
    };
    match sub {
        "list" => {
            let selected = flags.device.as_deref();
            if let Some(id) = selected {
                if !cfg.devices.contains_key(id) {
                    exit_error(
                        flags,
                        "device",
                        "POLYORCH_DEVICE_NOT_FOUND",
                        format!("unknown device profile `{id}`"),
                    );
                }
            }
            let ids: Vec<String> = match selected {
                Some(id) => vec![id.to_string()],
                None => cfg.devices.keys().cloned().collect(),
            };
            let mut entries = Vec::new();
            for id in ids {
                let profile = &cfg.devices[&id];
                let ctx = match build_context(&cfg, &root, profile) {
                    Ok(c) => c,
                    Err(e) => pre_run_error(flags, "device", &e),
                };
                let entry = match device::inventory_for(profile, &ctx) {
                    Ok(inv) => match resolve_device(profile, &inv) {
                        DeviceResolution::Single(item) => json!({
                            "id": id,
                            "provider": profile.provider,
                            "kind": profile.kind,
                            "env": profile.env.clone().or_else(|| cfg.defaults.env.clone()),
                            "selectorSummary": profile_selector_summary(&profile.selector),
                            "state": item.state.as_str(),
                            "stale": false,
                            "identity": item.identity,
                            "reason": serde_json::Value::Null,
                        }),
                        DeviceResolution::NotFound => json!({
                            "id": id,
                            "provider": profile.provider,
                            "kind": profile.kind,
                            "env": profile.env.clone().or_else(|| cfg.defaults.env.clone()),
                            "selectorSummary": profile_selector_summary(&profile.selector),
                            "state": "not_found",
                            "stale": false,
                            "identity": serde_json::Value::Null,
                            "reason": "POLYORCH_DEVICE_NOT_FOUND",
                        }),
                        DeviceResolution::Ambiguous(items) => json!({
                            "id": id,
                            "provider": profile.provider,
                            "kind": profile.kind,
                            "env": profile.env.clone().or_else(|| cfg.defaults.env.clone()),
                            "selectorSummary": profile_selector_summary(&profile.selector),
                            "state": "unknown",
                            "stale": false,
                            "identity": serde_json::Value::Null,
                            "reason": "POLYORCH_DEVICE_AMBIGUOUS",
                            "candidates": items.len(),
                        }),
                        DeviceResolution::UnsupportedHost => json!({
                            "id": id,
                            "provider": profile.provider,
                            "kind": profile.kind,
                            "env": profile.env.clone().or_else(|| cfg.defaults.env.clone()),
                            "selectorSummary": profile_selector_summary(&profile.selector),
                            "state": "unsupported_host",
                            "stale": false,
                            "identity": serde_json::Value::Null,
                            "reason": "POLYORCH_DEVICE_UNSUPPORTED_HOST",
                        }),
                    },
                    Err(err) => {
                        if selected.is_some() {
                            device_error(flags, err);
                        }
                        let state = if err.code == "POLYORCH_DEVICE_UNSUPPORTED_HOST" {
                            "unsupported_host"
                        } else {
                            "unknown"
                        };
                        json!({
                            "id": id,
                            "provider": profile.provider,
                            "kind": profile.kind,
                            "env": profile.env.clone().or_else(|| cfg.defaults.env.clone()),
                            "selectorSummary": profile_selector_summary(&profile.selector),
                            "state": state,
                            "stale": true,
                            "identity": serde_json::Value::Null,
                            "reason": err.code,
                        })
                    }
                };
                entries.push(entry);
            }
            if flags.json {
                println!(
                    "{}",
                    json!({"schemaVersion": 1, "command": "device-list", "profiles": entries})
                );
            } else {
                for e in entries {
                    println!(
                        "{}  {} {}  {}",
                        e["id"].as_str().unwrap_or(""),
                        e["provider"].as_str().unwrap_or(""),
                        e["kind"].as_str().unwrap_or(""),
                        e["state"].as_str().unwrap_or("")
                    );
                }
            }
            0
        }
        "start" | "stop" => {
            let id = match args.get(2) {
                Some(id) if !id.starts_with("--") => id.as_str(),
                _ => pre_run_error(
                    flags,
                    "device",
                    &usage_err(format!("device {sub} requires a <device-id>")),
                ),
            };
            if !cfg.devices.contains_key(id) {
                exit_error(
                    flags,
                    "device",
                    "POLYORCH_DEVICE_NOT_FOUND",
                    format!("unknown device profile `{id}`"),
                );
            }
            let profile = &cfg.devices[id];
            if sub == "stop" && !flags.confirm {
                exit_error(
                    flags,
                    "device",
                    "POLYORCH_DEVICE_CONFIRMATION_REQUIRED",
                    "device stop requires explicit --confirm",
                );
            }
            if sub == "stop" && profile.kind == "physical" {
                exit_error(
                    flags,
                    "device",
                    "POLYORCH_DEVICE_UNSUPPORTED_CAPABILITY",
                    "physical devices cannot be stopped by PolyOrch",
                );
            }
            if flags.dry_run {
                let out = json!({"schemaVersion": 1, "command": format!("device-{sub}"), "profileId": id, "deviceState": "queried-at-execution"});
                println!("{}", out);
                return 0;
            }
            let ctx = build_context(&cfg, &root, profile)
                .unwrap_or_else(|e| pre_run_error(flags, "device", &e));
            let _lease = acquire_lease(flags, &format!("profile:{id}"));
            let res = if sub == "start" {
                let nanos = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos();
                let run_id = format!("device-{}-{nanos}", std::process::id());
                let raw_log = root
                    .join(".polyorch")
                    .join("runs")
                    .join(&run_id)
                    .join("logs")
                    .join("device-detached.raw.log");
                device::start_device(profile, &ctx, &raw_log)
                    .map(|_| json!({"profileId": id, "rawLog": raw_log.to_string_lossy()}))
            } else {
                device::stop_device(profile, &ctx).map(|_| json!({"profileId": id}))
            };
            match res {
                Ok(v) => {
                    if !flags.json {
                        println!("device {sub} ok: {id}");
                    }
                    let _ = &v;
                    record_device_run(flags, &root, sub, id, None, None, "ok");
                    0
                }
                Err(err) => device_error(flags, err),
            }
        }
        "install" | "run" | "stop-app" => {
            let raw = match args.get(2) {
                Some(v) if !v.starts_with("--") => v.as_str(),
                _ => pre_run_error(
                    flags,
                    "device",
                    &usage_err(format!("device {sub} requires a <target-id>")),
                ),
            };
            let (target_id, binding) = resolve_target(&cfg, raw);
            let device_id = effective_device_id(flags, binding);
            let Some(profile) = cfg.devices.get(&device_id) else {
                exit_error(
                    flags,
                    "device",
                    "POLYORCH_DEVICE_NOT_FOUND",
                    format!("unknown device profile `{device_id}`"),
                );
            };
            if !artifact_kind_compatible(&binding.artifact.kind, &profile.provider) {
                exit_error(
                    flags,
                    "device",
                    "POLYORCH_DEVICE_ARTIFACT_MISMATCH",
                    format!(
                        "artifact kind `{}` is incompatible with device `{device_id}` provider `{}`",
                        binding.artifact.kind, profile.provider
                    ),
                );
            }
            if profile.provider == "ios" && binding.activity.is_some() {
                exit_error(
                    flags,
                    "device",
                    "POLYORCH_DEVICE_ARTIFACT_MISMATCH",
                    "activity is only valid for Android devices",
                );
            }
            let mut artifact_abs: Option<PathBuf> = None;
            if sub != "stop-app" {
                let locator = artifact_locator(target_id, &binding.artifact.ref_);
                let candidate = root.join(&locator);
                if !candidate.exists() {
                    if !flags.dry_run {
                        let mut build_flags = flags.clone();
                        build_flags.json = false;
                        build_flags.dry_run = false;
                        build_flags.args =
                            vec![binding.artifact.verb.clone(), format!("target:{target_id}")];
                        let rc = crate::run::execute(
                            &build_flags,
                            &binding.artifact.verb,
                            Some(&format!("target:{target_id}")),
                            None,
                        );
                        if rc != 0 {
                            return rc;
                        }
                    }
                }
                if flags.dry_run {
                    if flags.json {
                        println!(
                            "{}",
                            json!({
                                "schemaVersion": 1,
                                "command": format!("device-{sub}"),
                                "devicePlan": {
                                    "profileId": device_id,
                                    "deviceState": "queried-at-execution",
                                    "artifact": binding.artifact,
                                    "appId": binding.app_id,
                                    "activity": binding.activity,
                                    "steps": ["device-resolve", "device-install", "device-launch"],
                                }
                            })
                        );
                    } else {
                        println!(
                            "device {sub} plan: target={target_id} device={device_id} artifact={}",
                            binding.artifact.ref_
                        );
                    }
                    return 0;
                }
                if !candidate.exists() {
                    exit_error(
                        flags,
                        "device",
                        "POLYORCH_DEVICE_ARTIFACT_NOT_FOUND",
                        format!("artifact locator `{locator}` was not produced"),
                    );
                }
                let meta = std::fs::symlink_metadata(&candidate).unwrap();
                let is_dir = meta.is_dir();
                let canonical_kind = polyorch_core::device_artifact::binding_kind_to_artifact_kind(
                    &binding.artifact.kind,
                )
                .unwrap();
                let rec = DeviceArtifactRecord {
                    id: format!("artifact:{target_id}/{}", locator.replace('/', "/")),
                    kind: canonical_kind.to_string(),
                    locator: locator.clone(),
                    digest: None,
                    is_dir,
                };
                // Resolve against both exact/full ref forms.
                let resolved = resolve_device_artifact(
                    target_id,
                    &binding.artifact.ref_,
                    &binding.artifact.kind,
                    std::slice::from_ref(&rec),
                )
                .or_else(|e| match e {
                    DeviceArtifactError::NotFound(_) => {
                        let rec_bare = DeviceArtifactRecord {
                            id: artifact_locator(target_id, &binding.artifact.ref_),
                            ..rec.clone()
                        };
                        resolve_device_artifact(
                            target_id,
                            &binding.artifact.ref_,
                            &binding.artifact.kind,
                            &[rec, rec_bare],
                        )
                    }
                    other => Err(other),
                });
                if let Err(e) = resolved {
                    exit_error(flags, "device", e.code(), e.to_string());
                }
                if binding.artifact.kind == "app" {
                    if let Err(e) = validate_app_bundle(&candidate) {
                        exit_error(flags, "device", e.code(), e.to_string());
                    }
                }
                artifact_abs = Some(candidate);
            } else if flags.dry_run {
                if flags.json {
                    println!(
                        "{}",
                        json!({
                            "schemaVersion": 1,
                            "command": "device-stop-app",
                            "devicePlan": {
                                "profileId": device_id,
                                "deviceState": "queried-at-execution",
                                "artifact": binding.artifact,
                                "appId": binding.app_id,
                                "activity": binding.activity,
                                "steps": ["device-resolve", "device-stop-app"],
                            }
                        })
                    );
                } else {
                    println!("device stop-app plan: target={target_id} device={device_id}");
                }
                return 0;
            }
            let ctx = build_context(&cfg, &root, profile)
                .unwrap_or_else(|e| pre_run_error(flags, "device", &e));
            let _lease = acquire_lease(flags, &format!("profile:{device_id}"));
            let res = match sub {
                "install" => device::install_app(profile, &ctx, artifact_abs.as_ref().unwrap()),
                "run" => device::run_app(
                    profile,
                    &ctx,
                    artifact_abs.as_ref().unwrap(),
                    &binding.app_id,
                    binding.activity.as_deref(),
                ),
                "stop-app" => device::stop_app(profile, &ctx, &binding.app_id),
                _ => unreachable!(),
            };
            match res {
                Ok(()) => {
                    if !flags.json {
                        println!("device {sub} ok: {target_id} on {device_id}");
                    }
                    record_device_run(
                        flags,
                        &root,
                        sub,
                        &device_id,
                        Some(&target_id),
                        Some(&binding.app_id),
                        "ok",
                    );
                    0
                }
                Err(err) => device_error(flags, err),
            }
        }
        "logs" => {
            let raw = match args.get(2) {
                Some(v) if !v.starts_with("--") => v.as_str(),
                _ => pre_run_error(
                    flags,
                    "device",
                    &usage_err("device logs requires a <target-id>"),
                ),
            };
            let (target_id, binding, profile) = binding_context(&cfg, flags, raw);
            let device_id = effective_device_id(flags, &binding);
            if flags.dry_run {
                if flags.json {
                    println!(
                        "{}",
                        json!({"schemaVersion": 1, "command": "device-logs", "devicePlan": {"profileId": device_id, "deviceState": "queried-at-execution", "appId": binding.app_id, "steps": ["device-resolve", "device-logs"]}})
                    );
                } else {
                    println!("device logs plan: target={target_id} device={device_id}");
                }
                return 0;
            }
            let ctx = build_context(&cfg, &root, &profile)
                .unwrap_or_else(|e| pre_run_error(flags, "device", &e));
            let _lease = if flags.follow {
                Some(acquire_lease(flags, &format!("profile:{device_id}")))
            } else {
                None
            };
            match device::logs_device(
                &profile,
                &ctx,
                Some(&binding.app_id),
                flags.follow,
                flags.lines.unwrap_or(200),
            ) {
                Ok(text) => {
                    let text = device_redactor(flags).redact(&text);
                    if !text.is_empty() {
                        if flags.json {
                            println!(
                                "{}",
                                json!({"schemaVersion": 1, "command": "device-logs", "data": {"logs": text}})
                            );
                        } else {
                            print!("{text}");
                            if !text.ends_with('\n') {
                                println!();
                            }
                        }
                    }
                    0
                }
                Err(err) => device_error(flags, err),
            }
        }
        "uninstall" => {
            let raw = match args.get(2) {
                Some(v) if !v.starts_with("--") => v.as_str(),
                _ => pre_run_error(
                    flags,
                    "device",
                    &usage_err("device uninstall requires a <target-id>"),
                ),
            };
            let (target_id, binding, profile) = binding_context(&cfg, flags, raw);
            let device_id = effective_device_id(flags, &binding);
            if !flags.confirm {
                exit_error(
                    flags,
                    "device",
                    "POLYORCH_DEVICE_CONFIRMATION_REQUIRED",
                    "device uninstall requires explicit --confirm",
                );
            }
            if flags.dry_run {
                if flags.json {
                    println!(
                        "{}",
                        json!({"schemaVersion": 1, "command": "device-uninstall", "devicePlan": {"profileId": device_id, "deviceState": "queried-at-execution", "appId": binding.app_id, "steps": ["device-resolve", "device-uninstall"]}})
                    );
                } else {
                    println!("device uninstall plan: target={target_id} device={device_id}");
                }
                return 0;
            }
            let ctx = build_context(&cfg, &root, &profile)
                .unwrap_or_else(|e| pre_run_error(flags, "device", &e));
            let _lease = acquire_lease(flags, &format!("profile:{device_id}"));
            match device::uninstall_app(&profile, &ctx, &binding.app_id) {
                Ok(()) => {
                    if !flags.json {
                        println!("device uninstall ok: {target_id} on {device_id}");
                    }
                    record_device_run(
                        flags,
                        &root,
                        "uninstall",
                        &device_id,
                        Some(&target_id),
                        Some(&binding.app_id),
                        "ok",
                    );
                    0
                }
                Err(err) => device_error(flags, err),
            }
        }
        "forward" => {
            let action = match args.get(2) {
                Some(v) if !v.starts_with("--") => v.as_str(),
                _ => pre_run_error(
                    flags,
                    "device",
                    &usage_err("device forward requires add|remove|list"),
                ),
            };
            let id = match args.get(3) {
                Some(v) if !v.starts_with("--") => v.as_str(),
                _ => pre_run_error(
                    flags,
                    "device",
                    &usage_err("device forward requires a <device-id>"),
                ),
            };
            let profile = device_profile(&cfg, flags, id);
            if flags.dry_run {
                println!(
                    "{}",
                    json!({"schemaVersion": 1, "command": format!("device-forward-{action}"), "profileId": id, "deviceState": "queried-at-execution"})
                );
                return 0;
            }
            let ctx = build_context(&cfg, &root, &profile)
                .unwrap_or_else(|e| pre_run_error(flags, "device", &e));
            match action {
                "list" => match device::forward_list(&profile, &ctx) {
                    Ok(list) => {
                        if flags.json {
                            println!(
                                "{}",
                                json!({"schemaVersion": 1, "command": "device-forward-list", "data": {"rules": list.iter().map(|(l, r)| json!({"local": l, "remote": r})).collect::<Vec<_>>()}})
                            );
                        } else {
                            for (l, r) in list {
                                println!("tcp:{l} -> tcp:{r}");
                            }
                        }
                        0
                    }
                    Err(err) => device_error(flags, err),
                },
                "add" => {
                    let (Some(local), Some(remote)) = (flags.local_port, flags.remote_port) else {
                        pre_run_error(
                            flags,
                            "device",
                            &usage_err("device forward add requires --local and --remote"),
                        );
                    };
                    let _lease = acquire_lease(flags, &format!("profile:{id}"));
                    match device::forward_add(&profile, &ctx, local, remote) {
                        Ok(()) => {
                            if !flags.json {
                                println!("forward add ok: {local} -> {remote}");
                            }
                            record_device_run(flags, &root, "forward-add", id, None, None, "ok");
                            0
                        }
                        Err(err) => device_error(flags, err),
                    }
                }
                "remove" => {
                    let Some(local) = flags.local_port else {
                        pre_run_error(
                            flags,
                            "device",
                            &usage_err("device forward remove requires --local"),
                        );
                    };
                    let _lease = acquire_lease(flags, &format!("profile:{id}"));
                    match device::forward_remove(&profile, &ctx, local) {
                        Ok(()) => {
                            if !flags.json {
                                println!("forward remove ok: {local}");
                            }
                            record_device_run(flags, &root, "forward-remove", id, None, None, "ok");
                            0
                        }
                        Err(err) => device_error(flags, err),
                    }
                }
                other => pre_run_error(
                    flags,
                    "device",
                    &usage_err(format!("unknown forward action `{other}`")),
                ),
            }
        }
        "create" | "delete" | "erase" | "pair" | "connect" => {
            let id = match args.get(2) {
                Some(v) if !v.starts_with("--") => v.as_str(),
                _ => pre_run_error(
                    flags,
                    "device",
                    &usage_err(format!("device {sub} requires a <device-id>")),
                ),
            };
            let profile = device_profile(&cfg, flags, id);
            if matches!(sub, "delete" | "erase") && !flags.confirm {
                exit_error(
                    flags,
                    "device",
                    "POLYORCH_DEVICE_CONFIRMATION_REQUIRED",
                    format!("device {sub} requires explicit --confirm"),
                );
            }
            if flags.dry_run {
                println!(
                    "{}",
                    json!({"schemaVersion": 1, "command": format!("device-{sub}"), "profileId": id, "deviceState": "queried-at-execution"})
                );
                return 0;
            }
            let ctx = build_context(&cfg, &root, &profile)
                .unwrap_or_else(|e| pre_run_error(flags, "device", &e));
            let _lease = acquire_lease(flags, &format!("profile:{id}"));
            let res: Result<Option<String>, DeviceError> = match sub {
                "create" => device::create_device(&profile, &ctx).map(Some),
                "delete" => device::delete_device(&profile, &ctx).map(|_| None),
                "erase" => {
                    let raw_log = raw_log_path(&root, "erase");
                    device::erase_device(&profile, &ctx, &raw_log).map(|_| None)
                }
                "pair" => device::pair_device(&profile, &ctx, flags.pair_code_stdin).map(|_| None),
                "connect" => device::connect_device(&profile, &ctx).map(|_| None),
                _ => unreachable!(),
            };
            match res {
                Ok(extra) => {
                    if !flags.json {
                        println!("device {sub} ok: {id}");
                    }
                    let _ = extra;
                    record_device_run(flags, &root, sub, id, None, None, "ok");
                    0
                }
                Err(err) => device_error(flags, err),
            }
        }
        other => pre_run_error(
            flags,
            "device",
            &usage_err(format!("unknown device subcommand `{other}`")),
        ),
    }
}

pub(crate) fn query_device_inventory(flags: &Flags) -> Result<serde_json::Value, PolyError> {
    let (root, _manifest, cfg) = load_config(flags)?;
    let mut ids: Vec<String> = cfg.devices.keys().cloned().collect();
    ids.sort();
    let ts = crate::util::now_rfc3339();
    let mut entries = Vec::new();
    for id in ids {
        let profile = &cfg.devices[&id];
        let env_id = profile.env.clone().or_else(|| cfg.defaults.env.clone());
        let mut entry = json!({
            "id": id,
            "provider": profile.provider,
            "kind": profile.kind,
            "env": env_id,
            "selectorSummary": profile_selector_summary(&profile.selector),
            "state": "unknown",
            "stale": true,
            "lastQueried": serde_json::Value::Null,
            "reason": serde_json::Value::Null,
        });
        match build_context(&cfg, &root, profile) {
            Ok(ctx) => match device::inventory_for(profile, &ctx) {
                Ok(inv) => match resolve_device(profile, &inv) {
                    DeviceResolution::Single(item) => {
                        entry["state"] = json!(item.state.as_str());
                        entry["stale"] = json!(false);
                        entry["lastQueried"] = json!(ts);
                    }
                    DeviceResolution::NotFound => {
                        entry["state"] = json!("not_found");
                        entry["stale"] = json!(false);
                        entry["lastQueried"] = json!(ts);
                        entry["reason"] = json!("POLYORCH_DEVICE_NOT_FOUND");
                    }
                    DeviceResolution::Ambiguous(_) => {
                        entry["state"] = json!("unknown");
                        entry["stale"] = json!(false);
                        entry["lastQueried"] = json!(ts);
                        entry["reason"] = json!("POLYORCH_DEVICE_AMBIGUOUS");
                    }
                    DeviceResolution::UnsupportedHost => {
                        entry["state"] = json!("unsupported_host");
                        entry["stale"] = json!(false);
                        entry["lastQueried"] = json!(ts);
                        entry["reason"] = json!("POLYORCH_DEVICE_UNSUPPORTED_HOST");
                    }
                },
                Err(err) => {
                    entry["state"] = json!(if err.code == "POLYORCH_DEVICE_UNSUPPORTED_HOST" {
                        "unsupported_host"
                    } else {
                        "unknown"
                    });
                    entry["reason"] = json!(err.code);
                }
            },
            Err(err) => {
                entry["reason"] = json!(err.code());
            }
        }
        entries.push(entry);
    }
    Ok(json!({"schemaVersion": 1, "command": "device-list", "profiles": entries}))
}

pub(crate) fn cmd_device(flags: &Flags) -> i32 {
    run_device(flags)
}

pub(crate) fn cmd_doctor_devices(flags: &Flags) -> i32 {
    if flags.frozen || flags.dry_run {
        exit_error(
            flags,
            "doctor",
            "POLYORCH_DEVICE_FROZEN_UNSUPPORTED",
            "doctor --devices is not allowed under --frozen/--dry-run",
        );
    }
    let (root, _manifest, cfg) = match load_config(flags) {
        Ok(v) => v,
        Err(e) => pre_run_error(flags, "doctor", &e),
    };
    let mut rows = Vec::new();
    for (id, profile) in &cfg.devices {
        let ctx = build_context(&cfg, &root, profile)
            .unwrap_or_else(|e| pre_run_error(flags, "doctor", &e));
        let (ok, detail) = match device::inventory_for(profile, &ctx) {
            Ok(inv) => (true, format!("{} device(s) visible", inv.len())),
            Err(err) => (false, err.code),
        };
        rows.push(json!({"profileId": id, "provider": profile.provider, "kind": profile.kind, "ok": ok, "detail": detail}));
    }
    if flags.json {
        println!(
            "{}",
            json!({"schemaVersion": 1, "command": "doctor-devices", "profiles": rows})
        );
    } else {
        for r in rows {
            println!(
                "{}: {} ({})",
                r["profileId"].as_str().unwrap_or(""),
                if r["ok"].as_bool().unwrap_or(false) {
                    "ok"
                } else {
                    "error"
                },
                r["detail"].as_str().unwrap_or("")
            );
        }
    }
    0
}
