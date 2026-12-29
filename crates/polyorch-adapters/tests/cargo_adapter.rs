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

#[test]
fn cargo_clean_is_owned_and_runs_without_external_command_or_path() {
    let workspace = host_workspace("cargo-clean");
    let ctx = polyorch_adapters::RunContext::new(&workspace.path, "linux-x64", Mode::Default);
    let adapter =
        host_adapter(CargoSelector::default()).with_program("/nonexistent/cargo-must-not-run");
    let target_rel = ".polyorch/build/host/linux-x64/cargo";
    let owned = workspace.path.join(target_rel);
    fs::create_dir_all(owned.join("debug")).unwrap();
    fs::write(owned.join("debug/artifact"), "built").unwrap();

    let plan = adapter.plan(&ctx, Verb::Clean).expect("clean plan");
    assert!(
        plan.commands.is_empty(),
        "clean plan must not declare external commands: {:?}",
        plan.commands
    );
    assert_eq!(plan.outputs, vec![target_rel.to_string()]);

    let outcome = adapter.run(&ctx, Verb::Clean).expect("clean run");
    assert!(outcome.success, "{}", outcome.logs);
    assert!(!owned.exists(), "clean must remove owned Cargo target dir");
    let missing = adapter.run(&ctx, Verb::Clean).expect("clean no-op");
    assert!(missing.success);

    // Symlink target or escaping build root must fail without touching outside state.
    let outside = TempDir::new("cargo-clean-outside");
    let marker = outside.path.join("marker");
    fs::write(&marker, "keep").unwrap();
    fs::create_dir_all(workspace.path.join(".polyorch/build/host/linux-x64")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(&outside.path, &owned).unwrap();
        let error = adapter.run(&ctx, Verb::Clean).expect_err("symlink target");
        assert!(
            error.diagnostic.message.contains("symlink"),
            "{}",
            error.diagnostic.message
        );
        assert!(marker.is_file(), "outside state must remain untouched");
        fs::remove_file(&owned).unwrap();
    }

    let outside_root = TempDir::new("cargo-clean-escape");
    let escaped = outside_root.path.join("host/linux-x64/cargo");
    fs::create_dir_all(&escaped).unwrap();
    fs::write(escaped.join("keep"), "keep").unwrap();
    let mut escaped_ctx =
        polyorch_adapters::RunContext::new(&workspace.path, "linux-x64", Mode::Default);
    escaped_ctx.build_root = outside_root.path.to_path_buf();
    let error = adapter
        .run(&escaped_ctx, Verb::Clean)
        .expect_err("escaping target dir");
    assert!(
        error.diagnostic.message.contains("outside the workspace"),
        "{}",
        error.diagnostic.message
    );
    assert!(escaped.join("keep").is_file());
}

#[test]
fn cargo_pack_default_reports_crate_outputs_and_excludes_tmp_crate() {
    let workspace = host_workspace("cargo-pack-default");
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    let adapter = host_adapter(CargoSelector::default());
    let outcome = adapter.run(&ctx, Verb::Pack).expect("default pack");
    assert!(outcome.success, "{}", outcome.logs);
    let crate_outputs: Vec<&String> = outcome
        .outputs
        .iter()
        .filter(|output| output.ends_with(".crate"))
        .collect();
    assert_eq!(crate_outputs.len(), 1, "{:?}", outcome.outputs);
    assert!(
        crate_outputs[0].starts_with(".polyorch/build/host/linux-x64/cargo/package/"),
        "{}",
        crate_outputs[0]
    );
    assert!(!crate_outputs[0].contains("tmp-crate"));
    assert!(workspace.path.join(crate_outputs[0]).is_file());
    assert!(!outcome.artifacts.is_empty());
    for artifact in &outcome.artifacts {
        assert!(artifact.locator.path.ends_with(".crate"));
        assert!(!artifact.locator.path.contains("tmp-crate"));
    }
    assert_eq!(adapter.artifacts(&ctx).unwrap(), outcome.artifacts);

    // Scratch directory content must not be reported if present.
    let package_dir = workspace
        .path
        .join(".polyorch/build/host/linux-x64/cargo/package");
    let scratch_file = package_dir.join("tmp-crate/leak.crate");
    fs::create_dir_all(scratch_file.parent().unwrap()).unwrap();
    fs::write(&scratch_file, "scratch").unwrap();
    let outcome = adapter.run(&ctx, Verb::Pack).expect("pack with scratch");
    assert!(outcome.success, "{}", outcome.logs);
    assert!(outcome
        .outputs
        .iter()
        .all(|output| !output.contains("tmp-crate")));
    assert!(outcome
        .artifacts
        .iter()
        .all(|artifact| !artifact.locator.path.contains("tmp-crate")));

    // Explicit --out-dir keeps copying crates and reporting the destination dir.
    let out_ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default)
        .with_action_out_dir("dist/explicit");
    let outcome = adapter.run(&out_ctx, Verb::Pack).expect("explicit pack");
    assert!(outcome.success, "{}", outcome.logs);
    assert_eq!(outcome.outputs, vec!["dist/explicit".to_string()]);
    let copied: Vec<_> = fs::read_dir(workspace.path.join("dist/explicit"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("crate"))
        .collect();
    assert_eq!(copied.len(), 1, "{copied:?}");
}

#[test]
fn cargo_compiler_spans_map_to_native_location_and_failure_detail() {
    let workspace = TempDir::new("cargo-span-location");
    fs::create_dir_all(workspace.path.join("rust/src")).unwrap();
    fs::write(
        workspace.path.join("rust/src/main.rs"),
        "fn main() { let x = 1; }\n",
    )
    .unwrap();
    fs::write(
        workspace.path.join("rust/Cargo.toml"),
        "[package]\nname = \"span\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    let trace_dir = TempDir::new("cargo-span-bin");
    let fake = trace_dir.path.join("fake-cargo");
    let metadata = json!({
        "packages": [{
            "id": "span-id",
            "name": "span",
            "version": "0.1.0",
            "manifest_path": workspace.path.join("rust/Cargo.toml").to_string_lossy(),
            "features": {},
            "targets": [{"name": "span"}]
        }],
        "workspace_members": ["span-id"],
        "workspace_default_members": ["span-id"],
        "workspace_root": workspace.path.to_string_lossy(),
    });
    let script = format!(
        r#"#!/bin/sh
if [ "$1" = "metadata" ]; then
cat <<'JSON'
{metadata}
JSON
exit 0
fi
if [ "$1" = "build" ]; then
cat <<'JSON'
{{"reason":"compiler-message","message":{{"level":"warning","message":"unused variable","code":null,"rendered":"warning: unused variable\n  --> rust/src/main.rs:1:14\n","spans":[{{"file_name":"rust/other.rs","is_primary":false,"line_start":9,"column_start":1,"line_end":9,"column_end":2}},{{"file_name":"rust/src/main.rs","is_primary":true,"line_start":1,"column_start":14,"line_end":1,"column_end":18}}]}}}}
{{"reason":"build-finished","success":true}}
JSON
exit 0
fi
cat <<'JSON'
{{"reason":"compiler-message","message":{{"level":"error","message":"mismatched types","code":{{"code":"E0308"}},"rendered":"error[E0308]: mismatched types\n  --> rust/src/main.rs:1:22\n","spans":[{{"file_name":"rust/src/main.rs","is_primary":true,"line_start":1,"column_start":22,"line_end":1,"column_end":30}}]}}}}
{{"reason":"build-finished","success":false}}
JSON
exit 1
"#,
        metadata = serde_json::to_string(&metadata).unwrap()
    );
    write_executable(&fake, &script);
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    let adapter = CargoAdapter::new("span", "rust/Cargo.toml", CargoSelector::default())
        .unwrap()
        .with_program(fake.to_string_lossy().into_owned());

    let build = adapter.run(&ctx, Verb::Build).expect("build outcome");
    assert!(build.success, "{}", build.logs);
    assert_eq!(build.compiler_diagnostics.len(), 1);
    let diag = &build.compiler_diagnostics[0];
    assert_eq!(diag.source, "rustc");
    assert_eq!(diag.severity, "warning");
    let location = diag.location.as_ref().expect("primary span location");
    assert_eq!(location.path, "rust/src/main.rs");
    assert_eq!(location.line, 1);
    assert_eq!(location.column, 14);
    assert_eq!(location.end_line, Some(1));
    assert_eq!(location.end_column, Some(18));
    assert!(diag
        .rendered
        .as_deref()
        .unwrap()
        .contains("rust/src/main.rs:1:14"));
    assert!(build.diagnostics.is_empty());

    let failed = adapter.run(&ctx, Verb::Test).expect("test outcome");
    assert!(!failed.success);
    assert_eq!(failed.compiler_diagnostics.len(), 1);
    let location = failed.compiler_diagnostics[0]
        .location
        .as_ref()
        .expect("error span location");
    assert_eq!(location.path, "rust/src/main.rs");
    assert_eq!(location.line, 1);
    assert_eq!(location.column, 22);
    assert_eq!(failed.diagnostics.len(), 1);
    assert_eq!(
        failed.diagnostics[0].code,
        "POLYORCH_ADAPTER_CARGO_BUILD_FAILED"
    );
    let detail_location = failed.diagnostics[0]
        .detail
        .as_ref()
        .and_then(|detail| detail.get("location"))
        .expect("failure diagnostic detail.location");
    assert_eq!(detail_location["path"], "rust/src/main.rs");
    assert_eq!(detail_location["line"], 1);
    assert_eq!(detail_location["column"], 22);
    assert_eq!(detail_location["endLine"], 1);
    assert_eq!(detail_location["endColumn"], 30);
}
