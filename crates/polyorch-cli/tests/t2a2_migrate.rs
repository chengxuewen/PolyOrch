//! T2A2-9 explicit `polyorch migrate` contract scaffold: explicit invocation only,
//! no file writes/auto-edit, unknown/no-op migration refusal, version table contract.

use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_polyorch")
}

fn ws(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "polyorch-migrate-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("polyorch.toml"),
        "[workspace]\nname = \"migrate-ws\"\nschema = 1\npolyorch = \">=0.1,<0.2\"\n",
    )
    .unwrap();
    dir
}

fn run(dir: &PathBuf, args: &[&str]) -> (i32, Value) {
    let out = Command::new(binary())
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let value: Value = serde_json::from_str(text.trim()).unwrap_or_else(|e| {
        panic!(
            "invalid json {e}: {text}\nstderr={}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (out.status.code().unwrap_or(-1), value)
}

fn assert_no_edit(dir: &PathBuf, before: &[u8], entries: &[String]) {
    assert_eq!(fs::read(dir.join("polyorch.toml")).unwrap(), before);
    let mut after: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    after.sort();
    assert_eq!(after, entries);
    assert!(!dir.join(".polyorch").exists());
}

#[test]
fn migrate_refuses_noop_and_unknown_paths_without_editing_files() {
    let dir = ws("refuse");
    let before = fs::read(dir.join("polyorch.toml")).unwrap();
    let entries: Vec<String> = {
        let mut v: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    };
    for args in [
        vec!["migrate", "--json"],
        vec!["migrate", "--from", "1", "--to", "1", "--json"],
        vec!["migrate", "--from", "0", "--to", "1", "--json"],
        vec!["migrate", "--from", "1", "--to", "2", "--json"],
        vec!["migrate", "--to", "9", "--json"],
    ] {
        let (code, v) = run(&dir, &args);
        assert_eq!(code, 2, "{args:?}: {v}");
        assert_eq!(v["schemaVersion"], 1);
        assert_eq!(v["command"], "migrate");
        assert!(v["data"].is_null(), "{v}");
        assert_eq!(
            v["diagnostics"][0]["code"], "POLYORCH_CONFIG_MIGRATION_UNSUPPORTED",
            "{args:?}: {v}"
        );
        assert_eq!(
            v["diagnostics"][0]["detail"]["available"],
            serde_json::json!([])
        );
        assert_no_edit(&dir, &before, &entries);
    }

    // Unknown argument / bad version syntax is rejected as usage error without edits.
    let out = Command::new(binary())
        .current_dir(&dir)
        .args(["migrate", "--bogus", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert_no_edit(&dir, &before, &entries);

    // Explicit version dispatch table is empty in v1 and exposed by schema query.
    let (code, schema) = run(&dir, &["schema", "--json"]);
    assert_eq!(code, 0, "{schema}");
    assert_eq!(schema["data"]["versionTable"]["configSchema"], 1);
    assert_eq!(
        schema["data"]["versionTable"]["migrations"],
        serde_json::json!([])
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn migrate_envelope_validates_against_query_schema() {
    let dir = ws("schema");
    let (code, v) = run(&dir, &["migrate", "--json"]);
    assert_eq!(code, 2);
    let plan_json = dir.join("envelope.json");
    fs::write(&plan_json, serde_json::to_vec(&v).unwrap()).unwrap();
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let validated = Command::new("python3")
        .current_dir(&repo)
        .args([
            "-c",
            "import importlib.util,json,sys; s=importlib.util.spec_from_file_location('v','scripts/ci/validate-schemas.py'); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); schema=json.load(open('schemas/query.schema.json')); doc=json.load(open(sys.argv[1])); errs=m.validate(doc,schema); print(errs); sys.exit(1 if errs else 0)",
            plan_json.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        validated.status.success(),
        "migrate envelope violates query schema: {}",
        String::from_utf8_lossy(&validated.stdout)
    );
    let _ = fs::remove_dir_all(&dir);
}
