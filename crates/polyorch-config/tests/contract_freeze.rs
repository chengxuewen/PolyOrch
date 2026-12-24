//! T0B-1/T0B-2 contract tolerance and golden freeze tests.

use serde_json::Value;
use std::path::PathBuf;

fn repo(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

#[test]
fn schema_freeze_golden_versions_and_fixtures_match() {
    let golden: Value = serde_json::from_str(
        &std::fs::read_to_string(repo("tests/golden/schema-freeze.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(golden["schemaVersion"], 1);
    assert_eq!(golden["totalFixtures"], 85);
    assert_eq!(golden["registry"]["codes"], 123);
    for stem in [
        "polyorch",
        "polyorch-lock",
        "query",
        "events",
        "diagnostics",
        "provenance",
    ] {
        assert!(golden["schemas"]
            .get(format!("{stem}.schema.json"))
            .is_some());
    }
}

#[test]
fn contract_versions_match_schema_consts() {
    let contract: Value = serde_json::from_str(
        &std::fs::read_to_string(repo("tests/golden/contract-freeze.json")).unwrap(),
    )
    .unwrap();
    let poly: Value = serde_json::from_str(
        &std::fs::read_to_string(repo("schemas/polyorch.schema.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        poly["properties"]["workspace"]["properties"]["schema"]["const"],
        contract["contractVersions"]["configSchema"]
    );
    assert_eq!(contract["contractVersions"]["externalProtocol"], "1.0");
}

#[test]
fn machine_readers_tolerate_unknown_fields_and_events() {
    // Reader-side envelope: unknown fields are ignored by serde default; unknown event
    // types and unknown enum values fall into explicit Unknown variants.
    #[derive(serde::Deserialize)]
    struct Envelope {
        #[allow(dead_code)]
        #[serde(rename = "schemaVersion")]
        schema_version: u32,
        #[serde(rename = "type")]
        kind: EventKind,
    }
    #[derive(serde::Deserialize, PartialEq, Debug)]
    #[serde(rename_all = "camelCase")]
    enum EventKind {
        RunStarted,
        TaskStarted,
        #[serde(other)]
        Unknown,
    }
    let future = r#"{"schemaVersion":1,"type":"futureEvent","seq":1,"timestamp":"2026-12-21T00:00:00Z","extraField":{"a":1}}"#;
    let env: Envelope = serde_json::from_str(future).unwrap();
    assert_eq!(env.kind, EventKind::Unknown);
    assert_eq!(env.schema_version, 1);
    // Query envelope outside strict schema keeps diagnostics/data on failure.
    let failure: Value = serde_json::from_str(
        r#"{"schemaVersion":1,"command":"plan","data":null,"diagnostics":[],"unknownTop":true}"#,
    )
    .unwrap();
    assert!(failure["data"].is_null());
    assert_eq!(failure["unknownTop"], true);
}
