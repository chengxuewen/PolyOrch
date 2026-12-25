mod common;

use std::fs;

use common::{copy_repo_fixture_file, write_executable, TempDir};
use polyorch_providers::dependency::{NATIVE_FILE_MUTATED, TOOL_MISSING};
use polyorch_providers::vcpkg::resolve_vcpkg_root;
use polyorch_providers::{
    merge_contributions, ConanProvider, ContributionKind, DependencyProvider, Mode,
    ProviderContribution, RunContext, ToolSource, VcpkgProvider,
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
        ProviderContribution::Prefix { path, .. } if path == ".polyorch/deps/vcpkg/cpp/system/x64-linux"
    )));
    assert!(probe.contributions.iter().any(|c| matches!(
        c,
        ProviderContribution::EnvDelta { env, .. } if env.contains_key("VCPKG_INSTALLED_DIR")
    )));
    assert_eq!(fs::read(ws.path.join("vcpkg.json")).unwrap(), before);
    assert!(!ws.path.join(".polyorch").exists());
    assert!(!ws.path.join(".polyorch/deps/vcpkg/cpp/system").exists());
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
            if path == ".polyorch/deps/conan/cpp/system/conan_toolchain.cmake"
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
        .contains(&".polyorch/deps/vcpkg/cpp/system/x64-linux".to_string()));
    assert!(merged
        .prefixes
        .contains(&".polyorch/deps/conan/cpp/system".to_string()));
    assert_eq!(
        merged.toolchain_files,
        vec![".polyorch/deps/conan/cpp/system/conan_toolchain.cmake".to_string()]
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
    fs::write(bin.path.join(".vcpkg-root"), b"").unwrap();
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
    fs::remove_dir_all(ws.path.join(".polyorch/deps/vcpkg/cpp/system")).unwrap();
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
    fs::write(bin.path.join(".vcpkg-root"), b"").unwrap();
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
        "#!/bin/sh\nout=''\nprev=''\nfor arg in \"$@\"; do if [ \"$prev\" = \"--output-folder\" ]; then out=\"$arg\"; fi; prev=\"$arg\"; done\nmkdir -p \"$out\"\ntouch \"$out/conan_toolchain.cmake\"\nprintf '\\n' >> conan.lock\nexit 0\n",
    );
    let cprovider = ConanProvider::from_binding("cpp", None, None, Some("conan-profile"), None)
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
            "out=''\nprev=''\nfor arg in \"$@\"; do if [ \"$prev\" = \"--output-folder\" ]; then out=\"$arg\"; fi; prev=\"$arg\"; done\nmkdir -p \"$out\"\ntouch \"$out/conan_toolchain.cmake\"\nexit 0",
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
    assert!(trace_text.contains("--output-folder .polyorch/deps/conan/cpp/system"));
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

#[test]
fn vcpkg_tool_source_resolution_and_root_discovery() {
    let ws = vcpkg_workspace("vcpkg-root-discovery");
    let base = TempDir::new("vcpkg-root-base");
    let bin = base.path.join("bin");
    let program = bin.join("vcpkg");
    write_executable(&program, "#!/bin/sh\nexit 0\n");
    fs::write(base.path.join(".vcpkg-root"), b"").unwrap();
    let c = ctx(&ws, Mode::Default).with_env("PATH", bin.to_string_lossy());
    assert_eq!(resolve_vcpkg_root(&c, &program).unwrap(), base.path);

    // Explicit VCPKG_ROOT wins over executable ancestors and fails closed if invalid.
    let explicit = TempDir::new("vcpkg-root-explicit");
    fs::write(explicit.path.join(".vcpkg-root"), b"").unwrap();
    let c_explicit = c
        .clone()
        .with_env("VCPKG_ROOT", explicit.path.to_string_lossy());
    assert_eq!(
        resolve_vcpkg_root(&c_explicit, &program).unwrap(),
        explicit.path
    );
    let missing = base.path.join("missing-root");
    let c_bad = c.clone().with_env("VCPKG_ROOT", missing.to_string_lossy());
    let err = resolve_vcpkg_root(&c_bad, &program).unwrap_err();
    assert_eq!(err.code(), "POLYORCH_PROVIDER_VCPKG_ROOT_MISSING");
    assert_eq!(err.diagnostic.detail.unwrap()["provider"], "vcpkg");

    // Env-prefix fallback: <prefix>/bin/vcpkg with <prefix>/share/vcpkg/.vcpkg-root.
    let prefix = TempDir::new("vcpkg-root-prefix");
    let pbin = prefix.path.join("bin");
    let pprogram = pbin.join("vcpkg");
    write_executable(&pprogram, "#!/bin/sh\nexit 0\n");
    let shared = prefix.path.join("share/vcpkg");
    fs::create_dir_all(&shared).unwrap();
    fs::write(shared.join(".vcpkg-root"), b"").unwrap();
    let c_prefix = ctx(&ws, Mode::Default).with_env("PATH", pbin.to_string_lossy());
    assert_eq!(resolve_vcpkg_root(&c_prefix, &pprogram).unwrap(), shared);

    // Missing root fails with the stable diagnostic.
    let empty = TempDir::new("vcpkg-root-empty");
    let eprogram = empty.path.join("vcpkg");
    write_executable(&eprogram, "#!/bin/sh\nexit 0\n");
    let c_empty = ctx(&ws, Mode::Default).with_env("PATH", empty.path.to_string_lossy());
    assert_eq!(
        resolve_vcpkg_root(&c_empty, &eprogram).unwrap_err().code(),
        "POLYORCH_PROVIDER_VCPKG_ROOT_MISSING"
    );

    // Managed tool source uses its bundle root and workspace cache env paths.
    let managed = TempDir::new("vcpkg-managed-bundle");
    let mroot = managed.path.join("root");
    fs::create_dir_all(&mroot).unwrap();
    fs::write(mroot.join(".vcpkg-root"), b"").unwrap();
    let trace = managed.path.join("trace.log");
    let mexec = mroot.join("vcpkg");
    write_executable(&mexec, &trace_script(&trace, "exit 0"));
    let provider = VcpkgProvider::from_binding("cpp", None, None, None, Some("x64-linux"))
        .unwrap()
        .with_program("vcpkg");
    let c_managed = ctx(&ws, Mode::Default)
        .with_env("PATH", "/usr/bin:/bin")
        .with_env("VCPKG_ROOT", explicit.path.to_string_lossy())
        .with_tool_source(ToolSource::Managed {
            path: mexec.clone(),
            version: "2026-11-30".into(),
        });
    let outcome = provider.materialize_locked(&c_managed).unwrap();
    assert!(outcome.success);
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(
        trace_text.contains(&format!("VCPKG_ROOT={}", mroot.display())),
        "{trace_text}"
    );
    let cache_root = ws.path.join(".polyorch/cache/vcpkg/cpp/system");
    assert!(
        trace_text.contains(&format!(
            "VCPKG_DOWNLOADS={}",
            cache_root.join("downloads").display()
        )),
        "{trace_text}"
    );
    assert!(
        trace_text.contains(&format!(
            "VCPKG_DEFAULT_BINARY_CACHE={}",
            cache_root.join("binary-cache").display()
        )),
        "{trace_text}"
    );

    // Selected env supplied cache dirs are preserved.
    let custom_downloads = managed.path.join("custom-downloads");
    let custom_binary = managed.path.join("custom-binary");
    let c_custom = c_managed
        .clone()
        .with_env("VCPKG_DOWNLOADS", custom_downloads.to_string_lossy())
        .with_env(
            "VCPKG_DEFAULT_BINARY_CACHE",
            custom_binary.to_string_lossy(),
        );
    provider.materialize_locked(&c_custom).unwrap();
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(trace_text.contains(&format!("VCPKG_DOWNLOADS={}", custom_downloads.display())));
    assert!(trace_text.contains(&format!(
        "VCPKG_DEFAULT_BINARY_CACHE={}",
        custom_binary.display()
    )));

    // System tool source reads host PATH, not the toolchain env PATH.
    let host = TempDir::new("vcpkg-system-host");
    let htrace = host.path.join("trace.log");
    write_executable(&host.path.join("vcpkg"), &trace_script(&htrace, "exit 0"));
    fs::write(host.path.join(".vcpkg-root"), b"").unwrap();
    let old_path = std::env::var("PATH").unwrap_or_default();
    std::env::set_var("PATH", host.path.to_string_lossy().as_ref());
    let c_system = ctx(&ws, Mode::Default)
        .with_env("PATH", "/usr/bin:/bin")
        .with_tool_source(ToolSource::System);
    let provider = VcpkgProvider::from_binding("cpp", None, None, None, Some("x64-linux"))
        .unwrap()
        .with_program("vcpkg");
    let result = provider.materialize_locked(&c_system);
    std::env::set_var("PATH", old_path);
    assert!(result.unwrap().success);
    assert!(htrace.is_file(), "system source did not use host PATH");
}

#[test]
fn conan_home_isolation_profile_digest_and_init() {
    let ws = conan_workspace("conan-home");
    let ambient = TempDir::new("conan-ambient");
    let ambient_conan = ambient.path.join(".conan2");
    fs::create_dir_all(&ambient_conan).unwrap();
    let bin = TempDir::new("conan-home-bin");
    let trace = bin.path.join("trace.log");
    let fake = bin.path.join("conan");
    write_executable(
        &fake,
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{trace}'\nenv | sort >> '{trace}'\nif [ \"$1\" = \"profile\" ] && [ \"$2\" = \"detect\" ]; then\n  mkdir -p \"$CONAN_HOME/profiles\"\n  printf '[settings]\\nos=Linux\\n' > \"$CONAN_HOME/profiles/default\"\n  exit 0\nfi\nif [ \"$1\" = \"install\" ]; then\n  out=''\n  prev=''\n  for arg in \"$@\"; do if [ \"$prev\" = \"--output-folder\" ]; then out=\"$arg\"; fi; prev=\"$arg\"; done\n  mkdir -p \"$out\"\n  touch \"$out/conan_toolchain.cmake\"\n  exit 0\nfi\nexit 0\n",
            trace = trace.display()
        ),
    );
    let path = format!("{}:/usr/bin:/bin", bin.path.display());
    let c = ctx(&ws, Mode::Default)
        .with_env("PATH", &path)
        .with_env("HOME", ambient.path.to_string_lossy())
        .with_env("CONAN_HOME", ambient_conan.to_string_lossy());
    let provider = ConanProvider::from_binding("cpp", None, None, None, None)
        .unwrap()
        .with_program(fake.to_string_lossy().into_owned());
    let outcome = provider.materialize_locked(&c).unwrap();
    assert!(outcome.success);
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert_eq!(
        trace_text
            .lines()
            .filter(|line| *line == "profile detect --force")
            .count(),
        1,
        "{trace_text}"
    );
    assert!(trace_text.contains("install conanfile.py --lockfile conan.lock"));
    assert!(
        !trace_text.contains("--profile:host"),
        "generated profile should not pass explicit profile flags: {trace_text}"
    );
    let home = ws.path.join(".polyorch/conan-home/cpp/system");
    let profile = home.join("profiles/default");
    assert!(profile.is_file());
    assert!(trace_text.contains(&format!("CONAN_HOME={}", home.display())));
    assert!(!trace_text.contains(&format!("CONAN_HOME={}", ambient_conan.display())));
    assert!(trace_text.contains(&format!("HOME={}", ambient.path.display())));
    assert_eq!(fs::read_dir(&ambient_conan).unwrap().count(), 0);
    let profile_bytes = fs::read(&profile).unwrap();
    let expected_digest = polyorch_core::digest::digest_bytes(&profile_bytes);
    let local_state: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(ws.path.join(".polyorch/local-state.json")).unwrap(),
    )
    .unwrap();
    let record = local_state["conanProfiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "cpp" && item["toolchain"] == "system")
        .expect("conanProfiles record");
    assert_eq!(record["home"], home.to_string_lossy().as_ref());
    assert_eq!(record["profile"], "profiles/default");
    assert_eq!(record["profileDigest"], expected_digest);

    // Reuses an unchanged generated profile on default rerun.
    provider.materialize_locked(&c).unwrap();
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert_eq!(
        trace_text
            .lines()
            .filter(|line| *line == "profile detect --force")
            .count(),
        1,
        "{trace_text}"
    );

    // Changed profile is refused under locked/frozen without invoking the tool.
    fs::write(&profile, b"[settings]\nos=Linux\nchanged=true\n").unwrap();
    let trace_before = fs::read_to_string(&trace).unwrap();
    let locked = ctx(&ws, Mode::Locked)
        .with_env("PATH", &path)
        .with_env("HOME", ambient.path.to_string_lossy());
    let err = provider.materialize_locked(&locked).unwrap_err();
    assert_eq!(err.code(), "POLYORCH_PROVIDER_CONAN_VERIFY_FAILED");
    let frozen = ctx(&ws, Mode::Frozen)
        .with_env("PATH", &path)
        .with_env("HOME", ambient.path.to_string_lossy());
    let err = provider.verify_locked(&frozen).unwrap_err();
    assert_eq!(err.code(), "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED");
    assert_eq!(fs::read_to_string(&trace).unwrap(), trace_before);

    // Restoring the recorded digest makes locked/frozen verification pass without tool calls.
    fs::write(&profile, &profile_bytes).unwrap();
    assert!(provider.materialize_locked(&locked).unwrap().success);
    let trace_before_frozen = fs::read_to_string(&trace).unwrap();
    assert!(provider.verify_locked(&frozen).unwrap().verified);
    assert_eq!(fs::read_to_string(&trace).unwrap(), trace_before_frozen);

    // Frozen verification fails closed if the selected toolchain lacks conan.
    let empty_bin = TempDir::new("conan-empty-bin");
    let missing_frozen = ctx(&ws, Mode::Frozen)
        .with_env("PATH", empty_bin.path.to_string_lossy())
        .with_env("HOME", ambient.path.to_string_lossy());
    let missing_provider = ConanProvider::from_binding("cpp", None, None, None, None).unwrap();
    assert_eq!(
        missing_provider
            .verify_locked(&missing_frozen)
            .unwrap_err()
            .code(),
        "POLYORCH_TOOL_MISSING"
    );
    assert_eq!(fs::read_to_string(&trace).unwrap(), trace_before_frozen);

    // Deleting the generated profile fails frozen verification and reruns detect on default.
    fs::remove_file(&profile).unwrap();
    assert_eq!(
        provider.verify_locked(&frozen).unwrap_err().code(),
        "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"
    );
    provider.materialize_locked(&c).unwrap();
    assert!(profile.is_file());
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert_eq!(
        trace_text
            .lines()
            .filter(|line| *line == "profile detect --force")
            .count(),
        2,
        "{trace_text}"
    );

    // Explicit workspace-relative conan_home overrides the default location.
    let ws2 = conan_workspace("conan-explicit-home");
    let provider2 = ConanProvider::from_binding("cpp", None, None, Some("conan-profile"), None)
        .unwrap()
        .with_program(fake.to_string_lossy().into_owned())
        .with_conan_home("custom-conan-home")
        .unwrap();
    let c2 = ctx(&ws2, Mode::Default).with_env("PATH", &path);
    provider2.materialize_locked(&c2).unwrap();
    assert!(ws2.path.join("custom-conan-home/system").is_dir());
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(trace_text.contains(&format!(
        "CONAN_HOME={}",
        ws2.path.join("custom-conan-home/system").display()
    )));

    // Symlinked workspace Conan home is rejected under frozen verification.
    let ws3 = conan_workspace("conan-symlink-home");
    fs::create_dir_all(ws3.path.join(".polyorch/conan-home/cpp")).unwrap();
    std::os::unix::fs::symlink(
        ws3.path.join("outside-conan-home"),
        ws3.path.join(".polyorch/conan-home/cpp/system"),
    )
    .unwrap();
    let c3 = ctx(&ws3, Mode::Frozen).with_env("PATH", &path);
    assert_eq!(
        provider.verify_locked(&c3).unwrap_err().code(),
        "POLYORCH_PROVIDER_CONAN_HOME_INVALID"
    );
}

#[test]
fn dependency_state_is_toolchain_scoped_and_vcpkg_scratch_stays_in_workspace() {
    let ws = vcpkg_workspace("vcpkg-toolchain-scope");
    let tool_root = TempDir::new("vcpkg-toolchain-root");
    fs::write(tool_root.path.join(".vcpkg-root"), b"").unwrap();
    let trace = tool_root.path.join("trace.log");
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nenv | sort >> '{}'\nroot=''\nbuild=''\npackages=''\nfor arg in \"$@\"; do case \"$arg\" in --x-install-root=*) root=\"${{arg#--x-install-root=}}\";; --x-buildtrees-root=*) build=\"${{arg#--x-buildtrees-root=}}\";; --x-packages-root=*) packages=\"${{arg#--x-packages-root=}}\";; esac; done\n[ -n \"$root\" ] && mkdir -p \"$root\"\n[ -n \"$build\" ] && mkdir -p \"$build\"\n[ -n \"$packages\" ] && mkdir -p \"$packages\"\nexit 0\n",
        trace.display(),
        trace.display()
    );
    let fake = tool_root.path.join("vcpkg");
    write_executable(&fake, &script);
    let provider = VcpkgProvider::from_binding("cpp", None, None, None, Some("x64-linux"))
        .unwrap()
        .with_program(fake.to_string_lossy().into_owned());
    for tc in ["system", "pixi"] {
        let c = ctx(&ws, Mode::Default).with_toolchain_id(tc).with_env(
            "PATH",
            format!("{}:/usr/bin:/bin", tool_root.path.display()),
        );
        let outcome = provider.materialize_locked(&c).unwrap();
        assert!(outcome.success);
        let prefix = format!(".polyorch/deps/vcpkg/cpp/{tc}/x64-linux");
        assert!(outcome.contributions.iter().any(|c| matches!(
            c,
            ProviderContribution::Prefix { path, .. } if path == &prefix
        )));
        let cache = ws.path.join(format!(".polyorch/cache/vcpkg/cpp/{tc}"));
        assert!(cache.join("buildtrees").is_dir());
        assert!(cache.join("packages").is_dir());
        let trace_text = fs::read_to_string(&trace).unwrap();
        assert!(trace_text.contains(&format!(
            "--x-buildtrees-root={}",
            cache.join("buildtrees").display()
        )));
        assert!(trace_text.contains(&format!(
            "--x-packages-root={}",
            cache.join("packages").display()
        )));
        assert!(
            trace_text.contains(&format!(
                "VCPKG_DOWNLOADS={}",
                cache.join("downloads").display()
            )),
            "missing VCPKG_DOWNLOADS in trace:\n{trace_text}"
        );
    }
    assert!(!tool_root.path.join("buildtrees").exists());
    assert!(!tool_root.path.join("packages").exists());
    let root_after = fs::read_dir(&tool_root.path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect::<Vec<_>>();
    assert!(!root_after
        .iter()
        .any(|name| name == "buildtrees" || name == "packages"));

    // Replacing the provider executable invalidates frozen verification via tool identity digest.
    let fake_bytes = fs::read(&fake).unwrap();
    let mut changed = fake_bytes.clone();
    changed.extend_from_slice(b"\n# changed\n");
    fs::write(&fake, &changed).unwrap();
    let frozen = ctx(&ws, Mode::Frozen).with_toolchain_id("pixi").with_env(
        "PATH",
        format!("{}:/usr/bin:/bin", tool_root.path.display()),
    );
    assert_eq!(
        provider.verify_locked(&frozen).unwrap_err().code(),
        "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"
    );
    fs::write(&fake, &fake_bytes).unwrap();

    // Manifest change invalidates frozen verification via the stored fingerprint.
    fs::write(ws.path.join("vcpkg.json"), "{\"name\":\"changed\"}").unwrap();
    let frozen = ctx(&ws, Mode::Frozen).with_toolchain_id("pixi").with_env(
        "PATH",
        format!("{}:/usr/bin:/bin", tool_root.path.display()),
    );
    assert_eq!(
        provider.verify_locked(&frozen).unwrap_err().code(),
        "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"
    );
}

#[test]
fn conan_home_profile_and_state_records_are_toolchain_scoped() {
    let ws = conan_workspace("conan-toolchain-scope");
    let local_state = ws.path.join(".polyorch/local-state.json");
    fs::create_dir_all(ws.path.join(".polyorch")).unwrap();
    fs::write(
        &local_state,
        r#"{"schemaVersion":1,"platform":"linux-x64","tools":[],"providers":[],"plugins":[{"id":"keep-plugin"}],"keep":true,"conanProfiles":[{"id":"cpp","home":"legacy","profileDigest":"legacy"}]}"#,
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&local_state, fs::Permissions::from_mode(0o600)).unwrap();
    }
    let bin = TempDir::new("conan-toolchain-bin");
    let trace = bin.path.join("trace.log");
    let fake = bin.path.join("conan");
    write_executable(
        &fake,
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nenv | sort >> '{}'\nif [ \"$1\" = \"profile\" ] && [ \"$2\" = \"detect\" ]; then\n  mkdir -p \"$CONAN_HOME/profiles\"\n  printf '[settings]\\nos=Linux\\n' > \"$CONAN_HOME/profiles/default\"\n  exit 0\nfi\nif [ \"$1\" = \"install\" ]; then\n  out=''\n  prev=''\n  for arg in \"$@\"; do if [ \"$prev\" = \"--output-folder\" ]; then out=\"$arg\"; fi; prev=\"$arg\"; done\n  mkdir -p \"$out\"\n  touch \"$out/conan_toolchain.cmake\"\n  exit 0\nfi\nexit 0\n",
            trace.display(),
            trace.display()
        ),
    );
    let path = format!("{}:/usr/bin:/bin", bin.path.display());
    let provider = ConanProvider::from_binding("cpp", None, None, None, None)
        .unwrap()
        .with_program(fake.to_string_lossy().into_owned());

    for tc in ["system", "pixi"] {
        let c = ctx(&ws, Mode::Default)
            .with_toolchain_id(tc)
            .with_env("PATH", &path);
        let outcome = provider.materialize_locked(&c).unwrap();
        assert!(outcome.success);
        let home = ws.path.join(format!(".polyorch/conan-home/cpp/{tc}"));
        assert!(home.join("profiles/default").is_file());
        let prefix = format!(".polyorch/deps/conan/cpp/{tc}");
        assert!(outcome.contributions.iter().any(|c| matches!(
            c,
            ProviderContribution::Prefix { path, .. } if path == &prefix
        )));
        let trace_text = fs::read_to_string(&trace).unwrap();
        assert!(trace_text.contains(&format!("CONAN_HOME={}", home.display())));
    }

    let state: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&local_state).unwrap()).unwrap();
    assert_eq!(state["keep"], true);
    assert_eq!(state["plugins"][0]["id"], "keep-plugin");
    let profiles = state["conanProfiles"].as_array().unwrap();
    assert!(profiles
        .iter()
        .any(|r| r["id"] == "cpp" && r["toolchain"] == "system"));
    assert!(profiles
        .iter()
        .any(|r| r["id"] == "cpp" && r["toolchain"] == "pixi"));
    assert!(
        profiles.iter().any(|r| r["home"] == "legacy"),
        "legacy record must be preserved"
    );
    let states = state["dependencyStates"]
        .as_array()
        .expect("dependencyStates records");
    assert!(states.iter().any(|r| r["provider"] == "conan"
        && r["id"] == "cpp"
        && r["toolchain"] == "system"
        && r["fingerprint"].is_string()));
    assert!(states.iter().any(|r| r["provider"] == "conan"
        && r["id"] == "cpp"
        && r["toolchain"] == "pixi"
        && r["fingerprint"].is_string()));

    // Manifest change invalidates frozen verification via fingerprint mismatch.
    fs::write(ws.path.join("conanfile.py"), "# changed\n").unwrap();
    let frozen = ctx(&ws, Mode::Frozen)
        .with_toolchain_id("pixi")
        .with_env("PATH", &path);
    assert_eq!(
        provider.verify_locked(&frozen).unwrap_err().code(),
        "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED"
    );

    // Explicit conan_home is a base directory scoped by toolchain.
    let ws2 = conan_workspace("conan-explicit-scope");
    let provider2 = ConanProvider::from_binding("cpp", None, None, Some("conan-profile"), None)
        .unwrap()
        .with_program(fake.to_string_lossy().into_owned())
        .with_conan_home("custom-conan-home")
        .unwrap();
    let c2 = ctx(&ws2, Mode::Default)
        .with_toolchain_id("pixi")
        .with_env("PATH", &path);
    provider2.materialize_locked(&c2).unwrap();
    assert!(ws2.path.join("custom-conan-home/pixi").is_dir());
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(trace_text.contains(&format!(
        "CONAN_HOME={}",
        ws2.path.join("custom-conan-home/pixi").display()
    )));
}
