//! D82 Task 4: default root and tutorial workspaces use pixi with committed locks.

use polyorch_config::Config;
use std::fs;
use std::path::PathBuf;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn parse_toml(path: &std::path::Path) -> toml::Value {
    toml::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn default_root_and_tutorial_configs_use_pixi_with_committed_locks() {
    let root = repo();
    let root_cfg = Config::load(&root.join("polyorch.toml")).unwrap();
    let root_env = &root_cfg.env["dev"];
    assert_eq!(root_env.provider, "pixi");
    assert_eq!(root_env.manifest.as_deref(), Some("pixi.toml"));
    assert_eq!(root_env.lockfile.as_deref(), Some("pixi.lock"));
    assert_eq!(root_env.environment.as_deref(), Some("default"));
    assert_eq!(root_cfg.defaults.env.as_deref(), Some("dev"));
    assert_eq!(
        root_cfg
            .resolve_target_bindings(&root_cfg.targets["self"])
            .unwrap()
            .0,
        "dev"
    );
    let root_pixi = parse_toml(&root.join("pixi.toml"));
    let root_deps = root_pixi["dependencies"].as_table().unwrap();
    assert_eq!(root_deps["rust"].as_str(), Some("==1.100.1"));
    assert!(root_deps.contains_key("c-compiler"));
    assert!(root_deps.contains_key("binutils"));
    let root_lock = fs::read_to_string(root.join("pixi.lock")).unwrap();
    assert!(!root_lock.trim().is_empty());
    assert!(root_lock.starts_with("version:"), "{root_lock:.60}");
    assert!(root_lock.contains("environments:"));
    assert!(root_lock.contains("rust-1.100.1"));
    assert!(root_lock.contains("binutils"));

    let tutorial = root.join("examples/tutorial");
    let tut_cfg = Config::load(&tutorial.join("polyorch.toml")).unwrap();
    let tut_env = &tut_cfg.env["dev"];
    assert_eq!(tut_env.provider, "pixi");
    assert_eq!(tut_env.manifest.as_deref(), Some("pixi.toml"));
    assert_eq!(tut_env.lockfile.as_deref(), Some("pixi.lock"));
    assert_eq!(tut_env.environment.as_deref(), Some("default"));
    assert_eq!(tut_cfg.defaults.env.as_deref(), Some("dev"));
    for id in ["cpp", "rust", "dotnet", "python", "node_js", "node_ts"] {
        assert_eq!(
            tut_cfg
                .resolve_target_bindings(&tut_cfg.targets[id])
                .unwrap()
                .0,
            "dev",
            "target {id} must resolve env dev"
        );
    }
    let tut_pixi = parse_toml(&tutorial.join("pixi.toml"));
    let tut_deps = tut_pixi["dependencies"].as_table().unwrap();
    for dep in [
        "cmake",
        "ninja",
        "c-compiler",
        "cxx-compiler",
        "binutils",
        "rust",
        "python",
        "uv",
        "nodejs",
        "pnpm",
        "dotnet-sdk",
    ] {
        assert!(
            tut_deps.contains_key(dep),
            "missing tutorial dependency {dep}"
        );
    }
    assert_eq!(tut_deps["rust"].as_str(), Some("==1.100.1"));
    assert_eq!(tut_deps["dotnet-sdk"].as_str(), Some("8.*"));
    let tut_lock = fs::read_to_string(tutorial.join("pixi.lock")).unwrap();
    assert!(!tut_lock.trim().is_empty());
    assert!(tut_lock.starts_with("version:"), "{tut_lock:.60}");
    assert!(tut_lock.contains("environments:"));
    for needle in [
        "cmake-",
        "ninja-",
        "rust-1.100.1",
        "dotnet-sdk-8.",
        "nodejs-",
        "pnpm-",
        "uv-",
        "binutils-",
    ] {
        assert!(
            tut_lock.contains(needle),
            "missing {needle} in tutorial lock"
        );
    }
    let presets: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(tutorial.join("cpp/CMakePresets.json")).unwrap())
            .unwrap();
    assert_eq!(
        presets["configurePresets"][0]["generator"],
        serde_json::json!("Ninja")
    );
}
