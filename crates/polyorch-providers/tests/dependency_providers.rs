mod common;

use std::fs;

use common::{copy_repo_fixture_file, write_executable, TempDir};
use polyorch_providers::dependency::{NATIVE_FILE_MUTATED, TOOL_MISSING};
use polyorch_providers::{
    merge_contributions, ConanProvider, ContributionKind, DependencyProvider, Mode,
    ProviderContribution, RunContext, VcpkgProvider,
};

fn vcpkg_workspace(tag: &str) -> TempDir {
    let ws = TempDir::new(tag);
    copy_repo_fixture_file(&ws.path, "deps-vcpkg/vcpkg.json");
    ws
}

fn conan_workspace(tag: &str) -> TempDir {
    let ws = TempDir::new(tag);
    copy_repo_fixture_file(&ws.path, "deps-conan/conanfile.py");
    copy_repo_fixture_file(&ws.path, "deps-conan/conan.lock");
    copy_repo_fixture_file(&ws.path, "deps-conan/conan-profile");
    ws
}

fn ctx(ws: &TempDir, mode: Mode) -> RunContext {
    RunContext::new(&ws.path, "linux-x64", mode)
}

fn trace_script(trace: &std::path::Path, body: &str) -> String {
    format!(
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nenv | sort >> '{}'\n{}\n",
        trace.display(),
        trace.display(),
        body
    )
}

#[test]
fn vcpkg_probe_is_read_only_no_manifest_transcription() {
    let ws = vcpkg_workspace("vcpkg-probe");
    let before = fs::read(ws.path.join("vcpkg.json")).unwrap();
    let provider = VcpkgProvider::from_binding("cpp", None, None, None, Some("x64-linux")).unwrap();
    let probe = provider.probe_readonly(&ctx(&ws, Mode::Default)).unwrap();
    assert_eq!(probe.provider, "vcpkg");
    assert_eq!(probe.manifest.as_deref(), Some("vcpkg.json"));
    assert_eq!(probe.environment.as_deref(), Some("x64-linux"));
    assert!(probe.locked);
    let identity = provider.lock_identity(&ctx(&ws, Mode::Default)).unwrap();
    let text = identity.identity.to_string();
    assert!(text.contains("manifestDigest"));
    assert!(text.contains("builtinBaseline"));
    assert!(
        !text.contains("fmt"),
        "dependency names were transcribed: {text}"
    );
    assert!(
        !text.contains("1.0.0"),
        "manifest version was transcribed: {text}"
    );
    let probe_json = serde_json::to_string(&probe.native_identity).unwrap();
    assert!(probe_json.contains("dependencyCount"));
    assert!(!probe_json.contains("fmt"));
    assert!(probe.contributions.iter().any(|c| matches!(
        c,
        ProviderContribution::Prefix { path, .. } if path == ".polyorch/deps/vcpkg/cpp/x64-linux"
    )));
    assert!(probe.contributions.iter().any(|c| matches!(
        c,
        ProviderContribution::EnvDelta { env, .. } if env.contains_key("VCPKG_INSTALLED_DIR")
    )));
    assert_eq!(fs::read(ws.path.join("vcpkg.json")).unwrap(), before);
    assert!(!ws.path.join(".polyorch").exists());
    assert!(!ws.path.join(".polyorch/deps/vcpkg/cpp").exists());
}

#[test]
fn vcpkg_binding_rejects_unsupported_fields_and_bad_manifest() {
    assert!(VcpkgProvider::from_binding("cpp", None, Some("vcpkg.lock"), None, None).is_err());
    assert!(VcpkgProvider::from_binding("cpp", None, None, Some("profile"), None).is_err());
    assert!(VcpkgProvider::from_binding("cpp", Some("../vcpkg.json"), None, None, None).is_err());
    assert!(VcpkgProvider::from_binding("cpp", None, None, None, Some("bad triplet")).is_err());

    let ws = TempDir::new("vcpkg-bad");
    fs::write(ws.path.join("vcpkg.json"), "{not json").unwrap();
    let provider = VcpkgProvider::from_binding("cpp", None, None, None, None).unwrap();
    let error = provider
        .probe_readonly(&ctx(&ws, Mode::Default))
        .expect_err("invalid json");
    assert_eq!(error.code(), "POLYORCH_PROVIDER_VCPKG_MANIFEST_INVALID");
    fs::write(ws.path.join("vcpkg.json"), "{\"dependencies\":[]}").unwrap();
    assert_eq!(
        provider
            .probe_readonly(&ctx(&ws, Mode::Default))
            .expect_err("missing name")
            .code(),
        "POLYORCH_PROVIDER_VCPKG_MANIFEST_INVALID"
    );
}

#[test]
fn conan_probe_and_identity_are_native_file_authoritative() {
    let ws = conan_workspace("conan-probe");
    let provider =
        ConanProvider::from_binding("cpp", None, None, Some("conan-profile"), None).unwrap();
    assert_eq!(provider.manifest_rel(), "conanfile.py");
    assert_eq!(provider.lockfile_rel(), "conan.lock");
    let manual = ConanProvider::from_binding(
        "cpp",
        Some("conanfile.py"),
        Some("conan.lock"),
        Some("conan-profile"),
        None,
    )
    .unwrap();
    assert_eq!(manual.manifest_rel(), "conanfile.py");
    let probe = provider.probe_readonly(&ctx(&ws, Mode::Default)).unwrap();
    assert_eq!(probe.lockfile.as_deref(), Some("conan.lock"));
    assert_eq!(probe.environment.as_deref(), Some("conan-profile"));
    assert!(probe.locked);
    let identity = serde_json::to_string(&probe.native_identity).unwrap();
    assert!(identity.contains("lockfileDigest"));
    assert!(identity.contains("lockVersion"));
    assert!(identity.contains("profileDigest"));
    assert!(!identity.contains("zlib"));
    assert!(!identity.contains(&*ws.path.to_string_lossy()));
    assert!(probe.contributions.iter().any(|c| matches!(
        c,
        ProviderContribution::ToolchainFile { path, .. }
            if path == ".polyorch/deps/conan/cpp/conan_toolchain.cmake"
    )));
    assert!(!ws.path.join(".polyorch").exists());
    assert!(ConanProvider::from_binding("cpp", None, None, None, Some("x64-linux")).is_err());
}

#[test]
fn conan_lock_and_profile_validation_use_stable_codes() {
    let ws = conan_workspace("conan-invalid");
    let provider = ConanProvider::from_binding("cpp", None, None, None, None).unwrap();
    fs::write(ws.path.join("conan.lock"), "not-json").unwrap();
    assert_eq!(
        provider
            .probe_readonly(&ctx(&ws, Mode::Default))
            .expect_err("bad lock")
            .code(),
        "POLYORCH_PROVIDER_CONAN_LOCK_INVALID"
    );
    fs::write(ws.path.join("conan.lock"), "{\"requires\":[]}").unwrap();
    assert_eq!(
        provider
            .probe_readonly(&ctx(&ws, Mode::Default))
            .expect_err("missing version")
            .code(),
        "POLYORCH_PROVIDER_CONAN_LOCK_INVALID"
    );
    fs::write(ws.path.join("conan.lock"), "{\"version\":\"0.5\"}").unwrap();
    fs::remove_file(ws.path.join("conanfile.py")).unwrap();
    assert_eq!(
        provider
            .probe_readonly(&ctx(&ws, Mode::Default))
            .expect_err("missing manifest")
            .code(),
        "POLYORCH_PROVIDER_CONAN_MANIFEST_INVALID"
    );
}

#[test]
fn contribution_composition_and_conflicts_are_namespaced() {
    let ws_v = vcpkg_workspace("vcpkg-merge");
    let ws_c = conan_workspace("conan-merge");
    let vcpkg = VcpkgProvider::from_binding("cpp", None, None, None, None).unwrap();
    let conan =
        ConanProvider::from_binding("cpp", None, None, Some("conan-profile"), None).unwrap();
    let mut contributions = vcpkg
        .probe_readonly(&ctx(&ws_v, Mode::Default))
        .unwrap()
        .contributions;
    contributions.extend(
        conan
            .probe_readonly(&ctx(&ws_c, Mode::Default))
            .unwrap()
            .contributions,
    );
    let merged = merge_contributions(&contributions).unwrap();
    assert_eq!(
        merged.contributors,
        vec!["conan".to_string(), "vcpkg".to_string()]
    );
    assert!(merged
        .prefixes
        .contains(&".polyorch/deps/vcpkg/cpp/x64-linux".to_string()));
    assert!(merged
        .prefixes
        .contains(&".polyorch/deps/conan/cpp".to_string()));
    assert_eq!(
        merged.toolchain_files,
        vec![".polyorch/deps/conan/cpp/conan_toolchain.cmake".to_string()]
    );
    assert_eq!(merged.lock_identities.len(), 2);
    assert_eq!(
        vcpkg.capability().face,
        polyorch_providers::Face::Dependency
    );
    assert!(vcpkg
        .capability()
        .contribution_kinds
        .contains(&ContributionKind::Prefix));

    let conflict = merge_contributions(&[
        ProviderContribution::Prefix {
            provider: "a".into(),
            path: "one".into(),
        },
        ProviderContribution::ToolchainFile {
            provider: "a".into(),
            path: "one.cmake".into(),
        },
        ProviderContribution::ToolchainFile {
            provider: "b".into(),
            path: "two.cmake".into(),
        },
    ])
    .expect_err("toolchain conflict");
    assert_eq!(conflict.code(), "POLYORCH_PROVIDER_CONTRIBUTION_CONFLICT");
}

#[test]
fn missing_tool_never_falls_back_and_reports_tool_missing() {
    let ws = vcpkg_workspace("vcpkg-missing-tool");
    let empty_bin = TempDir::new("empty-bin");
    let provider = VcpkgProvider::from_binding("cpp", None, None, None, None).unwrap();
    let empty_ctx = ctx(&ws, Mode::Locked).with_env("PATH", empty_bin.path.to_string_lossy());
    let error = provider.resolve(&empty_ctx).expect_err("missing vcpkg");
    assert_eq!(error.code(), TOOL_MISSING);
    assert_eq!(error.diagnostic.detail.unwrap()["provider"], "vcpkg");
    let error = provider
        .materialize_locked(&empty_ctx)
        .expect_err("missing vcpkg");
    assert_eq!(error.code(), TOOL_MISSING);

    let cws = conan_workspace("conan-missing-tool");
    let cprovider = ConanProvider::from_binding("cpp", None, None, None, None).unwrap();
    let cctx = ctx(&cws, Mode::Locked).with_env("PATH", empty_bin.path.to_string_lossy());
    assert_eq!(
        cprovider
            .materialize_locked(&cctx)
            .expect_err("missing")
            .code(),
        TOOL_MISSING
    );
}

#[test]
fn clean_env_isolates_ambient_credentials_and_native_files_stay_unchanged() {
    let ws = vcpkg_workspace("vcpkg-materialize");
    let bin = TempDir::new("vcpkg-bin");
    let trace = bin.path.join("trace.log");
    let fake = bin.path.join("vcpkg");
    write_executable(&fake, &trace_script(&trace, "exit 0"));
    let provider = VcpkgProvider::from_binding("cpp", None, None, None, Some("x64-linux"))
        .unwrap()
        .with_program(fake.to_string_lossy().into_owned());
    let path = format!("{}:/usr/bin:/bin", bin.path.display());
    let c = ctx(&ws, Mode::Locked)
        .with_env("PATH", &path)
        .with_env("EXPLICIT_PROVIDER_FLAG", "1");
    std::env::set_var("POLYORCH_TEST_PROVIDER_SECRET_CANARY", "SECRET_CANARY");
    let outcome = provider.materialize_locked(&c).unwrap();
    std::env::remove_var("POLYORCH_TEST_PROVIDER_SECRET_CANARY");
    assert!(outcome.success);
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(trace_text.contains("install --triplet=x64-linux"));
    assert!(trace_text.contains("--x-manifest-root="));
    assert!(trace_text.contains("--x-install-root="));
    assert!(trace_text.contains("EXPLICIT_PROVIDER_FLAG=1"));
    assert!(!trace_text.contains("SECRET_CANARY"));
    let args_line = trace_text.lines().next().unwrap().to_string();
    assert!(!args_line.contains("--locked"));
    assert!(!args_line.contains("--frozen"));

    // Missing prefix is rejected, and frozen never invokes the provider tool.
    fs::remove_dir_all(ws.path.join(".polyorch/deps/vcpkg/cpp")).unwrap();
    let error = provider
        .verify_locked(&ctx(&ws, Mode::Locked).with_env("PATH", &path))
        .expect_err("prefix missing");
    assert_eq!(error.code(), "POLYORCH_PROVIDER_VCPKG_VERIFY_FAILED");
    let trace_before = fs::read_to_string(&trace).unwrap();
    let frozen = ctx(&ws, Mode::Frozen).with_env("PATH", &path);
    assert_eq!(
        provider
            .materialize_locked(&frozen)
            .expect_err("frozen")
            .code(),
        "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"
    );
    assert_eq!(fs::read_to_string(&trace).unwrap(), trace_before);
}

#[test]
fn native_file_mutation_is_detected_for_both_providers() {
    let ws = vcpkg_workspace("vcpkg-mutate");
    let bin = TempDir::new("vcpkg-mutate-bin");
    let fake = bin.path.join("vcpkg");
    write_executable(&fake, "#!/bin/sh\nprintf '\\n' >> vcpkg.json\nexit 0\n");
    let provider = VcpkgProvider::from_binding("cpp", None, None, None, None)
        .unwrap()
        .with_program(fake.to_string_lossy().into_owned());
    let c = ctx(&ws, Mode::Locked).with_env("PATH", bin.path.to_string_lossy());
    let error = provider.materialize_locked(&c).expect_err("mutated");
    assert_eq!(error.code(), NATIVE_FILE_MUTATED);

    let cws = conan_workspace("conan-mutate");
    let fake_conan = bin.path.join("conan");
    write_executable(
        &fake_conan,
        "#!/bin/sh\nmkdir -p .polyorch/deps/conan/cpp\ntouch .polyorch/deps/conan/cpp/conan_toolchain.cmake\nprintf '\\n' >> conan.lock\nexit 0\n",
    );
    let cprovider = ConanProvider::from_binding("cpp", None, None, None, None)
        .unwrap()
        .with_program(fake_conan.to_string_lossy().into_owned());
    let cc = ctx(&cws, Mode::Locked).with_env("PATH", bin.path.to_string_lossy());
    let error = cprovider.materialize_locked(&cc).expect_err("mutated");
    assert_eq!(error.code(), NATIVE_FILE_MUTATED);
}

#[test]
fn conan_materialize_verify_and_frozen_are_tool_free_when_frozen() {
    let ws = conan_workspace("conan-materialize");
    let bin = TempDir::new("conan-bin");
    let trace = bin.path.join("trace.log");
    let fake = bin.path.join("conan");
    write_executable(
        &fake,
        &trace_script(
            &trace,
            "mkdir -p .polyorch/deps/conan/cpp\ntouch .polyorch/deps/conan/cpp/conan_toolchain.cmake\nexit 0",
        ),
    );
    let provider = ConanProvider::from_binding("cpp", None, None, Some("conan-profile"), None)
        .unwrap()
        .with_program(fake.to_string_lossy().into_owned());
    let path = format!("{}:/usr/bin:/bin", bin.path.display());
    let c = ctx(&ws, Mode::Locked).with_env("PATH", &path);
    let outcome = provider.materialize_locked(&c).unwrap();
    assert!(outcome.success);
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(trace_text.contains("install conanfile.py --lockfile conan.lock"));
    assert!(trace_text.contains("--profile:host conan-profile"));
    assert!(trace_text.contains("--output-folder .polyorch/deps/conan/cpp"));
    let verified = provider.verify_locked(&c).unwrap();
    assert!(verified.verified);
    let trace_before = fs::read_to_string(&trace).unwrap();
    let frozen = ctx(&ws, Mode::Frozen).with_env("PATH", &path);
    assert!(
        provider
            .verify_locked(&frozen)
            .expect("frozen verify")
            .verified
    );
    assert_eq!(
        provider
            .materialize_locked(&frozen)
            .expect_err("frozen")
            .code(),
        "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"
    );
    assert_eq!(fs::read_to_string(&trace).unwrap(), trace_before);
}
