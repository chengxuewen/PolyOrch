mod common;

use std::fs;

use common::{write_executable, TempDir};
use polyorch_providers::{
    EnvironmentProvider, Mode, ProviderContribution, RunContext, SystemProvider,
};

fn context_with_path(workspace: &TempDir, mode: Mode, path: &str) -> RunContext {
    RunContext::new(&workspace.path, "linux-x64", mode).with_env("PATH", path)
}

#[test]
fn host_path_discovery_records_path_and_version() {
    let workspace = TempDir::new("system-ok");
    let bin = TempDir::new("system-bin");
    let fake = bin.path.join("faketool");
    write_executable(&fake, "#!/bin/sh\necho 'faketool 1.2.3'\nexit 0\n");
    let path = bin.path.to_string_lossy().into_owned();
    let ctx = context_with_path(&workspace, Mode::Locked, &path);
    let provider = SystemProvider::new(["faketool"]);

    let probe = provider.probe_readonly(&ctx).expect("probe");
    assert_eq!(probe.provider, "system");
    assert!(!probe.locked);
    assert!(probe.contributions.iter().any(|contribution| matches!(
        contribution,
        ProviderContribution::EnvDelta { provider, env }
            if provider == "system" && env.get("PATH").map(String::as_str) == Some(&path)
    )));

    let resolved = provider.resolve(&ctx).expect("resolve");
    assert!(!resolved.locked);
    assert_eq!(resolved.tools.len(), 1);
    assert_eq!(resolved.tools[0].name, "faketool");
    assert_eq!(
        resolved.tools[0].path.as_deref(),
        Some(fake.to_string_lossy().as_ref())
    );
    assert_eq!(resolved.tools[0].version.as_deref(), Some("faketool 1.2.3"));

    let identity = provider.lock_identity(&ctx).expect("identity");
    assert!(!identity.locked);
    assert_eq!(identity.identity["locked"], false);
    assert!(!identity
        .identity
        .to_string()
        .contains(&*bin.path.to_string_lossy()));
}

#[test]
fn system_provider_is_rejected_under_frozen_across_operations() {
    let workspace = TempDir::new("system-frozen");
    let bin = TempDir::new("system-frozen-bin");
    write_executable(&bin.path.join("faketool"), "#!/bin/sh\necho 1\nexit 0\n");
    let path = bin.path.to_string_lossy().into_owned();
    let ctx = context_with_path(&workspace, Mode::Frozen, &path);
    let provider = SystemProvider::new(["faketool"]);

    assert_eq!(
        provider.probe_readonly(&ctx).unwrap_err().code(),
        "POLYORCH_FROZEN_SYSTEM_SUBSTITUTION_REJECTED"
    );
    assert_eq!(
        provider.resolve(&ctx).unwrap_err().code(),
        "POLYORCH_FROZEN_SYSTEM_SUBSTITUTION_REJECTED"
    );
    assert_eq!(
        provider.lock_identity(&ctx).unwrap_err().code(),
        "POLYORCH_FROZEN_SYSTEM_SUBSTITUTION_REJECTED"
    );
    assert_eq!(
        provider.materialize_locked(&ctx).unwrap_err().code(),
        "POLYORCH_FROZEN_SYSTEM_SUBSTITUTION_REJECTED"
    );
    assert_eq!(
        provider.verify_locked(&ctx).unwrap_err().code(),
        "POLYORCH_FROZEN_SYSTEM_SUBSTITUTION_REJECTED"
    );
    assert_eq!(
        provider.metadata(&ctx).unwrap_err().code(),
        "POLYORCH_FROZEN_SYSTEM_SUBSTITUTION_REJECTED"
    );
}

#[test]
fn explicit_locked_mode_allows_non_hermetic_metadata_without_install() {
    let workspace = TempDir::new("system-locked");
    let bin = TempDir::new("system-locked-bin");
    write_executable(&bin.path.join("faketool"), "#!/bin/sh\necho 1\nexit 0\n");
    let path = bin.path.to_string_lossy().into_owned();
    let ctx = context_with_path(&workspace, Mode::Locked, &path);
    let provider = SystemProvider::new(["faketool"]);

    let outcome = provider
        .materialize_locked(&ctx)
        .expect("no-op materialize");
    assert!(outcome.success);
    let env = outcome
        .contributions
        .iter()
        .find_map(|c| match c {
            polyorch_providers::ProviderContribution::EnvDelta { env, .. } => Some(env),
            _ => None,
        })
        .expect("system env delta");
    assert_eq!(env.get("PATH").map(String::as_str), Some(path.as_str()));
    let verified = provider.verify_locked(&ctx).expect("verify");
    assert!(verified.verified);
    assert!(!verified.locked);
    let metadata = provider.metadata(&ctx).expect("metadata");
    assert!(!metadata.locked);
    assert_eq!(metadata.tools[0].name, "faketool");
}

#[test]
fn missing_tool_fails_and_never_silently_falls_back() {
    let workspace = TempDir::new("system-missing");
    let bin = TempDir::new("system-missing-bin");
    let path = bin.path.to_string_lossy().into_owned();
    let ctx = context_with_path(&workspace, Mode::Locked, &path);
    let provider = SystemProvider::new(["definitely-missing-tool"]);
    let error = provider.resolve(&ctx).expect_err("missing tool");
    assert_eq!(error.code(), "POLYORCH_TOOL_MISSING");
    assert_eq!(
        error.diagnostic.detail.unwrap()["tool"],
        "definitely-missing-tool"
    );

    let bad_name = SystemProvider::new(["bad/name"]);
    let error = bad_name.probe_readonly(&ctx).expect_err("bad tool name");
    assert_eq!(error.code(), "POLYORCH_CONFIG_INVALID_VALUE");
}

#[test]
fn capability_card_is_environment_face_and_non_hermetic_locked_false() {
    let provider = SystemProvider::new(["faketool"]);
    let card = provider.capability();
    assert_eq!(card.face, polyorch_providers::Face::Environment);
    assert!(card.verbs.is_empty());
    assert!(card.readonly_probe);
    assert!(!card.network_required);
    assert_eq!(card.protocol_contract, "builtin-1");
    let empty = TempDir::new("system-empty-path");
    let ctx = context_with_path(&empty, Mode::Default, "");
    let _ = fs::metadata(&empty.path).unwrap();
    let identity = provider.lock_identity(&ctx);
    // Discovery is skipped for lock identity; locked:false is always explicit.
    assert!(!identity.expect("identity").locked);
}
