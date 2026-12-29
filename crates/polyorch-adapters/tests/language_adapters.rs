mod common;

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{copy_dir, host_env_context, write_executable, TempDir};
use polyorch_adapters::{
    BuildAdapter, LanguageAdapter, LanguageKind, LanguageSelector, Mode, Verb,
};

const KINDS: [LanguageKind; 7] = [
    LanguageKind::Python,
    LanguageKind::Node,
    LanguageKind::Dotnet,
    LanguageKind::Gradle,
    LanguageKind::Flutter,
    LanguageKind::Swiftpm,
    LanguageKind::Colcon,
];

fn repo_fixture(kind: LanguageKind) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/languages")
        .join(kind.id())
}

fn copy_fixture(workspace: &Path, kind: LanguageKind) {
    copy_dir(&repo_fixture(kind), &workspace.join(kind.id()));
}

fn manifest_for(kind: LanguageKind) -> &'static str {
    match kind {
        LanguageKind::Python => "python/pyproject.toml",
        LanguageKind::Node => "node/package.json",
        LanguageKind::Dotnet => "dotnet/Fixture.csproj",
        LanguageKind::Gradle => "gradle/build.gradle",
        LanguageKind::Flutter => "flutter/pubspec.yaml",
        LanguageKind::Swiftpm => "swiftpm/Package.swift",
        LanguageKind::Colcon => "colcon/package.xml",
    }
}

fn selector_for(kind: LanguageKind) -> LanguageSelector {
    match kind {
        LanguageKind::Python => LanguageSelector::default(),
        LanguageKind::Node => LanguageSelector {
            package: Some("@fixture/core".into()),
            ..LanguageSelector::default()
        },
        LanguageKind::Dotnet => LanguageSelector {
            profile: Some("Release".into()),
            native_target: Some("net8.0".into()),
            ..LanguageSelector::default()
        },
        LanguageKind::Gradle => LanguageSelector {
            package: Some("app".into()),
            ..LanguageSelector::default()
        },
        LanguageKind::Flutter => LanguageSelector {
            package: Some("polyorch_flutter_fixture".into()),
            profile: Some("release".into()),
            native_target: Some("web".into()),
            ..LanguageSelector::default()
        },
        LanguageKind::Swiftpm => LanguageSelector {
            package: Some("PolyOrchSwiftFixture".into()),
            profile: Some("release".into()),
            native_target: Some("fixture".into()),
            ..LanguageSelector::default()
        },
        LanguageKind::Colcon => LanguageSelector {
            package: Some("polyorch_colcon_fixture".into()),
            profile: Some("release".into()),
            ..LanguageSelector::default()
        },
    }
}

fn adapter_for(kind: LanguageKind) -> LanguageAdapter {
    LanguageAdapter::new(kind, kind.id(), manifest_for(kind), selector_for(kind)).expect("adapter")
}

fn fixture_workspace(kind: LanguageKind) -> TempDir {
    let workspace = TempDir::new(&format!("lang-{}", kind.id()));
    copy_fixture(&workspace.path, kind);
    workspace
}

fn verb_name(verb: Verb) -> &'static str {
    verb.as_str()
}

fn shell_quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
}

fn fake_tool_script(kind: LanguageKind, trace: &Path, env_dump: &Path, workspace: &Path) -> String {
    let mut script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> {}\nprintf '%s' \"${{AWS_SECRET_ACCESS_KEY:-}}\" > {}\necho 'token=supersecret'\nif [ -f {} ]; then echo boom >&2; exit 3; fi\nif [ -f {} ]; then sleep 5 & echo $! > {}; wait; fi\n",
        shell_quote(trace),
        shell_quote(env_dump),
        shell_quote(&workspace.join("fail")),
        shell_quote(&workspace.join("hang")),
        shell_quote(&workspace.join("child.pid")),
    );
    let writer = match kind {
        LanguageKind::Python => {
            r#"out=''
while [ $# -gt 0 ]; do
  case "$1" in --out-dir) shift; out="$1";; esac
  shift
done
if [ -n "$out" ]; then mkdir -p "$out"; : > "$out/polyorch_python_fixture-0.1.0-py3-none-any.whl"; fi
"#
        }
        LanguageKind::Node => {
            r#"out=''
while [ $# -gt 0 ]; do
  case "$1" in --pack-destination) shift; out="$1";; esac
  shift
done
if [ -n "$out" ]; then mkdir -p "$out"; : > "$out/fixture-core-0.1.0.tgz"; fi
"#
        }
        LanguageKind::Dotnet => {
            r#"out=''
while [ $# -gt 0 ]; do
  case "$1" in --output) shift; out="$1";; esac
  shift
done
if [ -n "$out" ]; then mkdir -p "$out"; : > "$out/Fixture.dll"; fi
"#
        }
        LanguageKind::Gradle => {
            r#"out=''
for arg in "$@"; do
  case "$arg" in -PpolyorchBuildDir=*) out="${arg#-PpolyorchBuildDir=}";; esac
done
if [ -n "$out" ]; then mkdir -p "$out/libs"; : > "$out/libs/app.jar"; fi
"#
        }
        LanguageKind::Flutter => {
            r#"out=''
while [ $# -gt 0 ]; do
  case "$1" in --output) shift; out="$1";; esac
  shift
done
if [ -n "$out" ]; then mkdir -p "$out"; : > "$out/index.html"; fi
"#
        }
        LanguageKind::Swiftpm => {
            r#"out=''
while [ $# -gt 0 ]; do
  case "$1" in --scratch-path) shift; out="$1";; esac
  shift
done
if [ -n "$out" ]; then mkdir -p "$out/release"; : > "$out/release/fixture"; fi
"#
        }
        LanguageKind::Colcon => {
            r#"out=''
while [ $# -gt 0 ]; do
  case "$1" in --install-base) shift; out="$1";; esac
  shift
done
if [ -n "$out" ]; then mkdir -p "$out/share"; : > "$out/share/fixture.txt"; fi
"#
        }
    };
    script.push_str(writer);
    script.push_str("exit 0\n");
    script
}

fn fake_adapter(
    workspace: &Path,
    kind: LanguageKind,
) -> (LanguageAdapter, std::path::PathBuf, std::path::PathBuf) {
    let trace = workspace.join("trace.log");
    let env_dump = workspace.join("env.dump");
    let fake = workspace.join(format!("fake-{}", kind.id()));
    write_executable(&fake, &fake_tool_script(kind, &trace, &env_dump, workspace));
    (
        adapter_for(kind).with_program(fake.to_string_lossy().into_owned()),
        trace,
        env_dump,
    )
}

#[test]
fn real_fixture_probe_gate_plan_and_capability_cards() {
    for kind in KINDS {
        let workspace = fixture_workspace(kind);
        let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
        let adapter = adapter_for(kind);
        let card = adapter.capability();
        assert_eq!(card.face, polyorch_adapters::Face::Adapter);
        assert!(card.readonly_probe);
        assert!(card.supports_cancel);
        assert_eq!(card.protocol_contract, polyorch_adapters::BUILTIN_CONTRACT);
        assert!(card.verbs.contains(&Verb::Build));
        assert!(card.verbs.contains(&Verb::Clean));

        let probe = adapter.probe_readonly(&ctx).expect("probe");
        assert_eq!(probe.adapter, kind.id());
        assert_eq!(probe.manifest, manifest_for(kind));
        assert!(!probe.requires_configure);
        assert!(!probe.default_members.is_empty());
        assert!(probe.native_identity.is_some());
        let identity = probe.native_identity.as_ref().unwrap();
        if kind == LanguageKind::Colcon {
            assert!(identity["native_lock"].is_null());
        } else {
            assert!(identity["native_lock"].is_string(), "{identity}");
            assert!(identity["native_lock_digest"].is_string(), "{identity}");
        }
        assert!(!workspace.path.join(".polyorch").exists());

        let graph = adapter.graph(&ctx).expect("graph");
        assert!(!graph.nodes.is_empty());
        assert_eq!(graph.nodes[0].kind, kind.id());

        let plan = adapter.plan(&ctx, Verb::Build).expect("build plan");
        assert_eq!(plan.target, kind.id());
        assert!(!plan.commands.is_empty());
        assert!(!plan.outputs.is_empty());
        let args = &plan.commands[0].args;
        match kind {
            LanguageKind::Python => {
                assert_eq!(plan.commands[0].program, "uv");
                assert!(args.contains(&"build".to_string()));
                assert!(args.contains(&"--out-dir".to_string()));
            }
            LanguageKind::Node => {
                assert_eq!(plan.commands[0].program, "pnpm");
                assert!(args.contains(&"build".to_string()));
            }
            LanguageKind::Dotnet => {
                assert_eq!(plan.commands[0].program, "dotnet");
                assert_eq!(args[0], "build");
                assert!(args.contains(&"-f".to_string()));
            }
            LanguageKind::Gradle => {
                assert!(args.iter().any(|arg| arg.contains("app:build")));
                assert!(args
                    .iter()
                    .any(|arg| arg.starts_with("-PpolyorchBuildDir=")));
            }
            LanguageKind::Flutter => {
                assert_eq!(plan.commands[0].program, "flutter");
                assert!(args.contains(&"web".to_string()));
                assert!(args.contains(&"--output".to_string()));
            }
            LanguageKind::Swiftpm => {
                assert_eq!(plan.commands[0].program, "swift");
                assert!(args.contains(&"--target".to_string()));
            }
            LanguageKind::Colcon => {
                assert_eq!(plan.commands[0].program, "colcon");
                assert!(args.contains(&"--base-paths".to_string()));
                assert!(args.contains(&"--install-base".to_string()));
            }
        }
        assert!(!workspace.path.join(".polyorch").exists());

        // Applicable verbs plan without execution; unsupported verbs fail with capability code.
        for &verb in &card.verbs {
            let verb_plan = adapter.plan(&ctx, verb).expect("verb plan");
            if verb == Verb::Clean {
                assert!(verb_plan.commands.len() <= 1);
            } else {
                assert!(!verb_plan.commands.is_empty());
            }
        }
        let unsupported = [Verb::Build, Verb::Test, Verb::Pack, Verb::Clean, Verb::Run]
            .into_iter()
            .find(|verb| !card.verbs.contains(verb));
        if let Some(verb) = unsupported {
            let error = adapter.plan(&ctx, verb).expect_err("unsupported verb");
            assert_eq!(error.code(), "POLYORCH_ADAPTER_CAPABILITY_UNAVAILABLE");
        }
    }
}

#[test]
fn language_adapters_isolate_build_outputs_and_support_run() {
    let python_ws = fixture_workspace(LanguageKind::Python);
    let python_ctx = host_env_context(&python_ws.path, "linux-x64", Mode::Default);
    let python = adapter_for(LanguageKind::Python);
    for verb in [Verb::Build, Verb::Pack, Verb::Test, Verb::Run] {
        let plan = python.plan(&python_ctx, verb).expect("python plan");
        let env = &plan.commands[0].env;
        let venv = env
            .get("UV_PROJECT_ENVIRONMENT")
            .expect("python venv isolation");
        assert!(
            venv.contains(".polyorch/build/python/linux-x64/python/venv"),
            "{verb:?}: {venv}"
        );
        assert_eq!(
            env.get("PYTHONDONTWRITEBYTECODE").map(String::as_str),
            Some("1")
        );
    }
    let test = python.plan(&python_ctx, Verb::Test).expect("python test");
    let args = &test.commands[0].args;
    assert!(args.iter().any(|arg| arg == "pytest"), "{args:?}");
    assert!(
        args.windows(2)
            .any(|pair| pair == ["-p", "no:cacheprovider"]),
        "{args:?}"
    );
    let run = python.plan(&python_ctx, Verb::Run).expect("python run");
    assert!(
        run.commands[0]
            .args
            .iter()
            .any(|arg| arg == "polyorch-python-fixture"),
        "{:?}",
        run.commands[0].args
    );
    let clean = python.plan(&python_ctx, Verb::Clean).expect("python clean");
    assert!(clean.commands.is_empty());

    for (fixture, manager, expected) in [
        (
            "node",
            None,
            vec!["--filter", "@fixture/core", "run", "start"],
        ),
        (
            "node-npm",
            Some("npm"),
            vec!["--workspace", "@fixture/core", "run", "start"],
        ),
        (
            "node-yarn",
            Some("yarn"),
            vec!["workspace", "@fixture/core", "run", "start"],
        ),
    ] {
        let ws = node_manager_workspace(fixture);
        let ctx = host_env_context(&ws.path, "linux-x64", Mode::Default);
        let adapter = node_adapter(manager);
        let run = adapter.plan(&ctx, Verb::Run).expect("node run plan");
        assert_eq!(run.commands[0].args, expected, "{fixture}");
        let clean = adapter.plan(&ctx, Verb::Clean).expect("node clean");
        assert!(clean.commands.is_empty());
    }

    let dotnet_ws = fixture_workspace(LanguageKind::Dotnet);
    let dotnet_ctx = host_env_context(&dotnet_ws.path, "linux-x64", Mode::Default);
    let dotnet = adapter_for(LanguageKind::Dotnet);
    for verb in [Verb::Build, Verb::Test, Verb::Pack] {
        let plan = dotnet.plan(&dotnet_ctx, verb).expect("dotnet plan");
        let args = &plan.commands[0].args;
        let artifacts = args
            .windows(2)
            .find(|pair| pair[0] == "--artifacts-path")
            .unwrap_or_else(|| panic!("{verb:?} missing --artifacts-path: {args:?}"));
        assert!(
            artifacts[1].contains(".polyorch/build/dotnet/linux-x64/dotnet"),
            "{verb:?}: {artifacts:?}"
        );
    }
    let dotnet_run = dotnet
        .plan(&dotnet_ctx, Verb::Run)
        .expect("dotnet run plan");
    assert_eq!(dotnet_run.commands.len(), 2, "{:?}", dotnet_run.commands);
    let build_args = &dotnet_run.commands[0].args;
    assert!(
        build_args.iter().any(|arg| arg == "--artifacts-path"),
        "{build_args:?}"
    );
    assert_eq!(
        dotnet_run.commands[1].args.first().map(String::as_str),
        Some("exec")
    );
    assert!(
        dotnet_run.commands[1]
            .args
            .last()
            .is_some_and(|arg| arg.ends_with("/out/Fixture.dll")),
        "{:?}",
        dotnet_run.commands[1].args
    );
    let dotnet_clean = dotnet.plan(&dotnet_ctx, Verb::Clean).expect("dotnet clean");
    assert!(dotnet_clean.commands.is_empty());
}

#[test]
fn frozen_and_locked_plans_use_offline_no_install_flags() {
    for kind in KINDS {
        let workspace = fixture_workspace(kind);
        let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Frozen);
        let adapter = adapter_for(kind);
        let plan = adapter.plan(&ctx, Verb::Build).expect("frozen build plan");
        let args = &plan.commands[0].args;
        assert!(
            !args.iter().any(|arg| arg == "install"),
            "{} frozen plan must not install: {args:?}",
            kind.id()
        );
        match kind {
            LanguageKind::Python => {
                assert!(args.contains(&"--frozen".to_string()), "{args:?}");
                assert!(args.contains(&"--offline".to_string()), "{args:?}");
                let test = adapter.plan(&ctx, Verb::Test).expect("frozen test plan");
                let test_args = &test.commands[0].args;
                assert!(test_args.contains(&"--frozen".to_string()), "{test_args:?}");
                assert!(
                    test_args.contains(&"--offline".to_string()),
                    "{test_args:?}"
                );
                assert!(
                    test_args.contains(&"--no-sync".to_string()),
                    "{test_args:?}"
                );
                let locked = host_env_context(&workspace.path, "linux-x64", Mode::Locked);
                let locked_test = adapter.plan(&locked, Verb::Test).expect("locked test plan");
                let locked_args = &locked_test.commands[0].args;
                assert!(
                    locked_args.contains(&"--locked".to_string()),
                    "{locked_args:?}"
                );
                assert!(
                    locked_args.contains(&"--offline".to_string()),
                    "{locked_args:?}"
                );
                assert!(
                    locked_args.contains(&"--no-sync".to_string()),
                    "{locked_args:?}"
                );
            }
            LanguageKind::Dotnet => {
                assert!(args.contains(&"--no-restore".to_string()), "{args:?}");
            }
            LanguageKind::Gradle => {
                assert!(args.contains(&"--offline".to_string()), "{args:?}");
            }
            LanguageKind::Flutter => {
                assert!(args.contains(&"--no-pub".to_string()), "{args:?}");
            }
            LanguageKind::Swiftpm => {
                assert!(
                    args.contains(&"--force-resolved-versions".to_string()),
                    "{args:?}"
                );
                assert!(args.contains(&"--skip-update".to_string()), "{args:?}");
                let run = adapter.plan(&ctx, Verb::Run).expect("frozen run plan");
                let run_args = &run.commands[0].args;
                let target_pos = run_args
                    .iter()
                    .position(|arg| arg == "fixture")
                    .expect("run target");
                let flag_pos = run_args
                    .iter()
                    .position(|arg| arg == "--force-resolved-versions")
                    .expect("resolved flag");
                assert!(
                    flag_pos < target_pos,
                    "SwiftPM flags must precede target: {run_args:?}"
                );
                assert_eq!(run_args.last().map(String::as_str), Some("fixture"));
            }
            LanguageKind::Colcon => {
                assert_eq!(args.first().map(String::as_str), Some("--log-base"));
                assert_eq!(args.get(2).map(String::as_str), Some("build"));
            }
            LanguageKind::Node => {}
        }
        // Native lockfile presence is enforced in locked/frozen modes.
        if !kind.lock_names_for_test().is_empty() {
            let locked = adapter.plan(&ctx, Verb::Test).expect("frozen test plan");
            assert!(!locked.commands.is_empty());
        }
    }
}

trait LockNamesForTest {
    fn lock_names_for_test(self) -> &'static [&'static str];
}

impl LockNamesForTest for LanguageKind {
    fn lock_names_for_test(self) -> &'static [&'static str] {
        match self {
            LanguageKind::Python => &["uv.lock"],
            LanguageKind::Node => &["pnpm-lock.yaml"],
            LanguageKind::Dotnet => &["packages.lock.json"],
            LanguageKind::Gradle => &["gradle.lockfile"],
            LanguageKind::Flutter => &["pubspec.lock"],
            LanguageKind::Swiftpm => &["Package.resolved"],
            LanguageKind::Colcon => &[],
        }
    }
}

#[test]
fn native_lock_identity_and_selectors_are_rejected() {
    for kind in KINDS {
        let workspace = fixture_workspace(kind);
        let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
        let adapter = adapter_for(kind);
        let manifest = manifest_for(kind);
        let lock_paths = match kind {
            LanguageKind::Python => vec!["python/uv.lock".to_string()],
            LanguageKind::Node => vec!["node/pnpm-lock.yaml".to_string()],
            LanguageKind::Dotnet => vec!["dotnet/packages.lock.json".to_string()],
            LanguageKind::Gradle => vec!["gradle/gradle.lockfile".to_string()],
            LanguageKind::Flutter => vec!["flutter/pubspec.lock".to_string()],
            LanguageKind::Swiftpm => vec!["swiftpm/Package.resolved".to_string()],
            LanguageKind::Colcon => Vec::new(),
        };
        if kind != LanguageKind::Colcon {
            let lock = &lock_paths[0];
            if kind == LanguageKind::Node {
                fs::write(
                    workspace.path.join(lock),
                    "lockfileVersion: '9.0'\nimporters:\n  .: {}\n  packages/other: {}\n",
                )
                .unwrap();
                let error = adapter
                    .probe_readonly(&ctx)
                    .expect_err("wrong workspace lock");
                assert_eq!(error.code(), "POLYORCH_ADAPTER_NATIVE_LOCK_INVALID");
            }
            fs::write(workspace.path.join(lock), "{}\n").unwrap();
            let error = adapter.probe_readonly(&ctx).expect_err("bad lock");
            assert_eq!(
                error.code(),
                "POLYORCH_ADAPTER_NATIVE_LOCK_INVALID",
                "{}",
                kind.id()
            );
            fs::remove_file(workspace.path.join(lock)).unwrap();
            let frozen = host_env_context(&workspace.path, "linux-x64", Mode::Frozen);
            let error = adapter.probe_readonly(&frozen).expect_err("missing lock");
            assert_eq!(
                error.code(),
                "POLYORCH_ADAPTER_NATIVE_LOCK_INVALID",
                "{}",
                kind.id()
            );
        }

        let missing = LanguageAdapter::new(
            kind,
            "missing",
            "missing-manifest",
            LanguageSelector::default(),
        )
        .unwrap();
        let error = missing.probe_readonly(&ctx).expect_err("missing manifest");
        assert_eq!(error.code(), "POLYORCH_ADAPTER_NATIVE_PROBE_FAILED");

        let bad_selector = match kind {
            LanguageKind::Python => LanguageSelector {
                package: Some("other".into()),
                ..LanguageSelector::default()
            },
            LanguageKind::Node => LanguageSelector {
                package: Some("missing-pkg".into()),
                ..LanguageSelector::default()
            },
            LanguageKind::Dotnet => LanguageSelector {
                native_target: Some("net6.0".into()),
                ..LanguageSelector::default()
            },
            LanguageKind::Gradle => LanguageSelector {
                package: Some("missing-module".into()),
                ..LanguageSelector::default()
            },
            LanguageKind::Flutter => LanguageSelector {
                package: Some("other".into()),
                ..LanguageSelector::default()
            },
            LanguageKind::Swiftpm => LanguageSelector {
                native_target: Some("missing-target".into()),
                ..LanguageSelector::default()
            },
            LanguageKind::Colcon => LanguageSelector {
                package: Some("other_pkg".into()),
                ..LanguageSelector::default()
            },
        };
        let bad = LanguageAdapter::new(kind, "bad", manifest, bad_selector).unwrap();
        let error = bad.probe_readonly(&ctx).expect_err("bad selector");
        assert_eq!(error.code(), "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID");
    }

    let err = LanguageAdapter::python(
        "py",
        "python/pyproject.toml",
        LanguageSelector {
            profile: Some("release".into()),
            ..LanguageSelector::default()
        },
    )
    .expect_err("unsupported selector");
    assert_eq!(err.code(), "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID");
    let err = LanguageAdapter::node(
        "node",
        "node/package.json",
        LanguageSelector {
            native_target: Some("--workspace".into()),
            ..LanguageSelector::default()
        },
    )
    .expect_err("raw flag selector");
    assert_eq!(err.code(), "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID");
}

#[test]
fn native_run_artifacts_clean_env_redaction_and_failure() {
    for kind in KINDS {
        let workspace = fixture_workspace(kind);
        let (adapter, trace, env_dump) = fake_adapter(&workspace.path, kind);
        let mut ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
        ctx = ctx.with_secret("TOKEN", "supersecret");
        let verb = if kind == LanguageKind::Node {
            Verb::Pack
        } else {
            Verb::Build
        };
        let outcome = adapter.run(&ctx, verb).expect("run");
        assert!(
            outcome.success,
            "{} build failed: {}",
            kind.id(),
            outcome.logs
        );
        assert_eq!(outcome.exit_code, Some(0));
        assert!(!outcome.artifacts.is_empty(), "{} artifacts", kind.id());
        for artifact in &outcome.artifacts {
            assert!(!artifact.locator.path.starts_with('/'));
            assert!(workspace.path.join(&artifact.locator.path).exists());
        }
        let cached = adapter.artifacts(&ctx).expect("cached artifacts");
        assert_eq!(cached, outcome.artifacts);
        assert!(!outcome.logs.contains("supersecret"), "{}", outcome.logs);
        assert!(
            outcome.logs.contains("<redacted:TOKEN>"),
            "{}",
            outcome.logs
        );
        assert_eq!(fs::read_to_string(&env_dump).unwrap(), "");
        let trace_text = fs::read_to_string(&trace).unwrap();
        assert!(!trace_text.contains("AWS_SECRET_ACCESS_KEY"));

        // Failure path preserves exit code and stable diagnostic.
        fs::write(workspace.path.join("fail"), "1").unwrap();
        let failed = adapter.run(&ctx, verb).expect("failed outcome");
        assert!(!failed.success);
        assert_eq!(failed.exit_code, Some(3));
        assert!(failed
            .diagnostics
            .iter()
            .any(|diag| diag.code == "POLYORCH_ADAPTER_NATIVE_RUN_FAILED"));

        // Every capability-card verb executes through the native command path.
        fs::remove_file(workspace.path.join("fail")).unwrap();
        for verb in adapter.capability().verbs {
            if verb == Verb::Clean {
                continue;
            }
            let outcome = adapter.run(&ctx, verb).expect("verb run");
            assert!(outcome.success, "{} {} failed", kind.id(), verb_name(verb));
        }

        // Clean clears cached artifacts and owns only the adapter build directory.
        let clean = adapter.run(&ctx, Verb::Clean).expect("clean");
        assert!(clean.success, "{} clean failed", kind.id());
        assert!(adapter.artifacts(&ctx).unwrap().is_empty());
    }
}

#[test]
fn cancel_and_timeout_terminate_process_tree() {
    for kind in KINDS {
        let workspace = fixture_workspace(kind);
        let (adapter, _trace, _env_dump) = fake_adapter(&workspace.path, kind);
        fs::write(workspace.path.join("hang"), "1").unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default)
            .with_cancel(Arc::clone(&cancel));
        let cancel_thread = {
            let cancel = Arc::clone(&cancel);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(80));
                cancel.store(true, Ordering::SeqCst);
            })
        };
        let started = Instant::now();
        let error = adapter.run(&ctx, Verb::Build).expect_err("cancelled");
        cancel_thread.join().unwrap();
        assert_eq!(error.code(), "POLYORCH_TASK_CANCELLED", "{}", kind.id());
        assert!(
            started.elapsed() < Duration::from_secs(4),
            "{} slow cancel",
            kind.id()
        );
        if let Ok(pid) = fs::read_to_string(workspace.path.join("child.pid")) {
            let pid: u32 = pid.trim().parse().unwrap_or(0);
            if pid > 0 {
                std::thread::sleep(Duration::from_millis(100));
                assert!(
                    !Path::new(&format!("/proc/{pid}")).exists(),
                    "child {pid} survived"
                );
            }
        }
    }

    let workspace = fixture_workspace(LanguageKind::Python);
    let (adapter, _trace, _env_dump) = fake_adapter(&workspace.path, LanguageKind::Python);
    fs::write(workspace.path.join("hang"), "1").unwrap();
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default)
        .with_timeout(Duration::from_millis(80));
    let error = adapter.run(&ctx, Verb::Build).expect_err("timed out");
    assert_eq!(error.code(), "POLYORCH_TASK_TIMEOUT");
}

#[test]
fn probe_configure_is_readonly_alias_for_language_adapters() {
    let workspace = fixture_workspace(LanguageKind::Python);
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    let adapter = adapter_for(LanguageKind::Python);
    let configured = adapter.probe_configure(&ctx).expect("probe configure");
    assert!(!configured.requires_configure);
    assert!(!workspace.path.join(".polyorch").exists());
}

fn node_fixture_dir(name: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/languages")
        .join(name)
}

fn node_manager_workspace(fixture: &str) -> TempDir {
    let workspace = TempDir::new(&format!("node-mgr-{fixture}"));
    copy_dir(&node_fixture_dir(fixture), &workspace.path.join("node"));
    workspace
}

fn node_adapter(manager: Option<&str>) -> LanguageAdapter {
    LanguageAdapter::node(
        "node",
        "node/package.json",
        LanguageSelector {
            package: Some("@fixture/core".into()),
            package_manager: manager.map(str::to_string),
            ..LanguageSelector::default()
        },
    )
    .expect("node adapter")
}

#[test]
fn node_package_manager_selector_locks_and_commands() {
    let cases = [
        (
            "node",
            None,
            "pnpm",
            "node/pnpm-lock.yaml",
            vec!["--filter", "@fixture/core", "run", "build"],
            vec!["--filter", "@fixture/core", "test"],
        ),
        (
            "node-npm",
            Some("npm"),
            "npm",
            "node/package-lock.json",
            vec!["--workspace", "@fixture/core", "run", "build"],
            vec!["--workspace", "@fixture/core", "run", "test"],
        ),
        (
            "node-yarn",
            Some("yarn"),
            "yarn",
            "node/yarn.lock",
            vec!["workspace", "@fixture/core", "run", "build"],
            vec!["workspace", "@fixture/core", "run", "test"],
        ),
    ];
    for (fixture, manager, program, lock_rel, build_args, test_args) in cases {
        let workspace = node_manager_workspace(fixture);
        let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
        let adapter = node_adapter(manager);
        let probe = adapter.probe_readonly(&ctx).expect("probe");
        assert_eq!(
            probe.native_identity.as_ref().unwrap()["selector"]["package_manager"],
            serde_json::json!(manager)
        );
        assert_eq!(
            probe.native_identity.as_ref().unwrap()["native_lock"],
            serde_json::json!(lock_rel)
        );
        assert!(probe.native_identity.as_ref().unwrap()["members"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m == "@fixture/core"));

        let build = adapter.plan(&ctx, Verb::Build).expect("build plan");
        assert_eq!(build.commands[0].program, program);
        assert_eq!(build.commands[0].args, build_args, "{fixture} build");
        let test = adapter.plan(&ctx, Verb::Test).expect("test plan");
        assert_eq!(test.commands[0].args, test_args, "{fixture} test");
        let pack = adapter.plan(&ctx, Verb::Pack).expect("pack plan");
        let args = &pack.commands[0].args;
        if program == "pnpm" {
            assert_eq!(&args[0..3], &["--filter", "@fixture/core", "pack"]);
            assert_eq!(args[3], "--pack-destination");
        } else if program == "npm" {
            assert_eq!(&args[0..3], &["--workspace", "@fixture/core", "pack"]);
            assert_eq!(args[3], "--pack-destination");
        } else {
            assert_eq!(&args[0..3], &["workspace", "@fixture/core", "pack"]);
            assert_eq!(args[3], "--filename", "{args:?}");
            let out = args.last().unwrap();
            assert!(out.ends_with("/fixture-core.tgz"), "{out}");
        }
        let clean = adapter.plan(&ctx, Verb::Clean).expect("clean plan");
        assert!(clean.commands.is_empty());
    }
}

#[test]
fn node_yarn_berry_pack_uses_out_and_lock_format_is_per_content() {
    let workspace = node_manager_workspace("node-yarn");
    fs::write(
        workspace.path.join("node/yarn.lock"),
        "__metadata:\n  version: 8\n  cacheKey: 10c0\n\n\"@fixture/core@workspace:packages/*\":\n  version: 0.1.0\n  resolution: \"@fixture/core@workspace:packages/*\"\n",
    )
    .unwrap();
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    let adapter = node_adapter(Some("yarn"));
    let probe = adapter.probe_readonly(&ctx).expect("berry probe");
    assert_eq!(
        probe.native_identity.as_ref().unwrap()["native_lock"],
        "node/yarn.lock"
    );
    let pack = adapter.plan(&ctx, Verb::Pack).expect("berry pack");
    let args = &pack.commands[0].args;
    assert_eq!(&args[0..3], &["workspace", "@fixture/core", "pack"]);
    assert_eq!(args[3], "--out", "{args:?}");
    assert!(args[4].ends_with("/fixture-core.tgz"), "{:?}", args[4]);
}

#[test]
fn node_package_manager_rejects_bad_and_mismatched_locks_without_autodetect() {
    // Foreign pnpm workspace/lock files are ignored by npm and pnpm workspace parsing.
    let workspace = node_manager_workspace("node-npm");
    fs::write(
        workspace.path.join("node/pnpm-workspace.yaml"),
        "packages:\n  - 'ignored-pkg'\n",
    )
    .unwrap();
    fs::create_dir_all(workspace.path.join("node/ignored-pkg")).unwrap();
    fs::write(
        workspace.path.join("node/ignored-pkg/package.json"),
        "{\"name\":\"ignored\",\"version\":\"0.1.0\"}\n",
    )
    .unwrap();
    fs::write(
        workspace.path.join("node/pnpm-lock.yaml"),
        "lockfileVersion: '9.0'\nimporters:\n  .: {}\n",
    )
    .unwrap();
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    let adapter = node_adapter(Some("npm"));
    let probe = adapter.probe_readonly(&ctx).expect("npm probe");
    let identity = probe.native_identity.unwrap();
    assert_eq!(identity["native_lock"], "node/package-lock.json");
    assert!(!identity["members"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m == "ignored"));

    // Removing the selected lock while a foreign lock remains is not auto-detected.
    fs::remove_file(workspace.path.join("node/package-lock.json")).unwrap();
    let probe = adapter.probe_readonly(&ctx).expect("npm without lock");
    assert!(probe.native_identity.unwrap()["native_lock"].is_null());
    let frozen_ctx = host_env_context(&workspace.path, "linux-x64", Mode::Frozen);
    assert_eq!(
        adapter
            .probe_readonly(&frozen_ctx)
            .expect_err("npm missing lock under frozen")
            .code(),
        "POLYORCH_ADAPTER_NATIVE_LOCK_INVALID"
    );

    // Malformed/mismatched npm lock formats.
    let workspace = node_manager_workspace("node-npm");
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    for bad in [
        "{}",
        "{\"lockfileVersion\":0,\"packages\":{\"\":{}}}",
        "{\"lockfileVersion\":3,\"packages\":{\"node_modules/x\":{}}}",
        "{\"lockfileVersion\":3,\"packages\":{\"\":{}}}",
    ] {
        fs::write(workspace.path.join("node/package-lock.json"), bad).unwrap();
        assert_eq!(
            adapter
                .probe_readonly(&ctx)
                .expect_err("bad npm lock")
                .code(),
            "POLYORCH_ADAPTER_NATIVE_LOCK_INVALID",
            "{bad}"
        );
    }

    // Malformed/mismatched yarn locks.
    let workspace = node_manager_workspace("node-yarn");
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    let yarn_adapter = node_adapter(Some("yarn"));
    for bad in [
        "# yarn lockfile v1\n",
        "__metadata:\n  version: 8\n",
        "not a lockfile\n",
    ] {
        fs::write(workspace.path.join("node/yarn.lock"), bad).unwrap();
        assert_eq!(
            yarn_adapter
                .probe_readonly(&ctx)
                .expect_err("bad yarn lock")
                .code(),
            "POLYORCH_ADAPTER_NATIVE_LOCK_INVALID",
            "{bad}"
        );
    }

    // Invalid selector values are rejected explicitly.
    assert_eq!(
        LanguageAdapter::node(
            "node",
            "node/package.json",
            LanguageSelector {
                package_manager: Some("bun".into()),
                ..LanguageSelector::default()
            }
        )
        .expect_err("bad manager")
        .code(),
        "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID"
    );
    assert_eq!(
        LanguageAdapter::python(
            "py",
            "python/pyproject.toml",
            LanguageSelector {
                package_manager: Some("npm".into()),
                ..LanguageSelector::default()
            }
        )
        .expect_err("non-node package_manager")
        .code(),
        "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID"
    );
}

#[test]
fn node_root_package_commands_and_npm_shrinkwrap_precedence() {
    for (fixture, manager, program) in [
        ("node", None, "pnpm"),
        ("node-npm", Some("npm"), "npm"),
        ("node-yarn", Some("yarn"), "yarn"),
    ] {
        let workspace = node_manager_workspace(fixture);
        let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
        let adapter = LanguageAdapter::node(
            "node",
            "node/package.json",
            LanguageSelector {
                package_manager: manager.map(str::to_string),
                ..LanguageSelector::default()
            },
        )
        .unwrap();
        let build = adapter.plan(&ctx, Verb::Build).expect("root build plan");
        assert_eq!(build.commands[0].program, program);
        assert_eq!(build.commands[0].args, vec!["run", "build"], "{fixture}");
        let pack = adapter.plan(&ctx, Verb::Pack).expect("root pack plan");
        let args = &pack.commands[0].args;
        match program {
            "yarn" => {
                assert_eq!(args[0], "pack");
                assert_eq!(args[1], "--filename");
                assert!(
                    args[2].ends_with("/polyorch-node-yarn-fixture.tgz"),
                    "{args:?}"
                );
            }
            _ => {
                assert_eq!(args[0], "pack");
                assert_eq!(args[1], "--pack-destination");
            }
        }
    }

    // npm-shrinkwrap.json wins over package-lock.json in the same directory, and
    // a sibling shrinkwrap must not be shadowed by a root package-lock.json.
    let workspace = node_manager_workspace("node-npm");
    fs::rename(
        workspace.path.join("node/package-lock.json"),
        workspace.path.join("node/npm-shrinkwrap.json"),
    )
    .unwrap();
    fs::write(workspace.path.join("node/package-lock.json"), "{}\n").unwrap();
    fs::write(
        workspace.path.join("package-lock.json"),
        "{\"lockfileVersion\":3,\"packages\":{\"\":{},\"packages/core\":{}}}\n",
    )
    .unwrap();
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    let adapter = node_adapter(Some("npm"));
    let probe = adapter.probe_readonly(&ctx).expect("shrinkwrap probe");
    assert_eq!(
        probe.native_identity.unwrap()["native_lock"],
        "node/npm-shrinkwrap.json"
    );

    // Malformed yarn locks (indented-only fields, garbage, Berry mismatched member).
    // Classic v1 does not list local workspace packages, so an entries-only lock is valid.
    let workspace = node_manager_workspace("node-yarn");
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    let yarn = node_adapter(Some("yarn"));
    fs::write(
        workspace.path.join("node/yarn.lock"),
        "# yarn lockfile v1\n\n\"other@^1.0.0\":\n  version \"1.0.0\"\n",
    )
    .unwrap();
    yarn.probe_readonly(&ctx)
        .expect("classic lock without workspace entry");
    for bad in [
        "# yarn lockfile v1\n  version \"1.0.0\"\n",
        "# yarn lockfile v1\nnot a lockfile\n",
        "__metadata:\n  version: 8\n\n\"other@^1.0.0\":\n  version: 1.0.0\n",
    ] {
        fs::write(workspace.path.join("node/yarn.lock"), bad).unwrap();
        assert_eq!(
            yarn.probe_readonly(&ctx).expect_err("bad yarn lock").code(),
            "POLYORCH_ADAPTER_NATIVE_LOCK_INVALID",
            "{bad}"
        );
    }
}

#[test]
fn nested_node_manifest_falls_back_to_workspace_root_lock() {
    let workspace = fixture_workspace(LanguageKind::Node);
    let nested = LanguageAdapter::new(
        LanguageKind::Node,
        "nested_node",
        "node/packages/core/package.json",
        LanguageSelector {
            package: Some("@fixture/core".into()),
            ..LanguageSelector::default()
        },
    )
    .expect("nested node adapter");
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Locked);
    let probe = nested.probe_readonly(&ctx).expect("nested probe");
    assert_eq!(
        probe
            .native_identity
            .as_ref()
            .and_then(|identity| identity["native_lock"].as_str()),
        Some("node/pnpm-lock.yaml"),
        "{probe:?}"
    );
    let plan = nested.plan(&ctx, Verb::Build).expect("nested plan");
    assert_eq!(plan.commands[0].cwd, "node/packages/core");

    fs::write(
        workspace.path.join("node/pnpm-lock.yaml"),
        "lockfileVersion: '9.0'\nimporters:\n  .: {}\n  packages/core: {}\n  packages/other: {}\n",
    )
    .unwrap();
    let error = nested
        .probe_readonly(&ctx)
        .expect_err("unknown root lock importer must fail");
    assert_eq!(error.code(), "POLYORCH_ADAPTER_NATIVE_LOCK_INVALID");
}

#[test]
fn language_clean_rejects_symlinked_build_parent() {
    let workspace = fixture_workspace(LanguageKind::Python);
    let outside = TempDir::new("lang-clean-outside");
    let owned = outside.path.join("python/linux-x64/python");
    fs::create_dir_all(&owned).unwrap();
    fs::write(owned.join("keep.txt"), b"keep").unwrap();
    fs::create_dir_all(workspace.path.join(".polyorch")).unwrap();
    std::os::unix::fs::symlink(&outside.path, workspace.path.join(".polyorch/build")).unwrap();
    let adapter = adapter_for(LanguageKind::Python);
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    let err = adapter.run(&ctx, Verb::Clean).unwrap_err();
    let message = err.diagnostic.message.clone();
    assert!(
        message.contains("symlink") || message.contains("unsafe"),
        "unexpected clean error: {message}"
    );
    assert_eq!(fs::read(owned.join("keep.txt")).unwrap(), b"keep");
}

#[test]
fn language_pack_destination_must_be_relocatable_and_empty() {
    for kind in [
        LanguageKind::Python,
        LanguageKind::Node,
        LanguageKind::Dotnet,
    ] {
        let workspace = fixture_workspace(kind);
        let adapter = adapter_for(kind);
        let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
        fs::create_dir_all(workspace.path.join("existing-pack")).unwrap();
        fs::write(workspace.path.join("existing-pack/keep.txt"), b"keep").unwrap();
        let mut bad_ctx = ctx.clone();
        bad_ctx.action_out_dir = Some("existing-pack".into());
        let err = adapter.plan(&bad_ctx, Verb::Pack).unwrap_err();
        assert_eq!(
            err.code(),
            "POLYORCH_ADAPTER_PACK_DEST_NONEMPTY",
            "{}",
            kind.id()
        );
        assert_eq!(
            fs::read(workspace.path.join("existing-pack/keep.txt")).unwrap(),
            b"keep"
        );
        let outside = TempDir::new(&format!("lang-pack-outside-{}", kind.id()));
        std::os::unix::fs::symlink(&outside.path, workspace.path.join("linked")).unwrap();
        let mut symlink_ctx = ctx.clone();
        symlink_ctx.action_out_dir = Some("linked/pack".into());
        let err = adapter.plan(&symlink_ctx, Verb::Pack).unwrap_err();
        assert_eq!(
            err.code(),
            "POLYORCH_ADAPTER_PACK_DEST_NONEMPTY",
            "{}",
            kind.id()
        );
        assert!(!outside.path.join("pack").exists());
    }
}
