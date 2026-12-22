mod common;

use std::fs;

use common::{copy_repo_fixture_file, write_executable, TempDir};
use polyorch_providers::dependency::{NATIVE_FILE_MUTATED, TOOL_MISSING};
use polyorch_providers::{CondaProvider, EnvironmentProvider, Mode, RunContext};

fn ws(tag: &str) -> TempDir {
    let dir = TempDir::new(tag);
    copy_repo_fixture_file(&dir.path, "deps-conda/environment.yml");
    copy_repo_fixture_file(&dir.path, "deps-conda/conda.lock");
    dir
}

fn ctx(ws: &TempDir, mode: Mode) -> RunContext {
    RunContext::new(&ws.path, "linux-x64", mode)
}

#[test]
fn conda_probe_is_read_only_and_native_manifest_authoritative() {
    let w = ws("conda-probe");
    let before = fs::read(w.path.join("environment.yml")).unwrap();
    let provider =
        CondaProvider::from_binding(Some("environment.yml"), Some("conda.lock"), Some("ci"))
            .unwrap();
    let probe = provider.probe_readonly(&ctx(&w, Mode::Default)).unwrap();
    assert_eq!(probe.provider, "conda");
    assert_eq!(probe.manifest.as_deref(), Some("environment.yml"));
    assert_eq!(probe.lockfile.as_deref(), Some("conda.lock"));
    assert_eq!(probe.environment.as_deref(), Some("ci"));
    assert!(probe.locked);
    let identity = serde_json::to_string(&probe.native_identity).unwrap();
    assert!(identity.contains("manifestDigest"));
    assert!(identity.contains("lockfileDigest"));
    assert!(!identity.contains("numpy"));
    assert!(!identity.contains("3.12"));
    assert!(!identity.contains(&*w.path.to_string_lossy()));
    assert!(probe.contributions.iter().any(|c| matches!(
        c,
        polyorch_providers::ProviderContribution::Prefix { path, .. }
            if path == ".polyorch/envs/conda/ci"
    )));
    assert_eq!(fs::read(w.path.join("environment.yml")).unwrap(), before);
    assert!(!w.path.join(".polyorch").exists());
    assert!(CondaProvider::from_binding(Some("../environment.yml"), None, None).is_err());
    assert!(CondaProvider::from_binding(None, None, Some("../bad")).is_err());
}

#[test]
fn conda_manifest_and_lock_validation_use_stable_codes() {
    let w = ws("conda-invalid");
    let provider = CondaProvider::from_binding(None, None, None).unwrap();
    fs::write(w.path.join("environment.yml"), "not an env\n").unwrap();
    assert_eq!(
        provider
            .probe_readonly(&ctx(&w, Mode::Default))
            .expect_err("bad manifest")
            .code(),
        "POLYORCH_PROVIDER_CONDA_MANIFEST_INVALID"
    );
    copy_repo_fixture_file(&w.path, "deps-conda/environment.yml");
    let with_lock = CondaProvider::from_binding(None, Some("conda.lock"), None).unwrap();
    fs::write(w.path.join("conda.lock"), "garbage\n").unwrap();
    assert_eq!(
        with_lock
            .probe_readonly(&ctx(&w, Mode::Default))
            .expect_err("bad lock")
            .code(),
        "POLYORCH_PROVIDER_CONDA_LOCK_INVALID"
    );
}

#[test]
fn conda_materialize_clean_env_mutation_and_frozen() {
    let w = ws("conda-materialize");
    let bin = TempDir::new("conda-bin");
    let trace = bin.path.join("trace.log");
    let fake = bin.path.join("conda");
    write_executable(
        &fake,
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nenv | sort >> '{}'\nmkdir -p .polyorch/envs/conda/ci/conda-meta\nexit 0\n",
            trace.display(),
            trace.display()
        ),
    );
    let provider =
        CondaProvider::from_binding(Some("environment.yml"), Some("conda.lock"), Some("ci"))
            .unwrap()
            .with_program(fake.to_string_lossy().into_owned());
    let path = format!("{}:/usr/bin:/bin", bin.path.display());
    let c = ctx(&w, Mode::Locked)
        .with_env("PATH", &path)
        .with_env("EXPLICIT_CONDA_FLAG", "1");
    std::env::set_var("POLYORCH_TEST_CONDA_SECRET", "CANARY");
    let outcome = provider.materialize_locked(&c).unwrap();
    std::env::remove_var("POLYORCH_TEST_CONDA_SECRET");
    assert!(outcome.success);
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(
        trace_text.contains("env create --file environment.yml --prefix .polyorch/envs/conda/ci")
    );
    assert!(trace_text.contains("EXPLICIT_CONDA_FLAG=1"));
    assert!(!trace_text.contains("CANARY"));
    assert!(provider.verify_locked(&c).unwrap().verified);
    let before = fs::read_to_string(&trace).unwrap();
    let frozen = ctx(&w, Mode::Frozen).with_env("PATH", &path);
    assert!(provider.verify_locked(&frozen).unwrap().verified);
    assert_eq!(
        provider
            .materialize_locked(&frozen)
            .expect_err("frozen")
            .code(),
        "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"
    );
    assert_eq!(fs::read_to_string(&trace).unwrap(), before);

    // Missing tool never falls back.
    let empty = TempDir::new("conda-empty");
    let missing_provider = CondaProvider::from_binding(None, None, Some("ci")).unwrap();
    let missing = ctx(&w, Mode::Locked).with_env("PATH", empty.path.to_string_lossy());
    assert_eq!(
        missing_provider
            .materialize_locked(&missing)
            .expect_err("missing")
            .code(),
        TOOL_MISSING
    );

    // Native manifest mutation is rejected.
    let mutate = TempDir::new("conda-mutate-bin");
    let fake_mutate = mutate.path.join("conda");
    write_executable(
        &fake_mutate,
        "#!/bin/sh\nmkdir -p .polyorch/envs/conda/ci/conda-meta\nprintf '#x\\n' >> environment.yml\nexit 0\n",
    );
    let mutating = CondaProvider::from_binding(None, None, Some("ci"))
        .unwrap()
        .with_program(fake_mutate.to_string_lossy().into_owned());
    let error = mutating
        .materialize_locked(&ctx(&w, Mode::Locked).with_env("PATH", &path))
        .expect_err("mutated");
    assert_eq!(error.code(), NATIVE_FILE_MUTATED);
}
