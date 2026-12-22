mod common;

use std::fs;
use std::os::unix::fs::MetadataExt;

use common::{write_executable, TempDir};
use polyorch_providers::dependency::{NATIVE_FILE_MUTATED, TOOL_MISSING};
use polyorch_providers::{
    ContainerProvider, ExecRequest, ExecutionProvider, Mode, ProviderContribution, RunContext,
};

const DIGEST: &str = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn owner(ws: &TempDir) -> (u32, u32) {
    let meta = fs::metadata(&ws.path).unwrap();
    (meta.uid(), meta.gid())
}

fn provider(ws: &TempDir, runtime: &str, network: Option<&str>) -> ContainerProvider {
    let (uid, gid) = owner(ws);
    ContainerProvider::from_binding(
        runtime,
        Some("ubuntu:24.04"),
        Some(DIGEST),
        Some(uid),
        Some(gid),
        network,
        &["native".to_string()],
    )
    .unwrap()
}

fn ctx(ws: &TempDir, mode: Mode, bin: Option<&TempDir>) -> RunContext {
    let c = RunContext::new(&ws.path, "linux-x64", mode);
    match bin {
        Some(bin) => {
            let path = format!("{}:/usr/bin:/bin", bin.path.display());
            c.with_env("PATH", path)
        }
        None => c,
    }
}

#[test]
fn container_binding_validation_and_contributions() {
    let ws = TempDir::new("exec-probe");
    fs::create_dir_all(ws.path.join("native")).unwrap();
    fs::create_dir_all(ws.path.join(".git")).unwrap();
    fs::create_dir_all(ws.path.join(".polyorch")).unwrap();
    let p = provider(&ws, "docker", Some("none"));
    assert_eq!(p.image(), "ubuntu:24.04");
    assert_eq!(p.digest(), DIGEST);
    assert_eq!(p.mounts(), &["native".to_string()]);
    assert_eq!(p.network(), "none");
    let probe = p.probe_readonly(&ctx(&ws, Mode::Default, None)).unwrap();
    assert_eq!(probe.provider, "docker");
    assert!(probe.locked);
    assert!(probe.contributions.iter().any(|c| matches!(
        c,
        ProviderContribution::ContainerSpec { spec, .. }
            if spec.image == "ubuntu:24.04"
                && spec.digest.as_deref() == Some(DIGEST)
                && spec.network.as_deref() == Some("none")
    )));
    assert!(probe.contributions.iter().any(|c| matches!(
        c,
        ProviderContribution::LockIdentity { identity, .. }
            if identity["digest"] == DIGEST && identity["uid"].is_number()
    )));
    assert!(!ws.path.join(".polyorch/deps").exists());

    assert!(ContainerProvider::from_binding(
        "docker",
        Some("ubuntu:24.04"),
        Some("sha256:short"),
        Some(1),
        Some(1),
        None,
        &[]
    )
    .is_err());
    assert!(ContainerProvider::from_binding(
        "docker",
        Some("ubuntu:24.04"),
        Some(DIGEST),
        None,
        Some(1),
        None,
        &[]
    )
    .is_err());
    assert!(ContainerProvider::from_binding(
        "docker",
        Some("ubuntu:24.04"),
        Some(DIGEST),
        Some(1),
        Some(1),
        Some("bogus"),
        &[]
    )
    .is_err());
    assert!(ContainerProvider::from_binding(
        "docker",
        Some("ubuntu:24.04"),
        Some(DIGEST),
        Some(1),
        Some(1),
        None,
        &["../escape".to_string()]
    )
    .is_err());
    assert!(ContainerProvider::from_binding(
        "docker",
        Some("ubuntu:24.04"),
        Some(DIGEST),
        Some(1),
        Some(1),
        None,
        &[".git".to_string()]
    )
    .is_err());
    assert!(ContainerProvider::from_binding(
        "docker",
        Some("ubuntu:24.04"),
        Some(DIGEST),
        Some(1),
        Some(1),
        None,
        &[".polyorch/build".to_string()]
    )
    .is_err());
    assert!(ContainerProvider::from_binding(
        "podman",
        Some("ubuntu:24.04"),
        Some(DIGEST),
        Some(1),
        Some(1),
        None,
        &[]
    )
    .is_ok());
}

#[test]
fn uid_mismatch_is_a_stable_diagnostic() {
    let ws = TempDir::new("exec-uid");
    let (uid, gid) = owner(&ws);
    let p = ContainerProvider::from_binding(
        "docker",
        Some("ubuntu:24.04"),
        Some(DIGEST),
        Some(uid + 1),
        Some(gid + 1),
        None,
        &[],
    )
    .unwrap();
    let error = p
        .probe_readonly(&ctx(&ws, Mode::Default, None))
        .expect_err("uid mismatch");
    assert_eq!(error.code(), "POLYORCH_PROVIDER_EXEC_UID_MISMATCH");
    let detail = error.diagnostic.detail.unwrap();
    assert_eq!(detail["configuredUid"], uid + 1);
    assert_eq!(detail["workspaceUid"], uid);
}

#[test]
fn container_invocation_mounts_protected_paths_and_isolates_env() {
    let ws = TempDir::new("exec-run");
    fs::create_dir_all(ws.path.join("native")).unwrap();
    fs::create_dir_all(ws.path.join(".git")).unwrap();
    fs::create_dir_all(ws.path.join(".polyorch")).unwrap();
    let bin = TempDir::new("exec-bin");
    let p = provider(&ws, "docker", Some("none"));
    let mut env = std::collections::BTreeMap::new();
    env.insert("TASK_FLAG".to_string(), "1".to_string());
    env.insert("SECRETISH".to_string(), "x".to_string());
    env.insert(
        "PATH".to_string(),
        format!("{}:/usr/bin:/bin", bin.path.display()),
    );
    let frozen_ctx = RunContext::new(&ws.path, "linux-x64", Mode::Frozen)
        .with_env("PATH", format!("{}:/usr/bin:/bin", bin.path.display()));
    let inv = p
        .run_invocation(
            &frozen_ctx,
            &ExecRequest {
                command: vec!["/bin/echo".into(), "hello".into()],
                cwd_rel: "native".into(),
                env: env.clone(),
            },
        )
        .expect_err("missing docker");
    assert_eq!(inv.code(), TOOL_MISSING);

    let fake = bin.path.join("docker");
    write_executable(&fake, "#!/bin/sh\nexit 0\n");
    let inv = p
        .run_invocation(
            &frozen_ctx,
            &ExecRequest {
                command: vec!["/bin/echo".into(), "hello".into()],
                cwd_rel: "native".into(),
                env: env.clone(),
            },
        )
        .unwrap();
    let args = inv.args.join(" ");
    assert!(inv.program.ends_with("docker"));
    assert!(args.starts_with("run --rm --pull=never --network none"));
    let (uid, gid) = owner(&ws);
    assert!(args.contains(&format!("--user {uid}:{gid}")));
    let root = ws.path.canonicalize().unwrap_or_else(|_| ws.path.clone());
    assert!(args.contains(&format!("-v {}:{}", root.display(), root.display())));
    assert!(args.contains(&format!(
        "-v {}:{}:ro",
        root.join(".git").display(),
        root.join(".git").display()
    )));
    assert!(args.contains(&format!(
        "-v {}:{}:ro",
        root.join(".polyorch").display(),
        root.join(".polyorch").display()
    )));
    assert!(args.contains(&format!(
        "-v {}:{}:ro",
        root.join("native").display(),
        root.join("native").display()
    )));
    assert!(
        args.contains(&format!("-w {}/native", root.display())),
        "{args}"
    );
    assert!(args.contains("-e TASK_FLAG"), "{args}");
    assert!(!args.contains("-e PATH"));
    assert!(args.contains(&format!("-- ubuntu:24.04@{DIGEST} /bin/echo hello")));
    assert!(args.contains("-e SECRETISH"));

    let locked_ctx = RunContext::new(&ws.path, "linux-x64", Mode::Locked)
        .with_env("PATH", format!("{}:/usr/bin:/bin", bin.path.display()));
    let locked = p
        .run_invocation(
            &locked_ctx,
            &ExecRequest {
                command: vec!["/bin/true".into()],
                cwd_rel: ".".into(),
                env: Default::default(),
            },
        )
        .unwrap();
    assert!(locked.args.join(" ").contains("--pull=missing"));
}

#[test]
fn frozen_verify_no_pull_and_network_forbidden() {
    let ws = TempDir::new("exec-frozen");
    let bin = TempDir::new("exec-frozen-bin");
    let trace = bin.path.join("trace.log");
    let fake = bin.path.join("docker");
    write_executable(
        &fake,
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexit 0\n",
            trace.display()
        ),
    );
    let p = provider(&ws, "docker", Some("none")).with_program(fake.to_string_lossy().into_owned());
    let c = ctx(&ws, Mode::Frozen, Some(&bin));
    let verified = p.verify_locked(&c).unwrap();
    assert!(verified.verified);
    let trace_text = fs::read_to_string(&trace).unwrap();
    assert!(trace_text.contains(&format!("image inspect ubuntu:24.04@{DIGEST}")));
    assert!(!trace_text.contains(" pull "));
    assert!(!trace_text.contains(" run "));

    let networked = provider(&ws, "docker", Some("host"));
    let networked = networked.with_program(fake.to_string_lossy().into_owned());
    let error = networked.probe_readonly(&c).expect_err("frozen network");
    assert_eq!(error.code(), "POLYORCH_FROZEN_NETWORK_FORBIDDEN");

    // Failed inspect maps to a stable verify diagnostic and never pulls.
    let failing = bin.path.join("docker");
    write_executable(&failing, "#!/bin/sh\nexit 4\n");
    let error = p
        .verify_locked(&ctx(&ws, Mode::Frozen, Some(&bin)))
        .expect_err("inspect failed");
    assert_eq!(error.code(), "POLYORCH_PROVIDER_EXEC_VERIFY_FAILED");
}

#[test]
fn workspace_relative_marker_keeps_unused_helpers_referenced() {
    let _ = NATIVE_FILE_MUTATED;
}
