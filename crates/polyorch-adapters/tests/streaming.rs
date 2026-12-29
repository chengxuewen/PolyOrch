//! F2 adapter streaming contract: explicit `run_streaming` overrides forward
//! raw byte chunks while legacy adapters keep default delegation to `run`.

mod common;

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use common::{copy_dir, host_env_context, write_executable, TempDir};
use polyorch_adapters::{
    AdapterArtifact, AdapterError, AdapterGraph, AdapterPlan, BuildAdapter, CapabilityCard,
    CargoAdapter, CargoSelector, CmakeAdapter, CmakeSelector, LanguageAdapter, LanguageKind,
    LanguageSelector, Mode, ProbeReport, ProcessAdapter, RunContext, RunOutcome, Verb,
};
use polyorch_core::scheduler::Stream;
use serde_json::json;

struct LegacyAdapter {
    ran: Arc<AtomicUsize>,
}

impl BuildAdapter for LegacyAdapter {
    fn adapter(&self) -> &str {
        "legacy"
    }
    fn target(&self) -> &str {
        "legacy"
    }
    fn capability(&self) -> CapabilityCard {
        CapabilityCard {
            face: polyorch_adapters::Face::Adapter,
            verbs: vec![Verb::Build],
            readonly_probe: true,
            probe_requires_configure: false,
            supports_job_hint: false,
            supports_cancel: false,
            supports_events: false,
            contribution_kinds: Vec::new(),
            declares_outputs: false,
            network_required: false,
            protocol_contract: polyorch_adapters::BUILTIN_CONTRACT.into(),
            owns_dependencies: false,
            prerequisites: Default::default(),
        }
    }
    fn probe_readonly(&self, _ctx: &RunContext) -> Result<ProbeReport, AdapterError> {
        Err(AdapterError::new("NOT_IMPLEMENTED", "probe"))
    }
    fn probe_configure(&self, _ctx: &RunContext) -> Result<ProbeReport, AdapterError> {
        self.probe_readonly(_ctx)
    }
    fn graph(&self, _ctx: &RunContext) -> Result<AdapterGraph, AdapterError> {
        Ok(AdapterGraph {
            target: "legacy".into(),
            nodes: Vec::new(),
            artifacts: Vec::new(),
            requires_configure: false,
        })
    }
    fn plan(&self, _ctx: &RunContext, verb: Verb) -> Result<AdapterPlan, AdapterError> {
        Ok(AdapterPlan {
            target: "legacy".into(),
            verb,
            commands: Vec::new(),
            default_members: Vec::new(),
            notes: Vec::new(),
            outputs: Vec::new(),
            requires_configure: false,
            diagnostics: Vec::new(),
        })
    }
    fn run(&self, _ctx: &RunContext, verb: Verb) -> Result<RunOutcome, AdapterError> {
        self.ran.fetch_add(1, Ordering::SeqCst);
        Ok(RunOutcome {
            target: "legacy".into(),
            verb,
            success: true,
            exit_code: Some(0),
            stdout: "legacy-run\n".into(),
            stderr: String::new(),
            logs: "legacy-run".into(),
            diagnostics: Vec::new(),
            compiler_diagnostics: Vec::new(),
            artifacts: Vec::new(),
            outputs: Vec::new(),
        })
    }
    fn artifacts(&self, _ctx: &RunContext) -> Result<Vec<AdapterArtifact>, AdapterError> {
        Ok(Vec::new())
    }
}

fn collect_streams(
    adapter: &dyn BuildAdapter,
    ctx: &RunContext,
    verb: Verb,
) -> (RunOutcome, String, String, Vec<Vec<u8>>) {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut chunks = Vec::new();
    let outcome = adapter
        .run_streaming(ctx, verb, &mut |stream, chunk| {
            chunks.push(chunk.to_vec());
            match stream {
                Stream::Stdout => stdout.extend_from_slice(chunk),
                Stream::Stderr => stderr.extend_from_slice(chunk),
            }
        })
        .expect("run_streaming");
    (
        outcome,
        String::from_utf8_lossy(&stdout).into_owned(),
        String::from_utf8_lossy(&stderr).into_owned(),
        chunks,
    )
}

fn process_manifest(script: &str) -> String {
    format!(
        "[build]\ncommand = [\"/bin/sh\", \"-c\", {}]\noutputs = []\n",
        serde_json::to_string(script).unwrap()
    )
}

fn process_workspace(tag: &str, script: &str) -> TempDir {
    let workspace = TempDir::new(tag);
    fs::write(
        workspace.path.join("process.toml"),
        process_manifest(script),
    )
    .unwrap();
    workspace
}

#[test]
fn adapter_run_streaming_overrides_and_default_fallback_contract() {
    let workspace = TempDir::new("legacy-stream");
    let ctx = host_env_context(&workspace.path, "linux-x64", Mode::Default);
    let ran = Arc::new(AtomicUsize::new(0));
    let legacy = LegacyAdapter {
        ran: Arc::clone(&ran),
    };
    let mut chunks = 0usize;
    let outcome = legacy
        .run_streaming(&ctx, Verb::Build, &mut |_, _| chunks += 1)
        .expect("legacy streaming");
    assert_eq!(ran.load(Ordering::SeqCst), 1);
    assert_eq!(chunks, 0, "default implementation must not invent chunks");
    assert_eq!(outcome.stdout, "legacy-run\n");

    // Real command adapters override streaming and emit raw chunks.
    let ws = process_workspace("process-override", "printf 'process-stream\\n'");
    let adapter = ProcessAdapter::new("tool", "process.toml").unwrap();
    let (outcome, stdout, _stderr, chunks) =
        collect_streams(&adapter, &ctx_for(&ws.path), Verb::Build);
    assert!(outcome.success);
    assert_eq!(stdout, "process-stream\n");
    assert!(!chunks.is_empty());
}

fn ctx_for(workspace: &Path) -> RunContext {
    let mut ctx = host_env_context(workspace, "linux-x64", Mode::Default);
    if let Ok(path) = std::env::var("PATH") {
        ctx.env.insert("PATH".into(), path);
    }
    ctx
}

#[test]
fn adapter_run_streaming_forwards_raw_chunks_without_line_framing() {
    let ws = process_workspace(
        "raw-chunks",
        "printf 'partial'; /bin/sleep 0.2; printf '-rest\\nsecond\\n'",
    );
    fs::write(
        ws.path.join("process.toml"),
        process_manifest("printf 'partial'; /bin/sleep 0.2; printf -- '-rest\\nsecond\\n'"),
    )
    .unwrap();
    let adapter = ProcessAdapter::new("tool", "process.toml").unwrap();
    let mut stdout_chunks: Vec<Vec<u8>> = Vec::new();
    let outcome = adapter
        .run_streaming(&ctx_for(&ws.path), Verb::Build, &mut |stream, chunk| {
            if stream == Stream::Stdout {
                stdout_chunks.push(chunk.to_vec());
            }
        })
        .expect("run_streaming");
    assert!(outcome.success, "{}", outcome.logs);
    let joined: Vec<u8> = stdout_chunks.iter().flatten().copied().collect();
    assert_eq!(String::from_utf8(joined).unwrap(), "partial-rest\nsecond\n");
    assert!(
        stdout_chunks.iter().any(|chunk| !chunk.ends_with(b"\n")),
        "adapter must forward raw partial chunks without line framing: {stdout_chunks:?}"
    );
    assert_eq!(outcome.stdout, "partial-rest\nsecond\n");
}

#[test]
fn process_adapter_streams_live_stdout_stderr() {
    let ws = process_workspace(
        "process-live",
        "printf 'out-live\\n'; printf 'err-live\\n' >&2; printf 'out-live-2\\n'",
    );
    fs::write(
        ws.path.join("process.toml"),
        process_manifest("printf 'out-live\\n'; printf 'err-live\\n' >&2; printf 'out-live-2\\n'"),
    )
    .unwrap();
    let adapter = ProcessAdapter::new("tool", "process.toml").unwrap();
    let ctx = ctx_for(&ws.path);
    let (outcome, stdout, stderr, chunks) = collect_streams(&adapter, &ctx, Verb::Build);
    assert!(outcome.success, "{}", outcome.logs);
    assert_eq!(stdout, "out-live\nout-live-2\n");
    assert_eq!(stderr, "err-live\n");
    assert_eq!(stdout, outcome.stdout);
    assert_eq!(stderr, outcome.stderr);
    assert!(!chunks.is_empty());
    let plain = adapter.run(&ctx, Verb::Build).expect("run");
    assert_eq!(plain.stdout, outcome.stdout);
    assert_eq!(plain.stderr, outcome.stderr);
    assert_eq!(plain.exit_code, outcome.exit_code);
}

#[test]
fn cargo_adapter_streams_live_without_changing_outcome() {
    let workspace = TempDir::new("cargo-stream");
    fs::write(
        workspace.path.join("Cargo.toml"),
        "[package]\nname = \"stream\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    let fake = TempDir::new("cargo-stream-bin");
    let fake_cargo = fake.path.join("fake-cargo");
    let metadata = json!({
        "packages": [{
            "id": "stream-id",
            "name": "stream",
            "version": "0.1.0",
            "manifest_path": workspace.path.join("Cargo.toml").to_string_lossy(),
            "features": {},
            "targets": [{"name": "stream"}]
        }],
        "workspace_members": ["stream-id"],
        "workspace_default_members": ["stream-id"],
        "workspace_root": workspace.path.to_string_lossy(),
    });
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = \"metadata\" ]; then\ncat <<'JSON'\n{}\nJSON\nexit 0\nfi\nprintf '{{\"reason\":\"build-finished\",\"success\":true}}\\n'\nprintf 'cargo-stream-stderr\\n' >&2\n",
        serde_json::to_string(&metadata).unwrap()
    );
    write_executable(&fake_cargo, &script);
    let adapter = CargoAdapter::new("stream", "Cargo.toml", CargoSelector::default())
        .unwrap()
        .with_program(fake_cargo.to_string_lossy().into_owned());
    let ctx = ctx_for(&workspace.path);
    let (streamed, stdout, stderr, chunks) = collect_streams(&adapter, &ctx, Verb::Build);
    assert!(streamed.success, "{}", streamed.logs);
    assert!(stdout.contains("build-finished"), "{stdout}");
    assert_eq!(stderr, "cargo-stream-stderr\n");
    assert!(!chunks.is_empty());
    let plain = adapter.run(&ctx, Verb::Build).expect("run");
    assert_eq!(plain.success, streamed.success);
    assert_eq!(plain.stdout, streamed.stdout);
    assert_eq!(plain.stderr, streamed.stderr);
    assert_eq!(plain.exit_code, streamed.exit_code);
}

#[test]
fn cmake_adapter_streams_live_without_changing_outcome() {
    let workspace = TempDir::new("cmake-stream");
    fs::create_dir_all(workspace.path.join("native")).unwrap();
    fs::write(
        workspace.path.join("native/CMakeLists.txt"),
        "cmake_minimum_required(VERSION 3.16)\nproject(stream C)\n",
    )
    .unwrap();
    fs::write(
        workspace.path.join("native/CMakePresets.json"),
        r#"{"version": 3, "configurePresets": [{"name": "release"}]}"#,
    )
    .unwrap();
    let fake = TempDir::new("cmake-stream-bin");
    let fake_cmake = fake.path.join("fake-cmake");
    write_executable(
        &fake_cmake,
        "#!/bin/sh\nprintf 'fake-cmake streamed configure\\n'\nprintf 'fake-cmake streamed stderr\\n' >&2\nexit 0\n",
    );
    let adapter = CmakeAdapter::new(
        "stream",
        "native/CMakePresets.json",
        CmakeSelector {
            preset: "release".into(),
            native_target: None,
        },
    )
    .unwrap()
    .with_programs(
        fake_cmake.to_string_lossy().into_owned(),
        fake_cmake.to_string_lossy().into_owned(),
    );
    let ctx = ctx_for(&workspace.path);
    let (streamed, stdout, stderr, chunks) = collect_streams(&adapter, &ctx, Verb::Configure);
    assert!(streamed.success, "{}", streamed.logs);
    assert!(stdout.contains("fake-cmake streamed configure"), "{stdout}");
    assert!(stderr.contains("fake-cmake streamed stderr"), "{stderr}");
    assert!(!chunks.is_empty());
}

#[test]
fn language_adapter_streams_live_for_python_node_dotnet() {
    let repo =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/languages");
    for kind in [
        LanguageKind::Python,
        LanguageKind::Node,
        LanguageKind::Dotnet,
    ] {
        let workspace = TempDir::new(&format!("lang-stream-{}", kind.id()));
        let fixture = repo.join(kind.id());
        copy_dir(&fixture, &workspace.path.join(kind.id()));
        let fake = TempDir::new(&format!("lang-stream-bin-{}", kind.id()));
        let tool = fake.path.join("fake-tool");
        write_executable(
            &tool,
            &format!(
                "#!/bin/sh\nprintf 'fake-tool {} streamed\\n'\nprintf 'fake-tool stderr\\n' >&2\nexit 0\n",
                kind.id()
            ),
        );
        let (manifest, selector) = match kind {
            LanguageKind::Python => ("python/pyproject.toml", LanguageSelector::default()),
            LanguageKind::Node => (
                "node/package.json",
                LanguageSelector {
                    package: Some("@fixture/core".into()),
                    ..LanguageSelector::default()
                },
            ),
            LanguageKind::Dotnet => (
                "dotnet/Fixture.csproj",
                LanguageSelector {
                    profile: Some("Release".into()),
                    native_target: Some("net8.0".into()),
                    ..LanguageSelector::default()
                },
            ),
            _ => unreachable!(),
        };
        let adapter = LanguageAdapter::new(kind, kind.id(), manifest, selector)
            .unwrap()
            .with_program(tool.to_string_lossy().into_owned());
        let ctx = ctx_for(&workspace.path);
        let (streamed, stdout, stderr, chunks) = collect_streams(&adapter, &ctx, Verb::Build);
        assert!(
            streamed.success,
            "{} build failed: {}",
            kind.id(),
            streamed.logs
        );
        assert!(
            stdout.contains(&format!("fake-tool {} streamed", kind.id())),
            "{} stdout: {stdout}",
            kind.id()
        );
        assert!(
            stderr.contains("fake-tool stderr"),
            "{} stderr: {stderr}",
            kind.id()
        );
        assert!(!chunks.is_empty(), "{} emitted no chunks", kind.id());
    }
}

#[test]
fn streaming_adapter_preserves_failure_detail_and_exit_codes() {
    let ws = TempDir::new("stream-failure");
    fs::write(
        ws.path.join("process.toml"),
        process_manifest("printf 'fail-out\\n'; printf 'fail-err\\n' >&2; exit 7"),
    )
    .unwrap();
    let adapter = ProcessAdapter::new("tool", "process.toml").unwrap();
    let ctx = ctx_for(&ws.path);
    let (streamed, stdout, stderr, chunks) = collect_streams(&adapter, &ctx, Verb::Build);
    assert!(!streamed.success);
    assert_eq!(streamed.exit_code, Some(7));
    assert_eq!(stdout, "fail-out\n");
    assert_eq!(stderr, "fail-err\n");
    assert_eq!(streamed.stdout, stdout);
    assert_eq!(streamed.stderr, stderr);
    assert!(!chunks.is_empty());
    let diagnostic = streamed.diagnostics.first().expect("failure diagnostic");
    assert_eq!(diagnostic.code, "POLYORCH_ADAPTER_PROCESS_EXEC_FAILED");
    assert!(diagnostic.detail.as_ref().unwrap()["logs"]
        .as_str()
        .unwrap()
        .contains("fail-out"));
    let plain = adapter.run(&ctx, Verb::Build).expect("run");
    assert_eq!(plain.success, streamed.success);
    assert_eq!(plain.exit_code, streamed.exit_code);
    assert_eq!(plain.stdout, streamed.stdout);
    assert_eq!(plain.stderr, streamed.stderr);
}
