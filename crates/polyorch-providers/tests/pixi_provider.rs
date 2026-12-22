mod common;

use std::fs;

use common::{copy_fixture_file, write_executable, TempDir};
use polyorch_providers::{
    EnvironmentProvider, Mode, PixiProvider, ProviderContribution, RunContext,
};

fn fixture_workspace(tag: &str) -> TempDir {
    let workspace = TempDir::new(tag);
    copy_fixture_file(&workspace.path, "pixi.toml");
    copy_fixture_file(&workspace.path, "pixi.lock");
    workspace
}

fn context(workspace: &TempDir, mode: Mode) -> RunContext {
    RunContext::new(&workspace.path, "linux-x64", mode)
}

#[test]
fn binding_defaults_and_paths() {
    let default = PixiProvider::from_binding(None, None, None).unwrap();
    assert_eq!(default.manifest_rel(), "pixi.toml");
    assert_eq!(default.lockfile_rel(), "pixi.lock");
    assert_eq!(default.environment_name(), "default");

    let nested = PixiProvider::from_binding(Some("env/pixi.toml"), None, None).unwrap();
    assert_eq!(nested.manifest_rel(), "env/pixi.toml");
    assert_eq!(nested.lockfile_rel(), "env/pixi.lock");

    let explicit =
        PixiProvider::from_binding(Some("env/pixi.toml"), Some("locks/pixi.lock"), Some("ci"))
            .unwrap();
    assert_eq!(explicit.lockfile_rel(), "locks/pixi.lock");
    assert_eq!(explicit.environment_name(), "ci");

    assert!(PixiProvider::from_binding(Some("../pixi.toml"), None, None).is_err());
    assert!(PixiProvider::from_binding(Some("pixi.toml"), Some("/abs/pixi.lock"), None).is_err());
}

#[test]
fn fixture_manifest_and_lock_validate_read_only_with_contributions() {
    let workspace = fixture_workspace("pixi-probe");
    let ctx = context(&workspace, Mode::Default);
    let provider = PixiProvider::from_binding(None, None, None).unwrap();

    let probe = provider.probe_readonly(&ctx).expect("probe");
    assert_eq!(probe.provider, "pixi");
    assert_eq!(probe.manifest.as_deref(), Some("pixi.toml"));
    assert_eq!(probe.lockfile.as_deref(), Some("pixi.lock"));
    assert_eq!(probe.environment.as_deref(), Some("default"));
    assert!(probe.locked);
    assert_eq!(probe.native_identity.as_ref().unwrap()["lock_version"], 6);
    assert!(!workspace.path.join(".pixi").exists());

    let env_delta = probe
        .contributions
        .iter()
        .find_map(|contribution| match contribution {
            ProviderContribution::EnvDelta { provider, env } if provider == "pixi" => Some(env),
            _ => None,
        })
        .expect("env delta");
    let path = env_delta.get("PATH").expect("PATH contribution");
    assert!(path.ends_with(".pixi/envs/default/bin"));
    assert_eq!(
        env_delta.get("PIXI_ENVIRONMENT_NAME").map(String::as_str),
        Some("default")
    );
    assert!(probe.contributions.iter().any(|contribution| matches!(
        contribution,
        ProviderContribution::Prefix { path, .. } if path == ".pixi/envs/default"
    )));

    let identity = provider.lock_identity(&ctx).expect("identity");
    assert!(identity.locked);
    assert_eq!(identity.provider, "pixi");
    assert_eq!(identity.identity["manifest"], "pixi.toml");
    assert_eq!(identity.identity["lockfile"], "pixi.lock");
    assert!(!identity
        .identity
        .to_string()
        .contains(&*workspace.path.to_string_lossy()));

    let resolved = provider.resolve(&ctx).expect("resolve");
    assert!(resolved.locked);
    assert_eq!(resolved.environment.as_deref(), Some("default"));
    assert_eq!(resolved.contributions.len(), 3);

    let metadata = provider.metadata(&ctx).expect("metadata");
    assert_eq!(metadata.provider, "pixi");
    assert!(metadata.locked);
    assert_eq!(metadata.environment.as_deref(), Some("default"));
    assert!(!workspace.path.join(".pixi").exists());
}

#[test]
fn manifest_and_lock_validation_failures_use_stable_codes() {
    let workspace = TempDir::new("pixi-invalid");
    fs::write(
        workspace.path.join("pixi.toml"),
        "[workspace]\nchannels = [\"conda-forge\"]\nplatforms = [\"linux-64\"]\n",
    )
    .unwrap();
    fs::write(
        workspace.path.join("pixi.lock"),
        "version: 6\npackages: []\n",
    )
    .unwrap();
    let ctx = context(&workspace, Mode::Default);
    let provider = PixiProvider::from_binding(None, None, None).unwrap();
    let error = provider.probe_readonly(&ctx).expect_err("missing name");
    assert_eq!(error.code(), "POLYORCH_PROVIDER_PIXI_MANIFEST_INVALID");

    fs::write(
        workspace.path.join("pixi.toml"),
        "[workspace]\nname = \"x\"\nchannels = [\"conda-forge\"]\nplatforms = [\"linux-64\"]\n",
    )
    .unwrap();
    let error = provider
        .probe_readonly(&ctx)
        .expect_err("lock missing environments");
    assert_eq!(error.code(), "POLYORCH_PROVIDER_PIXI_LOCK_INVALID");

    fs::write(
        workspace.path.join("pixi.lock"),
        "version: 6\nenvironments:\n  ci:\n    packages: {}\npackages: []\n",
    )
    .unwrap();
    let error = provider
        .probe_readonly(&ctx)
        .expect_err("lock missing default env");
    assert_eq!(error.code(), "POLYORCH_PROVIDER_PIXI_LOCK_INVALID");

    let unknown_env = PixiProvider::from_binding(None, None, Some("missing")).unwrap();
    let error = unknown_env.probe_readonly(&ctx).expect_err("missing env");
    assert_eq!(error.code(), "POLYORCH_PROVIDER_PIXI_MANIFEST_INVALID");

    fs::write(
        workspace.path.join("pixi.toml"),
        "[workspace]\nname = \"x\"\nchannels = [\"conda-forge\"]\nplatforms = [\"osx-64\"]\n",
    )
    .unwrap();
    let error = provider
        .probe_readonly(&ctx)
        .expect_err("platform mismatch");
    assert_eq!(error.code(), "POLYORCH_PROVIDER_PIXI_MANIFEST_INVALID");
}

#[test]
fn custom_environment_from_manifest_and_lock() {
    let workspace = TempDir::new("pixi-custom-env");
    fs::write(
        workspace.path.join("pixi.toml"),
        "[workspace]\nname = \"x\"\nchannels = [\"conda-forge\"]\nplatforms = [\"linux-64\"]\n\n[environments]\nci = {}\n",
    )
    .unwrap();
    fs::write(
        workspace.path.join("pixi.lock"),
        "version: 6\nenvironments:\n  default:\n    packages: {}\n  ci:\n    packages: {}\npackages: []\n",
    )
    .unwrap();
    let ctx = context(&workspace, Mode::Default);
    let provider = PixiProvider::from_binding(None, None, Some("ci")).unwrap();
    let probe = provider.probe_readonly(&ctx).expect("probe");
    assert_eq!(probe.environment.as_deref(), Some("ci"));
    assert!(probe.native_identity.unwrap()["lock_environments"]
        .as_array()
        .unwrap()
        .iter()
        .any(|value| value == "ci"));
}

#[test]
fn frozen_never_invokes_pixi_and_verifies_existing_environment() {
    let workspace = fixture_workspace("pixi-frozen");
    let trace_dir = TempDir::new("pixi-frozen-trace");
    let trace = trace_dir.path.join("trace.log");
    let fake = trace_dir.path.join("pixi");
    write_executable(
        &fake,
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexit 0\n",
            trace.display()
        ),
    );
    let provider = PixiProvider::from_binding(None, None, None)
        .unwrap()
        .with_program(fake.to_string_lossy().into_owned());
    let ctx = context(&workspace, Mode::Frozen);

    let error = provider
        .materialize_locked(&ctx)
        .expect_err("frozen materialize");
    assert_eq!(error.code(), "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED");
    assert!(!trace.exists());

    let error = provider.verify_locked(&ctx).expect_err("not materialized");
    assert_eq!(error.code(), "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED");
    assert!(!trace.exists());

    fs::create_dir_all(workspace.path.join(".pixi/envs/default")).unwrap();
    let verified = provider.verify_locked(&ctx).expect("verified");
    assert!(verified.verified);
    assert!(verified.locked);
    assert!(!trace.exists());
    assert!(!trace_dir.path.join("trace.log").exists());
}

#[test]
fn locked_materialize_calls_pixi_install_locked_without_rewriting() {
    let workspace = fixture_workspace("pixi-locked");
    let manifest_before = fs::read(workspace.path.join("pixi.toml")).unwrap();
    let lock_before = fs::read(workspace.path.join("pixi.lock")).unwrap();
    let trace_dir = TempDir::new("pixi-locked-trace");
    let trace = trace_dir.path.join("trace.log");
    let fake = trace_dir.path.join("pixi");
    write_executable(
        &fake,
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexit 0\n",
            trace.display()
        ),
    );
    let provider = PixiProvider::from_binding(None, None, None)
        .unwrap()
        .with_program(fake.to_string_lossy().into_owned());

    let locked_ctx = context(&workspace, Mode::Locked);
    let outcome = provider
        .materialize_locked(&locked_ctx)
        .expect("materialize");
    assert!(outcome.success);
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(trace_text.contains("install --locked --manifest-path pixi.toml --environment default"));
    assert!(!trace_text.contains("--frozen"));
    assert_eq!(
        fs::read(workspace.path.join("pixi.toml")).unwrap(),
        manifest_before
    );
    assert_eq!(
        fs::read(workspace.path.join("pixi.lock")).unwrap(),
        lock_before
    );

    let error = provider
        .verify_locked(&locked_ctx)
        .expect_err("prefix missing");
    assert_eq!(error.code(), "POLYORCH_PROVIDER_PIXI_VERIFY_FAILED");

    let default_ctx = context(&workspace, Mode::Default);
    provider
        .materialize_locked(&default_ctx)
        .expect("default materialize");
    let trace_lines: Vec<String> = fs::read_to_string(&trace)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(trace_lines.len(), 2);
    assert!(trace_lines
        .iter()
        .all(|line| line.contains("install --locked")));
    assert!(trace_lines.iter().all(|line| !line.contains("--frozen")));
}

#[test]
fn materialize_failure_maps_diagnostic() {
    let workspace = fixture_workspace("pixi-install-fail");
    let trace_dir = TempDir::new("pixi-fail-bin");
    let fake = trace_dir.path.join("pixi");
    write_executable(&fake, "#!/bin/sh\necho 'install exploded' >&2\nexit 3\n");
    let provider = PixiProvider::from_binding(None, None, None)
        .unwrap()
        .with_program(fake.to_string_lossy().into_owned());
    let ctx = context(&workspace, Mode::Locked);
    let error = provider
        .materialize_locked(&ctx)
        .expect_err("install failure");
    assert_eq!(error.code(), "POLYORCH_PROVIDER_PIXI_INSTALL_FAILED");
    assert_eq!(
        error.diagnostic.detail.unwrap()["exit_code"].as_i64(),
        Some(3)
    );
}
