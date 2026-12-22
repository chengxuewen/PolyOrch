use polyorch_lock::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_ID: AtomicU64 = AtomicU64::new(0);

fn sha(ch: char) -> String {
    format!("sha256:{}", ch.to_string().repeat(64))
}

fn sample_inputs() -> LockInputs {
    let mut native_identities = BTreeMap::new();
    native_identities.insert("cmake".to_string(), "cmake-identity".to_string());
    native_identities.insert("cargo".to_string(), "cargo-identity".to_string());
    let mut native_locks = BTreeMap::new();
    native_locks.insert("pixi.lock".to_string(), sha('d'));

    let mut inputs = LockInputs::new("linux-x64", sha('a'), sha('b'));
    inputs.native_identities = native_identities;
    inputs.native_locks = native_locks;
    inputs.target_graph_digest = sha('c');
    inputs.targets = vec!["cpp_core".to_string(), "host".to_string()];
    inputs.adapters = vec![
        AdapterContract::new("cmake", "builtin-1"),
        AdapterContract::new("cargo", "builtin-1"),
    ];
    inputs.providers = Providers {
        env: vec![ProviderLock::new("pixi", true)
            .with_version("0.87.0")
            .with_protocol("builtin-1")
            .with_lock("pixi.lock", sha('d'))],
        deps: vec![],
        exec: vec![ProviderLock::new("bash", true)],
    };
    inputs.tools = vec![ToolIdentity::new("pixi", "0.87.0", ToolSource::Host)];
    inputs.script_engine = ScriptEngine::quickjs();
    inputs.snapshot_digest = sha('f');
    inputs.environment_locked = true;
    inputs.artifact_plan = vec![ArtifactPlanEntry::new(
        "artifact:host/bin/host",
        "binary",
        "host",
    )];
    inputs
}

fn sample_lock() -> Lockfile {
    let lock = Lockfile::build(sample_inputs());
    validate_portable(&lock).expect("sample lock is portable");
    lock
}

fn good_status(host: &str) -> ProviderStatus {
    ProviderStatus::default()
        .for_platform("linux-x64")
        .with_selection(ProviderSelection::new(ProviderKind::Env, "pixi", true))
        .with_selection(ProviderSelection::new(ProviderKind::Exec, "bash", true))
        .with_tool(
            ToolAvailability::present("pixi")
                .with_version("0.87.0")
                .with_path(format!("{host}/bin/pixi")),
        )
        .with_environment(
            EnvironmentAvailability::materialized("pixi")
                .with_path(format!("{host}/.pixi/envs/default")),
        )
}

fn fixture_url(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/schema/polyorch-lock")
        .join(name)
}

fn temp_dir(tag: &str) -> PathBuf {
    let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "polyorch-lock-test-{}-{}-{}",
        std::process::id(),
        tag,
        id
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn build_pretty_roundtrip_and_schema_fixtures() {
    let lock = sample_lock();
    assert!(!contains_host_observations(&lock));
    let pretty = lock.to_json_pretty();
    assert!(pretty.starts_with("{\n  \"schemaVersion\": 1,"));
    assert!(pretty.ends_with('\n'));
    let parsed = Lockfile::from_json(&pretty).expect("roundtrip parses");
    assert_eq!(lock, parsed);
    assert_eq!(lock.canonical_identity(), parsed.canonical_identity());

    let identity = lock.canonical_identity();
    assert!(!identity.contains("generatedBy"));
    assert!(identity.starts_with("{\"inputDigests\":"));

    for name in ["valid/minimal.json", "valid/with-plugins.json"] {
        let text = fs::read_to_string(fixture_url(name))
            .unwrap_or_else(|err| panic!("read {name}: {err}"));
        let fixture =
            Lockfile::from_json(&text).unwrap_or_else(|err| panic!("parse {name}: {err}"));
        assert_eq!(fixture.schema_version, LOCK_SCHEMA_VERSION);
        assert!(!contains_host_observations(&fixture));
        let serialized = fixture.to_json_pretty();
        let reparsed = Lockfile::from_json(&serialized).expect("serialized fixture reparses");
        assert_eq!(fixture.canonical_identity(), reparsed.canonical_identity());
    }
}

#[test]
fn jcs_reformat_invariance() {
    let lock = sample_lock();
    let value: Value = serde_json::from_str(&lock.to_json_pretty()).expect("json value");
    let compact = serde_json::to_string(&value).expect("compact json");
    let parsed_compact = Lockfile::from_json(&compact).expect("compact parses");
    let parsed_pretty = Lockfile::from_json(&lock.to_json_pretty()).expect("pretty parses");
    assert_eq!(
        parsed_compact.canonical_identity(),
        parsed_pretty.canonical_identity()
    );

    let mut reordered = serde_json::Map::new();
    for key in ["platforms", "schemaVersion", "inputDigests", "generatedBy"] {
        if let Some(item) = value.get(key) {
            reordered.insert(key.to_string(), item.clone());
        }
    }
    let reordered = serde_json::to_string_pretty(&Value::Object(reordered)).expect("reordered");
    let parsed_reordered = Lockfile::from_json(&reordered).expect("reordered parses");
    assert_eq!(
        parsed_reordered.canonical_identity(),
        parsed_compact.canonical_identity()
    );
    assert_eq!(
        canonical_identity_of_projection(&value),
        lock.canonical_identity()
    );
}

#[test]
fn host_paths_and_patch_version_do_not_churn_identity() {
    let host_a = sample_lock();
    let mut host_b = host_a.clone();
    host_b.generated_by.polyorch = "0.1.42".to_string();
    assert_eq!(host_a.canonical_identity(), host_b.canonical_identity());
    verify_lock(&host_a, &host_b, Mode::Locked).expect("patch version is informational");

    let expected = host_b.resolution_projection();
    check_mode(
        &host_a,
        &expected,
        Mode::Frozen,
        &good_status("/home/host-a"),
        None,
    )
    .expect("host A frozen");
    check_mode(
        &host_a,
        &expected,
        Mode::Frozen,
        &good_status("/srv/other/host-b"),
        None,
    )
    .expect("host B with different tool/env paths still validates");
}

#[test]
fn resolution_affecting_changes_fail_with_specific_codes() {
    let base = sample_lock();

    let mut inputs = sample_inputs();
    inputs.config_digest = sha('9');
    let expected = Lockfile::build(inputs);
    let err = check_mode(&base, &expected, Mode::Locked, &good_status("/a"), None)
        .expect_err("config digest change fails");
    assert_eq!(err.code(), codes::LOCK_INPUT_DIGEST_MISMATCH);

    let mut inputs = sample_inputs();
    inputs.target_graph_digest = sha('9');
    let expected = Lockfile::build(inputs);
    let err = verify_lock(&base, &expected, Mode::Locked).expect_err("graph change fails");
    assert_eq!(err.code(), codes::LOCK_TARGET_GRAPH_MISMATCH);

    let mut inputs = sample_inputs();
    inputs.adapters[0].contract = "builtin-2".to_string();
    let expected = Lockfile::build(inputs);
    let err = verify_lock(&base, &expected, Mode::Locked).expect_err("adapter change fails");
    assert_eq!(err.code(), codes::LOCK_ADAPTER_CONTRACT_MISMATCH);

    let mut inputs = sample_inputs();
    inputs.providers.env[0] = inputs.providers.env[0]
        .clone()
        .with_lock("pixi.lock", sha('9'));
    let expected = Lockfile::build(inputs);
    let err = verify_lock(&base, &expected, Mode::Locked).expect_err("provider change fails");
    assert_eq!(err.code(), codes::LOCK_PROVIDER_MISMATCH);

    let mut inputs = sample_inputs();
    inputs.tools[0].version = "0.88.0".to_string();
    let expected = Lockfile::build(inputs);
    let err = verify_lock(&base, &expected, Mode::Locked).expect_err("tool change fails");
    assert_eq!(err.code(), codes::LOCK_PROVIDER_MISMATCH);

    let mut inputs = sample_inputs();
    inputs.artifact_plan.push(ArtifactPlanEntry::new(
        "artifact:host/bin/extra",
        "binary",
        "host",
    ));
    let expected = Lockfile::build(inputs);
    let err = verify_lock(&base, &expected, Mode::Locked).expect_err("artifact change fails");
    assert_eq!(err.code(), codes::LOCK_MISMATCH);

    // Default mode validates portability but permits drift (it will rewrite the lock).
    let mut inputs = sample_inputs();
    inputs.config_digest = sha('9');
    let expected = Lockfile::build(inputs);
    check_mode(&base, &expected, Mode::Default, &good_status("/a"), None)
        .expect("default mode allows drift and writes");
}

#[test]
fn quickjs_version_and_snapshot_mismatch_rejected() {
    let base = sample_lock();

    let mut inputs = sample_inputs();
    inputs.script_engine.version = "2026-06-05".to_string();
    let expected = Lockfile::build(inputs);
    let err = check_mode(&base, &expected, Mode::Locked, &good_status("/a"), None)
        .expect_err("quickjs version mismatch");
    assert_eq!(err.code(), codes::LOCK_QUICKJS_VERSION_MISMATCH);

    let mut inputs = sample_inputs();
    inputs.script_engine.snapshot = sha('9');
    let expected = Lockfile::build(inputs);
    let err = check_mode(&base, &expected, Mode::Locked, &good_status("/a"), None)
        .expect_err("quickjs snapshot mismatch");
    assert_eq!(err.code(), codes::LOCK_QUICKJS_SNAPSHOT_MISMATCH);
    let err =
        verify_lock(&base, &expected, Mode::Frozen).expect_err("frozen quickjs snapshot mismatch");
    assert_eq!(err.code(), codes::LOCK_QUICKJS_SNAPSHOT_MISMATCH);
}

#[test]
fn system_substitution_rejected_and_explicit_system_nonverifiable_frozen() {
    let base = sample_lock();
    let expected = base.resolution_projection();

    let substitution = ProviderStatus::default()
        .for_platform("linux-x64")
        .with_selection(ProviderSelection::new(ProviderKind::Env, "system", false));
    for mode in [Mode::Locked, Mode::Frozen] {
        let err = check_mode(&base, &expected, mode, &substitution, None)
            .expect_err("system substitution rejected");
        assert_eq!(err.code(), codes::FROZEN_SYSTEM_SUBSTITUTION_REJECTED);
    }

    let flagged = good_status("/a").with_system_substitution();
    let err = check_mode(&base, &expected, Mode::Locked, &flagged, None)
        .expect_err("explicit substitution flag rejected");
    assert_eq!(err.code(), codes::FROZEN_SYSTEM_SUBSTITUTION_REJECTED);

    let mut substituted_inputs = sample_inputs();
    substituted_inputs.providers.env = vec![ProviderLock::new("system", false)];
    let substituted_expected = Lockfile::build(substituted_inputs);
    let err = check_mode(
        &base,
        &substituted_expected,
        Mode::Locked,
        &good_status("/a"),
        None,
    )
    .expect_err("resolution fallback to system rejected");
    assert_eq!(err.code(), codes::FROZEN_SYSTEM_SUBSTITUTION_REJECTED);

    // Explicitly selected system provider with locked:false is allowed in default/locked.
    let mut inputs = sample_inputs();
    inputs.providers = Providers {
        env: vec![ProviderLock::new("system", false)],
        deps: vec![],
        exec: vec![ProviderLock::new("bash", true)],
    };
    inputs.tools.clear();
    let system_lock = Lockfile::build(inputs);
    let system_projection = system_lock.resolution_projection();
    let system_status = ProviderStatus::default()
        .for_platform("linux-x64")
        .with_selection(ProviderSelection::new(ProviderKind::Env, "system", false));
    check_mode(
        &system_lock,
        &system_projection,
        Mode::Locked,
        &system_status,
        None,
    )
    .expect("explicit system provider allowed in locked mode");
    let err = check_mode(
        &system_lock,
        &system_projection,
        Mode::Frozen,
        &system_status,
        None,
    )
    .expect_err("explicit system provider rejected in frozen mode");
    assert_eq!(err.code(), codes::FROZEN_PROVIDER_NOT_VERIFIABLE);
}

#[test]
fn frozen_missing_tool_env_network_and_dev_override() {
    let base = sample_lock();
    let expected = base.resolution_projection();

    let status = ProviderStatus::default()
        .for_platform("linux-x64")
        .with_selection(ProviderSelection::new(ProviderKind::Env, "pixi", true))
        .with_selection(ProviderSelection::new(ProviderKind::Exec, "bash", true))
        .with_tool(ToolAvailability::missing("pixi"))
        .with_environment(EnvironmentAvailability::materialized("pixi"));
    let err = check_mode(&base, &expected, Mode::Frozen, &status, None)
        .expect_err("missing tool rejected");
    assert_eq!(err.code(), codes::FROZEN_TOOL_MISSING);

    let status = ProviderStatus::default()
        .for_platform("linux-x64")
        .with_selection(ProviderSelection::new(ProviderKind::Env, "pixi", true))
        .with_tool(ToolAvailability::present("pixi").with_version("0.87.0"))
        .with_environment(EnvironmentAvailability::missing("pixi"));
    let err = check_mode(&base, &expected, Mode::Frozen, &status, None)
        .expect_err("unmaterialized env rejected");
    assert_eq!(err.code(), codes::FROZEN_ENVIRONMENT_NOT_MATERIALIZED);

    let status = ProviderStatus::default()
        .for_platform("linux-x64")
        .with_selection(ProviderSelection::new(ProviderKind::Env, "pixi", true))
        .with_tool(ToolAvailability::present("pixi").with_version("0.87.0"));
    let err = check_mode(&base, &expected, Mode::Frozen, &status, None)
        .expect_err("missing env status rejected");
    assert_eq!(err.code(), codes::FROZEN_ENVIRONMENT_NOT_MATERIALIZED);

    let status = ProviderStatus {
        platform: Some("linux-x64".to_string()),
        selections: vec![ProviderSelection::new(ProviderKind::Env, "pixi", true)],
        tools: vec![ToolAvailability::present("pixi").with_version("0.87.0")],
        environments: vec![EnvironmentAvailability {
            id: "pixi".to_string(),
            materialized: true,
            verified: false,
            path: None,
        }],
        network_required: false,
        system_substitution: false,
    };
    let err = check_mode(&base, &expected, Mode::Frozen, &status, None)
        .expect_err("unverified env rejected");
    assert_eq!(err.code(), codes::FROZEN_PROVIDER_NOT_VERIFIABLE);

    let status = good_status("/a").requiring_network(true);
    let err = check_mode(&base, &expected, Mode::Frozen, &status, None)
        .expect_err("network under frozen rejected");
    assert_eq!(err.code(), codes::FROZEN_NETWORK_FORBIDDEN);
    check_mode(&base, &expected, Mode::Locked, &status, None)
        .expect("locked may materialize/download locked packages");

    let dev_override = DevOverride::cli("/src/polyorch");
    for mode in [Mode::Locked, Mode::Frozen] {
        let err = check_mode(
            &base,
            &expected,
            mode,
            &good_status("/a"),
            Some(&dev_override),
        )
        .expect_err("dev override rejected locked/frozen");
        assert_eq!(err.code(), codes::FROZEN_DEV_OVERRIDE_REJECTED);
    }
    check_mode(
        &base,
        &expected,
        Mode::Default,
        &good_status("/a"),
        Some(&dev_override),
    )
    .expect("default allows dev override");
    check_mode(&base, &expected, Mode::Frozen, &good_status("/a"), None)
        .expect("fully verified frozen status passes");
}

#[test]
fn portability_guards_reject_host_paths_and_output_digests() {
    let base = sample_lock();
    let base_value: Value = serde_json::from_str(&base.to_json_pretty()).expect("json");

    let mut host_paths = base_value.clone();
    host_paths
        .as_object_mut()
        .expect("object")
        .insert("hostPaths".to_string(), json!(["/home/user/tool"]));
    assert!(contains_host_observations_json(&host_paths));
    let err = validate_portable_json(&host_paths).expect_err("hostPaths rejected");
    assert_eq!(err.code(), codes::LOCK_HOST_PATH_FORBIDDEN);
    let err = Lockfile::from_json(&host_paths.to_string()).expect_err("from_json hostPaths");
    assert_eq!(err.code(), codes::LOCK_HOST_PATH_FORBIDDEN);

    let mut output_digests = base_value.clone();
    output_digests
        .as_object_mut()
        .expect("object")
        .insert("outputDigests".to_string(), json!({"host": sha('9')}));
    assert!(contains_host_observations_json(&output_digests));
    let err = validate_portable_json(&output_digests).expect_err("output digest rejected");
    assert_eq!(err.code(), codes::LOCK_OUTPUT_DIGEST_FORBIDDEN);

    let mut executable_digest = base_value.clone();
    executable_digest
        .as_object_mut()
        .expect("object")
        .insert("executableDigest".to_string(), json!(sha('9')));
    let err = validate_portable_json(&executable_digest).expect_err("executable digest rejected");
    assert_eq!(err.code(), codes::LOCK_OUTPUT_DIGEST_FORBIDDEN);

    let mut absolute_lock_path = base_value.clone();
    absolute_lock_path["platforms"]["linux-x64"]["providers"]["env"][0]["lockPath"] =
        json!("/usr/bin/pixi.lock");
    let err = validate_portable_json(&absolute_lock_path).expect_err("absolute lockPath");
    assert_eq!(err.code(), codes::LOCK_HOST_PATH_FORBIDDEN);

    let mut escaping_lock_path = base_value.clone();
    escaping_lock_path["platforms"]["linux-x64"]["providers"]["env"][0]["lockPath"] =
        json!("../outside/pixi.lock");
    let err = validate_portable_json(&escaping_lock_path).expect_err("dotdot lockPath");
    assert_eq!(err.code(), codes::LOCK_HOST_PATH_FORBIDDEN);

    let mut absolute_native_lock = base_value.clone();
    absolute_native_lock["inputDigests"]["nativeLocks"] = json!({"/abs/Cargo.lock": sha('9')});
    let err = validate_portable_json(&absolute_native_lock).expect_err("absolute native lock");
    assert_eq!(err.code(), codes::LOCK_HOST_PATH_FORBIDDEN);

    let mut bad_digest = base_value.clone();
    bad_digest["inputDigests"]["config"] = json!("not-a-digest");
    let err = validate_portable_json(&bad_digest).expect_err("bad digest");
    assert_eq!(err.code(), codes::LOCK_INPUT_DIGEST_MISMATCH);

    let mut host_tool = base.clone();
    host_tool
        .platforms
        .get_mut("linux-x64")
        .expect("slice")
        .tools[0]
        .name = "/usr/bin/pixi".to_string();
    assert!(contains_host_observations(&host_tool));
    let err = validate_portable(&host_tool).expect_err("host path in tool identity");
    assert_eq!(err.code(), codes::LOCK_HOST_PATH_FORBIDDEN);

    let mut relative_escape = sample_inputs();
    relative_escape.providers.env[0] =
        ProviderLock::new("pixi", true).with_lock("../outside/pixi.lock", sha('d'));
    let escape_lock = Lockfile::build(relative_escape);
    assert!(contains_host_observations(&escape_lock));
    let err = validate_portable(&escape_lock).expect_err("escaping provider lockPath");
    assert_eq!(err.code(), codes::LOCK_HOST_PATH_FORBIDDEN);

    // Unknown additive fields are tolerated (forward-compatible readers).
    let mut additive = base_value.clone();
    additive
        .as_object_mut()
        .expect("object")
        .insert("futureOptional".to_string(), json!({"note": "added later"}));
    Lockfile::from_json(&additive.to_string()).expect("unknown additive field ignored");

    let missing = temp_dir("missing").join("polyorch.lock");
    let err = Lockfile::read(&missing).expect_err("missing lock");
    assert_eq!(err.code(), codes::LOCK_MISSING);
    let _ = fs::remove_dir_all(missing.parent().expect("parent"));
}

#[test]
fn update_lock_file_only_default_and_atomic() {
    let lock = sample_lock();
    let dir = temp_dir("write");
    let path = dir.join("polyorch.lock");

    update_lock_file(&path, &lock, Mode::Default).expect("default writes");
    let bytes = fs::read_to_string(&path).expect("written lock");
    assert!(bytes.ends_with('\n'));
    assert_eq!(
        Lockfile::read(&path)
            .expect("read written")
            .canonical_identity(),
        lock.canonical_identity()
    );
    let entries: Vec<_> = fs::read_dir(&dir)
        .expect("read dir")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(entries, vec![std::ffi::OsString::from("polyorch.lock")]);

    let original = bytes;
    for mode in [Mode::Locked, Mode::Frozen] {
        let err = update_lock_file(&path, &lock, mode).expect_err("non-default rejects writes");
        assert_eq!(err.code(), codes::LOCK_MISMATCH);
        assert_eq!(fs::read_to_string(&path).expect("unchanged"), original);
    }

    let mut changed = lock.clone();
    changed.generated_by.polyorch = "0.2.0".to_string();
    update_lock_file(&path, &changed, Mode::Default).expect("default refresh");
    assert!(fs::read_to_string(&path)
        .expect("refreshed")
        .contains("\"polyorch\": \"0.2.0\""));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mode_matrix_digest_helpers_and_dev_override_precedence() {
    assert!(Mode::Default.allows_lock_write());
    assert!(!Mode::Locked.allows_lock_write());
    assert!(!Mode::Frozen.allows_lock_write());
    assert!(Mode::Locked.allows_materialize());
    assert!(!Mode::Frozen.allows_materialize());
    assert!(Mode::Locked.allows_network());
    assert!(!Mode::Frozen.allows_network());
    assert!(Mode::Default.allows_tool_install());
    assert!(!Mode::Locked.allows_tool_install());
    assert!(!Mode::Frozen.allows_tool_install());
    assert!(Mode::Default.allows_dev_override());
    assert!(!Mode::Locked.allows_dev_override());
    assert!(Mode::Locked.requires_lock_match());
    assert!(Mode::Frozen.is_frozen());
    assert!(Mode::Locked.is_locked());

    assert_eq!(
        digest_sha256("abc"),
        "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert!(is_sha256_digest(&digest_sha256("abc")));
    assert!(is_sha256_digest(QUICKJS_SNAPSHOT_DIGEST));
    assert!(!is_sha256_digest("SHA256:abc"));
    assert_eq!(
        digest_json_jcs(&json!({"b": 2, "a": 1})),
        digest_sha256("{\"a\":1,\"b\":2}")
    );

    let resolved =
        resolve_dev_override(Some("cli"), Some("env"), Some("file")).expect("override resolved");
    assert_eq!(resolved.source, DevOverrideSource::Cli);
    assert_eq!(resolved.path, "cli");
    let resolved = resolve_dev_override(None, Some("env"), Some("file")).expect("env override");
    assert_eq!(resolved.source, DevOverrideSource::Env);
    let resolved = resolve_dev_override(None, None, Some("file")).expect("file override");
    assert_eq!(resolved.source, DevOverrideSource::LocalFile);
    assert!(resolve_dev_override(None, None, None).is_none());
}
