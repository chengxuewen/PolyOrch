mod common;

use std::fs;
use std::path::Path;

use common::{copy_fixture_into, host_env_context, write_executable, TempDir};
use polyorch_adapters::{BuildAdapter, CargoAdapter, CargoSelector, Mode, Verb};
use serde_json::json;

fn host_workspace(tag: &str) -> TempDir {
    let workspace = TempDir::new(tag);
    copy_fixture_into(&workspace.path, "crates/host");
    workspace
}

fn host_adapter(selector: CargoSelector) -> CargoAdapter {
    CargoAdapter::new("host", "crates/host/Cargo.toml", selector).expect("adapter")
}

#[test]
fn real_fixture_metadata_build_test_and_artifacts() {
    let workspace = host_workspace("cargo-real");
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    let adapter = host_adapter(CargoSelector::default());

    let probe = adapter.probe_readonly(&ctx).expect("metadata probe");
    assert_eq!(probe.target, "host");
    assert_eq!(probe.adapter, "cargo");
    assert_eq!(probe.default_members, vec!["host".to_string()]);
    assert_eq!(probe.selector["package"], serde_json::Value::Null);
    assert!(!workspace.path.join(".polyorch").exists());
    assert!(probe.native_identity.is_some());

    let plan = adapter.plan(&ctx, Verb::Build).expect("plan");
    assert_eq!(plan.default_members, vec!["host".to_string()]);
    assert!(plan
        .notes
        .iter()
        .any(|note| note.contains("default-members: host")));
    assert_eq!(plan.commands.len(), 1);
    assert_eq!(plan.commands[0].program, "cargo");
    assert!(plan.commands[0].args.contains(&"build".to_string()));
    assert!(plan.commands[0]
        .args
        .contains(&"--message-format=json".to_string()));
    assert!(plan.commands[0].args.contains(&"--target-dir".to_string()));
    assert!(plan.commands[0]
        .args
        .contains(&".polyorch/build/host/linux-x64/cargo".to_string()));
    assert!(!workspace.path.join(".polyorch").exists());

    let build = adapter.run(&ctx, Verb::Build).expect("build");
    assert!(build.success, "cargo build failed: {}", build.logs);
    assert!(!build.artifacts.is_empty());
    let binary = build
        .artifacts
        .iter()
        .find(|artifact| artifact.locator.path.ends_with("/host"))
        .expect("binary artifact");
    assert_eq!(binary.kind, "binary");
    assert!(!binary.locator.path.starts_with('/'));
    assert!(binary
        .locator
        .path
        .starts_with(".polyorch/build/host/linux-x64/cargo/"));
    assert!(workspace.path.join(&binary.locator.path).exists());
    let cached = adapter.artifacts(&ctx).expect("cached artifacts");
    assert_eq!(cached, build.artifacts);

    let test = adapter.run(&ctx, Verb::Test).expect("test");
    assert!(test.success, "cargo test failed: {}", test.logs);
    assert_eq!(test.exit_code, Some(0));
    assert!(test.logs.contains("test result: ok"));
}

#[test]
fn real_workspace_selectors_and_default_members() {
    let workspace = TempDir::new("cargo-workspace");
    fs::create_dir_all(workspace.path.join("crates/a/src")).unwrap();
    fs::create_dir_all(workspace.path.join("crates/b/src")).unwrap();
    fs::write(
        workspace.path.join("Cargo.toml"),
        r#"[workspace]
members = ["crates/a", "crates/b"]
default-members = ["crates/a"]
resolver = "2"

[profile.custom]
inherits = "release"
"#,
    )
    .unwrap();
    fs::write(
        workspace.path.join("crates/a/Cargo.toml"),
        r#"[package]
name = "a"
version = "0.1.0"
edition = "2021"

[features]
extra = []
"#,
    )
    .unwrap();
    fs::write(
        workspace.path.join("crates/a/src/main.rs"),
        "fn main() {}\n",
    )
    .unwrap();
    fs::write(
        workspace.path.join("crates/b/Cargo.toml"),
        r#"[package]
name = "b"
version = "0.1.0"
edition = "2021"
"#,
    )
    .unwrap();
    fs::write(
        workspace.path.join("crates/b/src/main.rs"),
        "fn main() {}\n",
    )
    .unwrap();
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);

    let default_adapter = CargoAdapter::new(
        "a",
        "Cargo.toml",
        CargoSelector {
            features: vec!["extra".into()],
            profile: Some("custom".into()),
            ..CargoSelector::default()
        },
    )
    .unwrap();
    let probe = default_adapter.probe_readonly(&ctx).expect("probe");
    assert_eq!(probe.default_members, vec!["a".to_string()]);
    let plan = default_adapter.plan(&ctx, Verb::Build).expect("plan");
    assert_eq!(plan.default_members, vec!["a".to_string()]);
    assert!(plan.notes.iter().any(|note| note.contains("a")));
    assert!(plan.commands[0].args.contains(&"--features".to_string()));
    assert!(plan.commands[0].args.contains(&"extra".to_string()));
    assert!(plan.commands[0].args.contains(&"--profile".to_string()));
    assert!(plan.commands[0].args.contains(&"custom".to_string()));

    let selected_b = CargoAdapter::new(
        "b",
        "Cargo.toml",
        CargoSelector {
            package: Some("b".into()),
            profile: Some("release".into()),
            ..CargoSelector::default()
        },
    )
    .unwrap();
    let plan = selected_b.plan(&ctx, Verb::Build).expect("package b plan");
    assert!(plan.commands[0].args.contains(&"--package".to_string()));
    assert!(plan.commands[0].args.contains(&"b".to_string()));
    assert!(plan.commands[0].args.contains(&"--profile".to_string()));
    assert!(plan.commands[0].args.contains(&"release".to_string()));

    let missing_package = CargoAdapter::new(
        "missing",
        "Cargo.toml",
        CargoSelector {
            package: Some("missing".into()),
            ..CargoSelector::default()
        },
    )
    .unwrap();
    let error = missing_package
        .probe_readonly(&ctx)
        .expect_err("missing package");
    assert_eq!(error.code(), "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID");

    let missing_feature = CargoAdapter::new(
        "a",
        "Cargo.toml",
        CargoSelector {
            features: vec!["missing".into()],
            ..CargoSelector::default()
        },
    )
    .unwrap();
    let error = missing_feature
        .probe_readonly(&ctx)
        .expect_err("missing feature");
    assert_eq!(error.code(), "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID");

    let missing_profile = CargoAdapter::new(
        "a",
        "Cargo.toml",
        CargoSelector {
            profile: Some("nope".into()),
            ..CargoSelector::default()
        },
    )
    .unwrap();
    let error = missing_profile.probe_readonly(&ctx).expect_err("profile");
    assert_eq!(error.code(), "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID");

    assert!(CargoAdapter::new(
        "a",
        "Cargo.toml",
        CargoSelector {
            package: Some("--workspace".into()),
            ..CargoSelector::default()
        }
    )
    .is_err());
}

#[test]
fn mode_command_flag_mapping_with_fake_cargo_trace() {
    let workspace = host_workspace("cargo-fake");
    let trace_dir = TempDir::new("cargo-trace");
    let trace = trace_dir.path.join("trace.log");
    let fake = trace_dir.path.join("fake-cargo");
    let metadata_json = json!({
        "packages": [{
            "id": "host-id",
            "name": "host",
            "version": "0.1.0",
            "manifest_path": workspace.path.join("crates/host/Cargo.toml").to_string_lossy(),
            "features": {"default": []},
            "targets": [{"name": "host"}]
        }],
        "workspace_members": ["host-id"],
        "workspace_default_members": ["host-id"],
        "workspace_root": workspace.path.join("crates/host").to_string_lossy(),
    });
    let metadata_text = serde_json::to_string(&metadata_json).unwrap();
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nif [ \"$1\" = \"metadata\" ]; then\ncat <<'JSON'\n{}\nJSON\nelse\nprintf '%s\\n' '{{\"reason\":\"build-finished\",\"success\":true}}'\nfi\n",
        trace.display(),
        metadata_text
    );
    write_executable(&fake, &script);

    let run_mode = |mode: Mode| {
        let ctx = host_env_context(&workspace.path, "linux-x64", mode);
        let adapter = host_adapter(CargoSelector::default())
            .with_program(fake.to_string_lossy().into_owned());
        adapter.probe_readonly(&ctx).expect("probe");
        adapter.plan(&ctx, Verb::Build).expect("plan");
        adapter.run(&ctx, Verb::Build).expect("run");
    };
    run_mode(Mode::Default);
    run_mode(Mode::Locked);
    run_mode(Mode::Frozen);

    let lines: Vec<String> = fs::read_to_string(&trace)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(lines.len(), 12);
    let build_lines: Vec<&String> = lines
        .iter()
        .filter(|line| line.starts_with("build "))
        .collect();
    assert_eq!(build_lines.len(), 3);
    let metadata_lines: Vec<&String> = lines
        .iter()
        .filter(|line| line.starts_with("metadata "))
        .collect();
    assert_eq!(metadata_lines.len(), 9);

    assert!(metadata_lines[0].contains("metadata --format-version 1 --no-deps"));
    assert!(!metadata_lines[0].contains("--locked"));
    assert!(!metadata_lines[0].contains("--offline"));
    assert!(!build_lines[0].contains("--locked"));
    assert!(!build_lines[0].contains("--offline"));

    assert!(metadata_lines[3].contains("--locked"));
    assert!(!metadata_lines[3].contains("--offline"));
    assert!(build_lines[1].contains("--locked"));
    assert!(!build_lines[1].contains("--offline"));

    assert!(metadata_lines[6].contains("--locked"));
    assert!(metadata_lines[6].contains("--offline"));
    assert!(build_lines[2].contains("--locked"));
    assert!(build_lines[2].contains("--offline"));
    assert!(build_lines[2].contains("--message-format=json"));
    assert!(!workspace.path.join(".polyorch").exists());
}

#[test]
fn failing_test_maps_exit_code_and_logs() {
    let workspace = TempDir::new("cargo-failing");
    fs::create_dir_all(workspace.path.join("src")).unwrap();
    fs::write(
        workspace.path.join("Cargo.toml"),
        "[package]\nname = \"failing\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    fs::write(
        workspace.path.join("src/main.rs"),
        "fn main() {}\n#[test]\nfn fails() { assert_eq!(1, 2); }\n",
    )
    .unwrap();
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    let adapter = CargoAdapter::new("failing", "Cargo.toml", CargoSelector::default()).unwrap();
    let outcome = adapter.run(&ctx, Verb::Test).expect("test outcome");
    assert!(!outcome.success);
    assert!(outcome.exit_code.unwrap_or(0) != 0);
    assert!(outcome.logs.contains("FAILED") || outcome.logs.contains("test result: FAILED"));
    assert_eq!(
        outcome
            .diagnostics
            .first()
            .map(|diagnostic| diagnostic.code.as_str()),
        Some("POLYORCH_ADAPTER_CARGO_BUILD_FAILED")
    );
}

#[test]
fn metadata_failure_maps_stable_diagnostic() {
    let workspace = host_workspace("cargo-meta-fail");
    let trace_dir = TempDir::new("cargo-meta-fail-bin");
    let fake = trace_dir.path.join("bad-cargo");
    write_executable(&fake, "#!/bin/sh\necho 'metadata exploded' >&2\nexit 3\n");
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    let adapter =
        host_adapter(CargoSelector::default()).with_program(fake.to_string_lossy().into_owned());
    let error = adapter.probe_readonly(&ctx).expect_err("metadata failure");
    assert_eq!(error.code(), "POLYORCH_ADAPTER_CARGO_METADATA_FAILED");
    assert_eq!(
        error
            .diagnostic
            .detail
            .as_ref()
            .and_then(|detail| detail.get("exit_code"))
            .and_then(|value| value.as_i64()),
        Some(3)
    );
}

#[test]
fn offline_plan_on_real_cargo_uses_locked_and_offline() {
    let workspace = host_workspace("cargo-real-frozen");
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Frozen);
    let adapter = host_adapter(CargoSelector::default());
    let probe = adapter.probe_readonly(&ctx).expect("frozen probe");
    assert_eq!(probe.default_members, vec!["host".to_string()]);
    let plan = adapter.plan(&ctx, Verb::Test).expect("frozen plan");
    let args = &plan.commands[0].args;
    assert!(args.contains(&"--locked".to_string()));
    assert!(args.contains(&"--offline".to_string()));
    let position = |needle: &str| {
        args.iter()
            .position(|arg| arg == needle)
            .unwrap_or(usize::MAX)
    };
    assert!(position("--locked") != usize::MAX && position("--offline") != usize::MAX);
}

fn _unused(_: &Path) {}
