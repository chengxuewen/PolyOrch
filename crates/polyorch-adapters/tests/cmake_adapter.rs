mod common;

use std::fs;
use std::path::Path;

use common::{copy_fixture_into, host_env_context, TempDir};
use polyorch_adapters::{BuildAdapter, CmakeAdapter, CmakeSelector, Mode, RunContext, Verb};

fn cmake_workspace(tag: &str) -> TempDir {
    let workspace = TempDir::new(tag);
    copy_fixture_into(&workspace.path, "native");
    // The shared workspace-min fixture is mid-migration between C++ and C;
    // keep the test self-contained with valid C for the C project.
    let main_c = workspace.path.join("native/main.c");
    if let Ok(text) = fs::read_to_string(&main_c) {
        if text.contains("extern \"C\"") {
            fs::write(&main_c, "int acme_engine_version(void) { return 1; }\n")
                .expect("write valid C source");
        }
    }
    workspace
}

fn adapter() -> CmakeAdapter {
    CmakeAdapter::new(
        "cpp_core",
        "native/CMakePresets.json",
        CmakeSelector {
            preset: "release".into(),
            native_target: None,
        },
    )
    .expect("adapter")
}

#[test]
fn readonly_probe_and_plan_do_not_configure_or_write() {
    let workspace = cmake_workspace("cmake-plan");
    let ctx = RunContext::new(&workspace.path, "linux-x64", Mode::Default);
    let adapter = adapter();

    let probe = adapter.probe_readonly(&ctx).expect("probe");
    assert_eq!(probe.target, "cpp_core");
    assert_eq!(probe.adapter, "cmake");
    assert_eq!(probe.manifest, "native/CMakePresets.json");
    assert_eq!(probe.selector["preset"], "release");
    assert!(probe.native_identity.is_some());
    assert!(!workspace.path.join(".polyorch").exists());

    let plan = adapter.plan(&ctx, Verb::Build).expect("plan");
    assert!(plan.requires_configure);
    assert_eq!(plan.commands.len(), 1);
    assert_eq!(plan.commands[0].program, "cmake");
    assert!(plan.commands[0].args.contains(&"--build".to_string()));
    assert!(plan.commands[0]
        .args
        .contains(&".polyorch/build/cpp_core/release".to_string()));
    let configure = adapter.plan(&ctx, Verb::Configure).expect("configure plan");
    assert_eq!(configure.commands[0].program, "cmake");
    assert!(configure.commands[0].args.contains(&"--preset".to_string()));
    assert!(!workspace.path.join(".polyorch").exists());
    assert!(!workspace.path.join("native/CMakeCache.txt").exists());

    let frozen = RunContext::new(&workspace.path, "linux-x64", Mode::Frozen);
    let plan = adapter.plan(&frozen, Verb::Configure).expect("frozen plan");
    assert!(plan.commands[0]
        .args
        .iter()
        .any(|arg| arg == "-DFETCHCONTENT_FULLY_DISCONNECTED=ON"));
    assert!(!workspace.path.join(".polyorch").exists());
}

#[test]
fn configure_build_pack_test_clean_and_shared_library_artifact() {
    let workspace = cmake_workspace("cmake-run");
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    let adapter = adapter();

    let probe = adapter.probe_configure(&ctx).expect("configure probe");
    assert_eq!(
        probe.file_api_query.as_deref(),
        Some(".polyorch/build/cpp_core/release/.cmake/api/v1/query/client-polyorch/codemodel-v2")
    );
    assert!(workspace
        .path
        .join(".polyorch/build/cpp_core/release/.cmake/api/v1/query/client-polyorch/codemodel-v2")
        .is_file());
    assert!(workspace
        .path
        .join(".polyorch/build/cpp_core/release/CMakeCache.txt")
        .is_file());

    let build = adapter.run(&ctx, Verb::Build).expect("build");
    assert!(build.success, "build failed: {}", build.logs);
    let artifacts = adapter.artifacts(&ctx).expect("artifacts");
    assert!(!artifacts.is_empty());
    let shared_lib = artifacts
        .iter()
        .find(|artifact| artifact.locator.path.ends_with("libengine.so"))
        .expect("shared library artifact");
    assert_eq!(shared_lib.kind, "library");
    assert!(!shared_lib.locator.path.starts_with('/'));
    assert!(shared_lib
        .locator
        .path
        .starts_with(".polyorch/build/cpp_core/release/"));
    assert!(workspace.path.join(&shared_lib.locator.path).exists());
    assert!(shared_lib
        .locator
        .native
        .as_ref()
        .map(|native| native.contains_key("cmake_target"))
        .unwrap_or(false));

    let test = adapter.run(&ctx, Verb::Test).expect("test");
    assert!(test.success, "ctest failed: {}", test.logs);

    let plan = adapter.plan(&ctx, Verb::Pack).expect("pack plan");
    assert!(!plan.outputs.is_empty());
    assert!(plan.outputs[0].ends_with("/install"));
    let pack = adapter.run(&ctx, Verb::Pack).expect("pack");
    assert!(pack.success, "pack failed: {}", pack.logs);
    let staging = workspace.path.join(&pack.outputs[0]);
    assert!(staging.join("lib/libengine.so").exists());
    assert!(
        !pack.artifacts.is_empty(),
        "pack must discover installed artifacts"
    );
    assert!(pack
        .artifacts
        .iter()
        .all(|artifact| artifact.locator.path.starts_with(&pack.outputs[0])));
    assert!(pack
        .artifacts
        .iter()
        .any(|artifact| artifact.locator.path.ends_with("lib/libengine.so")));

    let clean = adapter.run(&ctx, Verb::Clean).expect("clean");
    assert!(clean.success, "clean failed: {}", clean.logs);
}

#[test]
fn pack_fails_closed_when_no_install_rules_install_nothing() {
    let workspace = cmake_workspace("cmake-empty-pack");
    fs::write(
        workspace.path.join("native/CMakeLists.txt"),
        "cmake_minimum_required(VERSION 3.16)\nproject(acme_native C)\nadd_library(engine SHARED main.c)\n",
    )
    .unwrap();
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    adapter()
        .run(&ctx, Verb::Configure)
        .expect("configure before pack");
    let error = adapter()
        .run(&ctx, Verb::Pack)
        .expect_err("pack without install rules must fail");
    assert_eq!(error.code(), "POLYORCH_ADAPTER_CMAKE_PACK_EMPTY");
    assert!(
        error.diagnostic.message.contains("install"),
        "unexpected message: {}",
        error.diagnostic.message
    );
    assert!(!workspace
        .path
        .join(".polyorch/build/cpp_core/release/install")
        .exists());
}

#[test]
fn rejects_binary_dir_inside_source_or_outside_managed_build_root() {
    for (tag, binary_dir, reason) in [
        ("cmake-inside", "${sourceDir}/build", "inside_source"),
        (
            "cmake-outside",
            "${sourceDir}/../outside-build",
            "outside_build_root",
        ),
    ] {
        let workspace = TempDir::new(tag);
        fs::create_dir_all(workspace.path.join("native")).unwrap();
        fs::write(
            workspace.path.join("native/CMakeLists.txt"),
            "cmake_minimum_required(VERSION 3.16)\nproject(acme C)\n",
        )
        .unwrap();
        fs::write(
            workspace.path.join("native/CMakePresets.json"),
            format!(
                r#"{{"version": 3, "configurePresets": [{{"name": "release", "binaryDir": "{binary_dir}"}}]}}"#
            ),
        )
        .unwrap();
        let ctx = RunContext::new(&workspace.path, "linux-x64", Mode::Default);
        let adapter = adapter();
        let error = adapter
            .probe_readonly(&ctx)
            .expect_err("must reject binaryDir");
        assert_eq!(error.code(), "POLYORCH_ADAPTER_CMAKE_BINARY_DIR_IN_SOURCE");
        assert_eq!(
            error
                .diagnostic
                .detail
                .as_ref()
                .and_then(|detail| detail.get("reason"))
                .and_then(|value| value.as_str()),
            Some(reason)
        );
        assert!(adapter.plan(&ctx, Verb::Build).is_err());
        assert!(!workspace.path.join(".polyorch").exists());
        assert!(!Path::new(&workspace.path.join("native/build")).exists());
    }
}

#[test]
fn missing_preset_and_raw_flag_selectors_are_rejected() {
    let workspace = cmake_workspace("cmake-selector");
    let ctx = RunContext::new(&workspace.path, "linux-x64", Mode::Default);
    let missing = CmakeAdapter::new(
        "cpp_core",
        "native/CMakePresets.json",
        CmakeSelector {
            preset: "debug".into(),
            native_target: None,
        },
    )
    .unwrap();
    let error = missing.probe_readonly(&ctx).expect_err("missing preset");
    assert_eq!(error.code(), "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID");

    let raw_flag = CmakeAdapter::new(
        "cpp_core",
        "native/CMakePresets.json",
        CmakeSelector {
            preset: "release".into(),
            native_target: Some("--parallel".into()),
        },
    );
    assert!(raw_flag.is_err());
}

#[test]
fn absent_preset_binary_dir_uses_declared_build_root() {
    let workspace = TempDir::new("cmake-default-build-root");
    fs::create_dir_all(workspace.path.join("native")).unwrap();
    fs::write(
        workspace.path.join("native/CMakeLists.txt"),
        "cmake_minimum_required(VERSION 3.16)\nproject(acme C)\n",
    )
    .unwrap();
    fs::write(
        workspace.path.join("native/CMakePresets.json"),
        r#"{"version": 3, "configurePresets": [{"name": "release"}]}"#,
    )
    .unwrap();
    let ctx = RunContext::new(&workspace.path, "linux-x64", Mode::Default);
    let probe = adapter().probe_readonly(&ctx).expect("probe");
    assert_eq!(
        probe.file_api_query.as_deref(),
        Some(
            ".polyorch/build/cpp_core/linux-x64/release/.cmake/api/v1/query/client-polyorch/codemodel-v2"
        )
    );
    let plan = adapter().plan(&ctx, Verb::Build).expect("plan");
    assert!(plan.commands[0]
        .args
        .contains(&".polyorch/build/cpp_core/linux-x64/release".to_string()));
    assert!(!workspace.path.join(".polyorch").exists());
}

#[test]
fn clean_and_pack_reject_symlinked_parent_destinations() {
    let workspace = cmake_workspace("cmake-symlink");
    let outside = TempDir::new("cmake-symlink-outside");
    fs::create_dir_all(outside.path.join("cpp_core/release/keep")).unwrap();
    fs::write(outside.path.join("keep.txt"), b"keep").unwrap();
    fs::create_dir_all(workspace.path.join(".polyorch")).unwrap();
    std::os::unix::fs::symlink(&outside.path, workspace.path.join(".polyorch/build")).unwrap();
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    let clean_adapter = adapter();
    let err = clean_adapter.run(&ctx, Verb::Clean).unwrap_err();
    let clean_message = err.diagnostic.message.clone();
    assert!(
        clean_message.contains("symlink") || clean_message.contains("unsafe"),
        "unexpected clean error: {clean_message}"
    );
    assert_eq!(fs::read(outside.path.join("keep.txt")).unwrap(), b"keep");
    assert!(!outside.path.join("build").exists());

    let workspace = cmake_workspace("cmake-pack-symlink");
    let outside = TempDir::new("cmake-pack-outside");
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    let pack_adapter = adapter();
    pack_adapter.run(&ctx, Verb::Configure).expect("configure");
    std::os::unix::fs::symlink(&outside.path, workspace.path.join("outlink")).unwrap();
    let mut pack_ctx = ctx.clone();
    pack_ctx.action_out_dir = Some("outlink/pack".into());
    let err = pack_adapter.run(&pack_ctx, Verb::Pack).unwrap_err();
    let pack_message = err.diagnostic.message.clone();
    assert!(
        pack_message.contains("symlink") || pack_message.contains("unsafe"),
        "unexpected pack error: {pack_message}"
    );
    assert!(!outside.path.join("pack").exists());
}

#[test]
fn configure_cache_identity_invalidates_on_context_identity_change() {
    let workspace = cmake_workspace("cmake-cache-identity");
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    let adapter = adapter();
    let first = adapter.run(&ctx, Verb::Configure).expect("configure");
    assert!(first.success);
    let second = adapter.run(&ctx, Verb::Configure).expect("reconfigure");
    assert!(second.success);
    assert!(
        second.logs.contains("cache is up to date"),
        "expected cache reuse, got: {}",
        second.logs
    );
    let changed = ctx
        .clone()
        .with_identity("target", "same-env-different-binding");
    let third = adapter.run(&changed, Verb::Configure).expect("reconfigure");
    assert!(third.success);
    assert!(
        !third.logs.contains("cache is up to date"),
        "identity change must reconfigure, got: {}",
        third.logs
    );
    let marker = fs::read_to_string(
        workspace
            .path
            .join(".polyorch/build/cpp_core/release/.polyorch-configure-env.json"),
    )
    .unwrap();
    assert!(marker.contains("same-env-different-binding"), "{marker}");
    // Context identity is not derived from env text alone: same env, new identity reconfigures.
    let fourth = changed
        .clone()
        .with_identity("providers", "activation-changed");
    let outcome = adapter.run(&fourth, Verb::Configure).expect("reconfigure");
    assert!(!outcome.logs.contains("cache is up to date"));
}
