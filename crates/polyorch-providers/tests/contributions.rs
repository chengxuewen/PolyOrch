use polyorch_providers::{merge_contributions, ContainerSpec, ProviderContribution};
use std::collections::BTreeMap;

fn env(provider: &str, key: &str, value: &str) -> ProviderContribution {
    let mut map = BTreeMap::new();
    map.insert(key.to_string(), value.to_string());
    ProviderContribution::EnvDelta {
        provider: provider.into(),
        env: map,
    }
}

#[test]
fn merge_namespaced_contributions_is_deterministic() {
    let contributions = vec![
        env("pixi", "PATH", "/a/bin"),
        env("other", "PATH", "/a/bin"),
        ProviderContribution::ToolchainFile {
            provider: "pixi".into(),
            path: "toolchain.cmake".into(),
        },
        ProviderContribution::ToolchainFile {
            provider: "other".into(),
            path: "toolchain.cmake".into(),
        },
        ProviderContribution::Prefix {
            provider: "pixi".into(),
            path: ".pixi/envs/default".into(),
        },
        ProviderContribution::Prefix {
            provider: "other".into(),
            path: "prefix-b".into(),
        },
        ProviderContribution::LockIdentity {
            provider: "pixi".into(),
            identity: serde_json::json!({"version": 6}),
        },
        ProviderContribution::LockIdentity {
            provider: "other".into(),
            identity: serde_json::json!({"version": 1}),
        },
        ProviderContribution::ContainerSpec {
            provider: "docker".into(),
            spec: ContainerSpec {
                image: "example/image".into(),
                digest: Some("sha256:abc".into()),
                network: None,
                mounts: vec![],
                env: BTreeMap::new(),
            },
        },
    ];
    let merged = merge_contributions(&contributions).expect("merge");
    assert_eq!(merged.env.get("PATH").map(String::as_str), Some("/a/bin"));
    assert_eq!(merged.toolchain_files, vec!["toolchain.cmake".to_string()]);
    assert_eq!(
        merged.prefixes,
        vec![".pixi/envs/default".to_string(), "prefix-b".to_string()]
    );
    assert_eq!(merged.lock_identities.len(), 2);
    assert_eq!(merged.container_specs.len(), 1);
    assert_eq!(
        merged.contributors,
        vec![
            "docker".to_string(),
            "other".to_string(),
            "pixi".to_string()
        ]
    );
}

#[test]
fn env_conflict_fails_with_stable_diagnostic() {
    let error = merge_contributions(&[
        env("pixi", "PATH", "/a/bin"),
        env("other", "PATH", "/b/bin"),
    ])
    .expect_err("conflict");
    assert_eq!(error.code(), "POLYORCH_PROVIDER_CONTRIBUTION_CONFLICT");
    let detail = error.diagnostic.detail.expect("detail");
    assert_eq!(detail["kind"], "env_delta");
    assert_eq!(detail["key"], "PATH");
    assert_eq!(detail["existing_provider"], "pixi");
    assert_eq!(detail["incoming_provider"], "other");
}

#[test]
fn toolchain_lock_and_container_conflicts_fail() {
    let toolchain = merge_contributions(&[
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
    assert_eq!(
        toolchain.diagnostic.detail.expect("detail")["kind"],
        "toolchain_file"
    );

    let lock = merge_contributions(&[
        ProviderContribution::LockIdentity {
            provider: "pixi".into(),
            identity: serde_json::json!({"version": 6}),
        },
        ProviderContribution::LockIdentity {
            provider: "pixi".into(),
            identity: serde_json::json!({"version": 5}),
        },
    ])
    .expect_err("lock conflict");
    assert_eq!(
        lock.diagnostic.detail.expect("detail")["kind"],
        "lock_identity"
    );

    let spec_a = ContainerSpec {
        image: "a".into(),
        digest: None,
        network: None,
        mounts: vec![],
        env: BTreeMap::new(),
    };
    let spec_b = ContainerSpec {
        image: "b".into(),
        digest: None,
        network: None,
        mounts: vec![],
        env: BTreeMap::new(),
    };
    let container = merge_contributions(&[
        ProviderContribution::ContainerSpec {
            provider: "docker".into(),
            spec: spec_a,
        },
        ProviderContribution::ContainerSpec {
            provider: "docker".into(),
            spec: spec_b,
        },
    ])
    .expect_err("container conflict");
    assert_eq!(
        container.diagnostic.detail.expect("detail")["kind"],
        "container_spec"
    );
}

#[test]
fn empty_or_invalid_contribution_is_rejected() {
    let error = merge_contributions(&[ProviderContribution::Prefix {
        provider: String::new(),
        path: "x".into(),
    }])
    .expect_err("invalid");
    assert_eq!(error.code(), "POLYORCH_PROVIDER_CONTRIBUTION_CONFLICT");
}
