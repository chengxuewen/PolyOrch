//! T2A2-3 narrow managed tool store CLI contracts: pinned catalog, explicit-only,
//! frozen/locked verify-only, offline reverify, remove, private cache.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_polyorch")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "polyorch-toolcli-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    dir
}

fn sha_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn run(cache: &Path, args: &[&str]) -> Output {
    Command::new(binary())
        .current_dir(cache)
        .env("POLYORCH_CACHE_DIR", cache)
        .args(args)
        .output()
        .unwrap()
}

fn json(out: &Output) -> Value {
    let text = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(text.trim()).unwrap_or_else(|e| {
        panic!(
            "invalid json {e}: {text}\nstderr={}",
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

fn code(v: &Value) -> &str {
    v["diagnostics"][0]["code"].as_str().unwrap_or("")
}

fn seed_installed(cache: &Path) -> (PathBuf, Vec<u8>) {
    let catalog = json(&run(cache, &["tool", "list", "--json"]));
    let sha = catalog["data"]["catalog"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == "pixi")
        .unwrap()["sha256"]
        .as_str()
        .unwrap()
        .to_string();
    let dir = cache.join("tools/pixi-0.87.0-linux-x64");
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let bytes = b"#!/bin/sh\necho fake-pixi\n".to_vec();
    let exe = dir.join("pixi");
    fs::write(&exe, &bytes).unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
    let meta = serde_json::json!({
        "schemaVersion": 1,
        "name": "pixi",
        "version": "0.87.0",
        "platform": "linux-x64",
        "catalogSha256": sha,
        "url": "https://github.com/prefix-dev/pixi/releases/download/v0.87.0/pixi-x86_64-unknown-linux-musl.tar.gz",
        "executable": "pixi",
        "executableSha256": sha_hex(&bytes),
        "installedAt": "2026-12-22T00:00:00Z"
    });
    fs::write(
        dir.join("tool.json"),
        serde_json::to_vec_pretty(&meta).unwrap(),
    )
    .unwrap();
    fs::set_permissions(dir.join("tool.json"), fs::Permissions::from_mode(0o600)).unwrap();
    (dir, bytes)
}

#[test]
fn tool_catalog_list_refusals_and_frozen_verify_are_offline() {
    let cache = temp_dir("catalog");
    let out = run(&cache, &["tool", "list", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    let listed = json(&out);
    assert_eq!(listed["command"], "tool");
    assert_eq!(listed["data"]["action"], "list");
    let catalog = listed["data"]["catalog"].as_array().unwrap();
    assert!(catalog
        .iter()
        .any(|e| e["name"] == "pixi" && e["version"] == "0.87.0"));
    assert!(catalog
        .iter()
        .any(|e| e["name"] == "uv" && e["version"] == "0.14.0"));
    assert_eq!(listed["data"]["installed"], serde_json::json!([]));

    // Validate the tool query envelope against the shipped schema.
    let envelope = cache.join("tool-envelope.json");
    fs::write(&envelope, serde_json::to_vec(&listed).unwrap()).unwrap();
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let validated = Command::new("python3")
        .current_dir(&repo)
        .args([
            "-c",
            "import importlib.util,json,sys; s=importlib.util.spec_from_file_location('v','scripts/ci/validate-schemas.py'); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); schema=json.load(open('schemas/query.schema.json')); doc=json.load(open(sys.argv[1])); errs=m.validate(doc,schema); print(errs); sys.exit(1 if errs else 0)",
            envelope.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        validated.status.success(),
        "tool envelope violates query schema: {}",
        String::from_utf8_lossy(&validated.stdout)
    );

    // No online latest / unsupported name / unknown version.
    let out = run(&cache, &["tool", "install", "pixi@latest", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(code(&json(&out)), "POLYORCH_USAGE_INVALID_ARGUMENT");
    let out = run(&cache, &["tool", "install", "git@1.0.0", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(code(&json(&out)), "POLYORCH_TOOL_VERSION_MISMATCH");
    let out = run(&cache, &["tool", "install", "pixi@9.9.9", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(code(&json(&out)), "POLYORCH_TOOL_VERSION_MISMATCH");

    // Install/remove mutations are forbidden under --locked and --frozen.
    for flag in ["--locked", "--frozen"] {
        let out = run(&cache, &["tool", "install", "pixi@0.87.0", flag, "--json"]);
        assert_eq!(out.status.code(), Some(2));
        let v = json(&out);
        assert_eq!(code(&v), "POLYORCH_TOOL_INSTALL_FORBIDDEN");
        assert_eq!(
            v["diagnostics"][0]["detail"]["mode"],
            if flag == "--frozen" {
                "frozen"
            } else {
                "locked"
            }
        );
    }
    assert!(!cache.join("tools/pixi-0.87.0-linux-x64").exists());

    // Seed a valid installed cache entry and verify offline under --frozen.
    let (dir, _bytes) = seed_installed(&cache);
    let out = run(
        &cache,
        &["tool", "verify", "pixi@0.87.0", "--frozen", "--json"],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let verified = json(&out);
    assert_eq!(verified["data"]["action"], "verify");
    assert_eq!(verified["data"]["verified"][0]["name"], "pixi");
    assert_eq!(verified["data"]["verified"][0]["version"], "0.87.0");

    let listed = json(&run(&cache, &["tool", "list", "--json"]));
    assert_eq!(listed["data"]["installed"].as_array().unwrap().len(), 1);
    assert_eq!(listed["data"]["installed"][0]["name"], "pixi");

    // Tampered cached executable fails offline reverify.
    fs::write(dir.join("pixi"), b"#!/bin/sh\necho tampered\n").unwrap();
    let out = run(&cache, &["tool", "verify", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    let v = json(&out);
    assert_eq!(code(&v), "POLYORCH_TOOL_DIGEST_MISMATCH");
    assert_eq!(
        v["diagnostics"][0]["detail"]["actual"]
            .as_str()
            .unwrap()
            .len(),
        64
    );

    // Remove is explicit default-only; frozen rejects it.
    let out = run(
        &cache,
        &["tool", "remove", "pixi@0.87.0", "--frozen", "--json"],
    );
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(code(&json(&out)), "POLYORCH_TOOL_INSTALL_FORBIDDEN");
    let out = run(&cache, &["tool", "remove", "pixi@0.87.0", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(json(&out)["data"]["removed"], true);
    assert!(!dir.exists());
    let out = run(&cache, &["tool", "verify", "pixi@0.87.0", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(code(&json(&out)), "POLYORCH_TOOL_MISSING");
    let _ = fs::remove_dir_all(&cache);
}

#[test]
fn tool_vcpkg_bundle_cli_catalog_and_mode_refusals() {
    let cache = temp_dir("vcpkg-bundle");
    let out = run(&cache, &["tool", "list", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    let listed = json(&out);
    let catalog = listed["data"]["catalog"].as_array().unwrap();
    let entry = catalog
        .iter()
        .find(|e| e["name"] == "vcpkg")
        .expect("vcpkg catalog entry");
    assert_eq!(entry["version"], "2026-11-30");
    assert_eq!(entry["kind"], "bundle");
    assert_eq!(
        entry["portsCommit"],
        "4a8137c3f270e790e83bf168ca4e7ddd3833e27e"
    );
    assert!(entry["toolUrl"]
        .as_str()
        .unwrap()
        .starts_with("https://github.com/microsoft/vcpkg-tool/releases/download/2026-11-30/"));
    assert_eq!(entry["sha256"].as_str().unwrap().len(), 64);
    assert_eq!(entry["toolSha256"].as_str().unwrap().len(), 64);

    for flag in ["--locked", "--frozen"] {
        let out = run(
            &cache,
            &["tool", "install", "vcpkg@2026-11-30", flag, "--json"],
        );
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(code(&json(&out)), "POLYORCH_TOOL_INSTALL_FORBIDDEN");
    }
    assert!(!cache.join("tools/vcpkg-2026-11-30-linux-x64").exists());

    let out = run(&cache, &["tool", "verify", "vcpkg@2026-11-30", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(code(&json(&out)), "POLYORCH_TOOL_MISSING");
    let out = run(&cache, &["tool", "install", "vcpkg@9.9.9", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(code(&json(&out)), "POLYORCH_TOOL_VERSION_MISMATCH");
    let _ = fs::remove_dir_all(&cache);
}
