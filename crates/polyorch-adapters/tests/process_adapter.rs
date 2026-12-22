mod common;

use std::fs;

use common::TempDir;
use polyorch_adapters::{BuildAdapter, Mode, ProcessAdapter, ProcessManifest, RunContext, Verb};

const MANIFEST: &str = r#"
[build]
command = ["/bin/sh", "-c", "mkdir -p out; printf 'built' > out/artifact.txt; printf '%s' \"$TOKEN\" > out/secret.txt; printf '%s' \"$HOME\" > out/home.txt; printf 'token=%s\\n' \"$TOKEN\""]
cwd = "."
env = { LITERAL = "yes" }
pass_env = ["HOME"]
secrets = ["TOKEN"]
inputs = ["src/input.txt"]
outputs = ["out/", "out/artifact.txt", "out/secret.txt", "out/home.txt"]
[[build.artifacts]]
id = "artifact"
path = "out/artifact.txt"
kind = "file"

[test]
command = ["/bin/sh", "-c", "echo test-ok"]
outputs = []
"#;

#[test]
fn process_manifest_subset_validation() {
    let valid = MANIFEST;
    let manifest = ProcessManifest::parse(valid).expect("valid manifest");
    assert!(manifest.build.is_some());
    assert!(manifest.test.is_some());
    assert!(manifest.run.is_none());

    let unknown = format!("{valid}\n[build.unknown]\n");
    let error = ProcessManifest::parse(&unknown).expect_err("unknown field");
    assert_eq!(error.code(), "POLYORCH_CONFIG_INVALID_SYNTAX");

    let not_covered = r#"
[build]
command = ["/bin/sh", "-c", "true"]
outputs = ["out/"]
[[build.artifacts]]
id = "x"
path = "other/file"
"#;
    let error = ProcessManifest::parse(not_covered).expect_err("artifact must be under outputs");
    assert_eq!(error.code(), "POLYORCH_CONFIG_INVALID_VALUE");

    let empty_command = r#"
[build]
command = []
"#;
    let error = ProcessManifest::parse(empty_command).expect_err("empty command");
    assert_eq!(error.code(), "POLYORCH_CONFIG_INVALID_VALUE");

    let bad_path = r#"
[build]
command = ["echo"]
outputs = ["../escape"]
"#;
    let error = ProcessManifest::parse(bad_path).expect_err("escaping path");
    assert_eq!(error.code(), "POLYORCH_CONFIG_INVALID_PATH");
}

#[test]
fn process_plan_is_readonly_and_secret_free() {
    let workspace = TempDir::new("process-plan");
    fs::create_dir_all(workspace.path.join("src")).unwrap();
    fs::write(workspace.path.join("src/input.txt"), "in").unwrap();
    fs::write(workspace.path.join("process.toml"), MANIFEST).unwrap();
    let ctx = RunContext::new(&workspace.path, "linux-x64", Mode::Default)
        .with_env("PATH", std::env::var("PATH").unwrap_or_default())
        .with_secret("TOKEN", "top-secret-value");
    let adapter = ProcessAdapter::new("tool", "process.toml").unwrap();

    let probe = adapter.probe_readonly(&ctx).expect("probe");
    assert_eq!(
        probe.selector["verbs"],
        serde_json::json!(["build", "test"])
    );
    let graph = adapter.graph(&ctx).expect("graph");
    assert_eq!(graph.nodes[0].verbs.len(), 2);
    let plan = adapter.plan(&ctx, Verb::Build).expect("plan");
    assert_eq!(plan.commands.len(), 1);
    assert_eq!(plan.commands[0].program, "/bin/sh");
    assert_eq!(plan.outputs[0], "out");
    assert!(plan.commands[0].env_keys.contains(&"TOKEN".to_string()));
    assert!(plan.commands[0].env_keys.contains(&"LITERAL".to_string()));
    let json = serde_json::to_string(&plan).unwrap();
    assert!(!json.contains("top-secret-value"));
    assert!(!workspace.path.join("out").exists());
    assert!(!workspace.path.join(".polyorch").exists());
}

#[test]
fn process_run_executes_without_shell_expansion_and_redacts_secrets() {
    let workspace = TempDir::new("process-run");
    fs::create_dir_all(workspace.path.join("src")).unwrap();
    fs::write(workspace.path.join("src/input.txt"), "in").unwrap();
    fs::write(workspace.path.join("process.toml"), MANIFEST).unwrap();
    let ctx = RunContext::new(&workspace.path, "linux-x64", Mode::Default)
        .with_env("PATH", std::env::var("PATH").unwrap_or_default())
        .with_secret("TOKEN", "s3cr3t-token");
    let adapter = ProcessAdapter::new("tool", "process.toml").unwrap();

    let outcome = adapter.run(&ctx, Verb::Build).expect("run build");
    assert!(outcome.success, "logs: {}", outcome.logs);
    assert_eq!(outcome.exit_code, Some(0));
    assert_eq!(
        fs::read_to_string(workspace.path.join("out/artifact.txt")).unwrap(),
        "built"
    );
    assert_eq!(
        fs::read_to_string(workspace.path.join("out/secret.txt")).unwrap(),
        "s3cr3t-token"
    );
    assert!(!fs::read_to_string(workspace.path.join("out/home.txt"))
        .unwrap()
        .is_empty());
    assert!(outcome.stdout.contains("<redacted:TOKEN>"));
    assert!(!outcome.stdout.contains("s3cr3t-token"));
    assert!(!outcome.logs.contains("s3cr3t-token"));
    assert_eq!(outcome.artifacts.len(), 1);
    assert_eq!(outcome.artifacts[0].locator.path, "out/artifact.txt");
    assert_eq!(outcome.artifacts[0].id, "artifact");

    let test = adapter.run(&ctx, Verb::Test).expect("run test");
    assert!(test.success);
    assert!(test.logs.contains("test-ok"));
    assert!(
        adapter.run(&ctx, Verb::Pack).unwrap_err().code()
            == "POLYORCH_ADAPTER_CAPABILITY_UNAVAILABLE"
    );
}

#[test]
fn process_run_literal_arguments_are_not_shell_expanded() {
    let workspace = TempDir::new("process-no-expansion");
    fs::write(
        workspace.path.join("process.toml"),
        r#"
[build]
command = ["/bin/echo", "$TOKEN", "*"]
outputs = []
"#,
    )
    .unwrap();
    let ctx = RunContext::new(&workspace.path, "linux-x64", Mode::Default)
        .with_env("PATH", std::env::var("PATH").unwrap_or_default())
        .with_secret("TOKEN", "s3cr3t");
    let adapter = ProcessAdapter::new("tool", "process.toml").unwrap();
    let outcome = adapter.run(&ctx, Verb::Build).unwrap();
    assert!(outcome.success, "logs: {}", outcome.logs);
    assert!(outcome.stdout.contains("$TOKEN *"));
    assert!(!outcome.stdout.contains("s3cr3t"));
}

#[test]
fn missing_secret_pass_env_and_failure_mapping() {
    let workspace = TempDir::new("process-errors");
    fs::write(workspace.path.join("process.toml"), MANIFEST).unwrap();
    let ctx = RunContext::new(&workspace.path, "linux-x64", Mode::Default)
        .with_env("PATH", std::env::var("PATH").unwrap_or_default());
    let adapter = ProcessAdapter::new("tool", "process.toml").unwrap();
    let error = adapter.run(&ctx, Verb::Build).expect_err("missing secret");
    assert_eq!(error.code(), "POLYORCH_TASK_SECRET_MISSING");

    fs::write(
        workspace.path.join("failing.toml"),
        r#"
[test]
command = ["/bin/sh", "-c", "echo fail >&2; exit 7"]
pass_env = ["POLYORCH_TEST_MISSING_ENV_VAR_XYZ"]
"#,
    )
    .unwrap();
    let adapter = ProcessAdapter::new("tool", "failing.toml").unwrap();
    let error = adapter.run(&ctx, Verb::Test).expect_err("missing pass_env");
    assert_eq!(error.code(), "POLYORCH_TASK_PASS_ENV_MISSING");

    fs::write(
        workspace.path.join("failing.toml"),
        r#"
[test]
command = ["/bin/sh", "-c", "echo fail >&2; exit 7"]
"#,
    )
    .unwrap();
    let outcome = adapter.run(&ctx, Verb::Test).expect("outcome");
    assert!(!outcome.success);
    assert_eq!(outcome.exit_code, Some(7));
    assert!(outcome.logs.contains("fail"));
    assert_eq!(
        outcome.diagnostics[0].code,
        "POLYORCH_ADAPTER_PROCESS_EXEC_FAILED"
    );
}
