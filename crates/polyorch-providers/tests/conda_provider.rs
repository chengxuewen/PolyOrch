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

#[test]
fn conda_activation_capture_cache_and_frozen_no_tool_invocation() {
    use std::os::unix::fs::PermissionsExt;
    let w = ws("conda-activation");
    let bin = TempDir::new("conda-activation-bin");
    let trace = bin.path.join("trace.log");
    let fake = bin.path.join("conda");
    write_executable(
        &fake,
        &format!(
            r#"#!/bin/sh
printf '%s\n' "$*" >> '{trace}'
if [ "$1" = "env" ]; then
  mkdir -p .polyorch/envs/conda/ci/conda-meta
  exit 0
fi
if [ "$1" = "run" ]; then
  printf 'CC=conda-cc\000CXX=conda-cxx\000CMAKE_ARGS=-DCONDA=1\000PATH=%s/.polyorch/envs/conda/ci/bin:/host/bin\000DOTNET_ROOT=%s/.polyorch/envs/conda/ci/lib/dotnet\000SECRET_HOST=no\000' "$PWD" "$PWD"
  exit 0
fi
exit 0
"#,
            trace = trace.display()
        ),
    );
    let provider =
        CondaProvider::from_binding(Some("environment.yml"), Some("conda.lock"), Some("ci"))
            .unwrap()
            .with_program(fake.to_string_lossy().into_owned());
    let path = format!("{}:/usr/bin:/bin", bin.path.display());
    let locked_ctx = ctx(&w, Mode::Locked).with_env("PATH", &path);
    let outcome = provider
        .materialize_locked(&locked_ctx)
        .expect("materialize");
    let env = outcome
        .contributions
        .iter()
        .find_map(|c| match c {
            polyorch_providers::ProviderContribution::EnvDelta { env, .. } => Some(env.clone()),
            _ => None,
        })
        .expect("env delta");
    assert_eq!(env.get("CC").map(String::as_str), Some("conda-cc"));
    assert_eq!(env.get("CXX").map(String::as_str), Some("conda-cxx"));
    assert_eq!(env.get("CMAKE_ARGS").map(String::as_str), Some("-DCONDA=1"));
    let env_path = env.get("PATH").unwrap();
    assert!(
        env_path.ends_with(".polyorch/envs/conda/ci/bin"),
        "{env_path}"
    );
    assert!(!env_path.contains("/host/bin"), "{env_path}");
    assert!(env.contains_key("DOTNET_ROOT"));
    assert!(!env.contains_key("SECRET_HOST"));
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(
        trace_text.contains("--no-capture-output /usr/bin/env -0"),
        "{trace_text}"
    );
    let cache_dir = w.path.join(".polyorch/env-activation");
    assert_eq!(
        fs::metadata(&cache_dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let cache_file = fs::read_dir(&cache_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("conda-"))
        })
        .expect("conda cache file");
    assert_eq!(
        fs::metadata(&cache_file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let cache: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&cache_file).unwrap()).unwrap();
    assert_eq!(cache["environmentVariables"]["CC"], "conda-cc");
    assert!(cache["environmentVariables"].get("SECRET_HOST").is_none());
    let cached_path = cache["environmentVariables"]["PATH"].as_str().unwrap();
    assert!(
        cached_path.contains(".polyorch/envs/conda/ci/bin"),
        "{cached_path}"
    );
    assert!(!cached_path.contains("/host/bin"), "{cached_path}");
    assert!(cache["environmentVariables"]["DOTNET_ROOT"].is_string());

    let trace_before = fs::read_to_string(&trace).unwrap();
    let frozen = ctx(&w, Mode::Frozen);
    let verified = provider.verify_locked(&frozen).expect("frozen verify");
    let frozen_env = verified
        .contributions
        .iter()
        .find_map(|c| match c {
            polyorch_providers::ProviderContribution::EnvDelta { env, .. } => Some(env.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(frozen_env.get("CC").map(String::as_str), Some("conda-cc"));
    assert_eq!(fs::read_to_string(&trace).unwrap(), trace_before);

    fs::remove_dir_all(&cache_dir).unwrap();
    let verified = provider.verify_locked(&frozen).expect("static verify");
    let static_env = verified
        .contributions
        .iter()
        .find_map(|c| match c {
            polyorch_providers::ProviderContribution::EnvDelta { env, .. } => Some(env.clone()),
            _ => None,
        })
        .unwrap();
    assert!(!static_env.contains_key("CC"));
    assert_eq!(fs::read_to_string(&trace).unwrap(), trace_before);

    fs::create_dir_all(&cache_dir).unwrap();
    fs::set_permissions(&cache_dir, fs::Permissions::from_mode(0o700)).unwrap();
    let mut tampered = cache;
    tampered["lockDigest"] = serde_json::json!("sha256:stale");
    fs::write(&cache_file, serde_json::to_string(&tampered).unwrap()).unwrap();
    fs::set_permissions(&cache_file, fs::Permissions::from_mode(0o600)).unwrap();
    let error = provider.verify_locked(&frozen).expect_err("stale cache");
    assert_eq!(error.code(), "POLYORCH_PROVIDER_CONDA_VERIFY_FAILED");
    assert!(error.diagnostic.help.is_some());
}

#[test]
fn conda_capture_mutation_leaves_no_activation_cache() {
    let w = ws("conda-capture-mutate");
    let original_manifest = fs::read(w.path.join("environment.yml")).unwrap();
    let bin = TempDir::new("conda-capture-mutate-bin");
    let fake = bin.path.join("conda");
    write_executable(
        &fake,
        r#"#!/bin/sh
if [ "$1" = "env" ]; then
  mkdir -p .polyorch/envs/conda/ci/conda-meta
  exit 0
fi
if [ "$1" = "run" ]; then
  printf '#mutated
' >> environment.yml
  printf 'CC=conda-cc\000'
  exit 0
fi
exit 0
"#,
    );
    let provider =
        CondaProvider::from_binding(Some("environment.yml"), Some("conda.lock"), Some("ci"))
            .unwrap()
            .with_program(fake.to_string_lossy().into_owned());
    let path = format!("{}:/usr/bin:/bin", bin.path.display());
    let locked_ctx = ctx(&w, Mode::Locked).with_env("PATH", &path);
    let error = provider
        .materialize_locked(&locked_ctx)
        .expect_err("manifest mutation during capture must fail");
    assert_eq!(error.code(), NATIVE_FILE_MUTATED);
    assert_eq!(
        fs::read(w.path.join("environment.yml")).unwrap(),
        original_manifest,
        "rejected manifest mutation must be restored"
    );
    assert!(
        !w.path.join(".polyorch/env-activation").exists(),
        "failed conda activation capture must not write a cache"
    );
}
