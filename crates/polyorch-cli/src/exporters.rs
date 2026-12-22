//! Additive CI exporters (SARIF 2.1.0 diagnostics, JUnit XML task results).
//! NDJSON events remain the canonical machine stream.

use std::fs;
use std::path::Path;

use polyorch_core::diag::{Diagnostic, Severity};
use serde_json::{json, Value};

use crate::util::now_rfc3339;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TaskRecord {
    pub task_id: String,
    pub kind: String,
    pub status: String,
    pub exit_code: i32,
    pub duration_ms: u64,
    pub message: Option<String>,
}

pub(crate) fn sarif_report(diagnostics: &[Diagnostic]) -> Value {
    let mut rules: Vec<String> = diagnostics
        .iter()
        .map(|d| d.code.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    rules.sort();
    let rule_values: Vec<Value> = rules
        .iter()
        .map(|code| {
            let summary = diagnostics
                .iter()
                .find(|d| &d.code == code)
                .map(|d| d.message.clone())
                .unwrap_or_else(|| code.clone());
            json!({
                "id": code,
                "name": code,
                "shortDescription": {"text": summary},
            })
        })
        .collect();
    let results: Vec<Value> = diagnostics
        .iter()
        .map(|d| {
            let level = match d.severity {
                Severity::Warning => "warning",
                Severity::Note | Severity::Help => "note",
                Severity::Error => "error",
            };
            let mut props = serde_json::Map::new();
            if let Some(help) = &d.help {
                props.insert("help".into(), json!(help));
            }
            if let Some(target) = &d.target {
                props.insert("target".into(), json!(target));
            }
            if let Some(task) = &d.task {
                props.insert("task".into(), json!(task));
            }
            if let Some(related) = &d.related {
                props.insert("related".into(), json!(related));
            }
            if let Some(detail) = &d.detail {
                props.insert("detail".into(), detail.clone());
            }
            let mut result = json!({
                "ruleId": d.code,
                "level": level,
                "message": {"text": d.message},
            });
            if !props.is_empty() {
                result["properties"] = Value::Object(props);
            }
            result
        })
        .collect();
    json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "PolyOrch",
                    "version": env!("CARGO_PKG_VERSION"),
                    "rules": rule_values,
                }
            },
            "results": results,
        }]
    })
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub(crate) fn junit_report(
    run_id: &str,
    command: &str,
    platform: &str,
    tasks: &[TaskRecord],
) -> String {
    let tests = tasks.len();
    let failures = tasks.iter().filter(|t| t.status == "failed").count();
    let skipped = tasks.iter().filter(|t| t.status == "skipped").count();
    let errors = tasks
        .iter()
        .filter(|t| t.status == "cancelled" || t.status == "timed_out")
        .count();
    let total_time: f64 = tasks.iter().map(|t| t.duration_ms as f64 / 1000.0).sum();
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(&format!(
        "<testsuites name=\"PolyOrch\" tests=\"{tests}\" failures=\"{failures}\" skipped=\"{skipped}\" errors=\"{errors}\" time=\"{total_time:.3}\" runId=\"{}\" platform=\"{}\">\n",
        xml_escape(run_id),
        xml_escape(platform)
    ));
    out.push_str(&format!(
        "  <testsuite name=\"{}\" tests=\"{tests}\" failures=\"{failures}\" skipped=\"{skipped}\" errors=\"{errors}\" timestamp=\"{}\">\n",
        xml_escape(command),
        xml_escape(&now_rfc3339())
    ));
    for task in tasks {
        let time = task.duration_ms as f64 / 1000.0;
        out.push_str(&format!(
            "    <testcase name=\"{}\" classname=\"{}\" time=\"{time:.3}\"",
            xml_escape(&task.task_id),
            xml_escape(&task.kind)
        ));
        let body = match task.status.as_str() {
            "failed" => Some(format!(
                "\n      <failure message=\"{}\" type=\"{}\" />\n    ",
                xml_escape(task.message.as_deref().unwrap_or("task failed")),
                xml_escape(&format!("POLYORCH_TASK_FAILED_EXIT_{}", task.exit_code))
            )),
            "cancelled" | "timed_out" => Some(format!(
                "\n      <error message=\"{}\" type=\"{}\" />\n    ",
                xml_escape(task.message.as_deref().unwrap_or("task did not complete")),
                xml_escape(&task.status)
            )),
            "skipped" => Some("\n      <skipped />\n    ".to_string()),
            _ => None,
        };
        match body {
            Some(inner) => {
                out.push('>');
                out.push_str(&inner);
                out.push_str("</testcase>\n");
            }
            None => out.push_str(" />\n"),
        }
    }
    out.push_str("  </testsuite>\n</testsuites>\n");
    out
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_run_exports(
    run_dir: &Path,
    diagnostics_format: Option<&str>,
    test_report: Option<&str>,
    run_id: &str,
    command: &str,
    platform: &str,
    diagnostics: &[Diagnostic],
    tasks: &[TaskRecord],
) {
    if diagnostics_format == Some("sarif") {
        let report = sarif_report(diagnostics);
        let mut text = serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".into());
        text.push('\n');
        if let Err(error) = polyorch_core::provenance::write_private_file(
            &run_dir.join("diagnostics.sarif"),
            text.as_bytes(),
        ) {
            eprintln!("polyorch: failed to write SARIF export: {error}");
        }
    }
    if test_report == Some("junit") {
        let report = junit_report(run_id, command, platform, tasks);
        if let Err(error) = polyorch_core::provenance::write_private_file(
            &run_dir.join("test-report.xml"),
            report.as_bytes(),
        ) {
            eprintln!("polyorch: failed to write JUnit export: {error}");
        }
    }
}

// Keep fs import referenced for future exporter file operations.
#[allow(dead_code)]
fn _fs_marker(_: &Path) -> std::io::Result<fs::Metadata> {
    fs::metadata("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diag(code: &str, severity: Severity, message: &str) -> Diagnostic {
        let mut d = Diagnostic::error(code, message);
        d.severity = severity;
        d
    }

    #[test]
    fn sarif_mapping_is_stable_and_keeps_unknown_detail_in_properties() {
        let mut one = diag("POLYORCH_TASK_FAILED", Severity::Error, "build failed");
        one.help = Some("inspect the log".into());
        one.target = Some("cpp".into());
        one.task = Some("build".into());
        one.related = Some(vec!["target:cpp".into()]);
        one.detail = Some(json!({"exitCode": 2, "extra": {"unknown": true}}));
        let two = diag(
            "POLYORCH_ADAPTER_CMAKE_BUILD_FAILED",
            Severity::Warning,
            "warn",
        );
        let report = sarif_report(&[one, two]);
        assert_eq!(report["version"], "2.1.0");
        assert_eq!(report["runs"][0]["tool"]["driver"]["name"], "PolyOrch");
        let rules = report["runs"][0]["tool"]["driver"]["rules"]
            .as_array()
            .unwrap();
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0]["id"], "POLYORCH_ADAPTER_CMAKE_BUILD_FAILED");
        assert_eq!(rules[1]["id"], "POLYORCH_TASK_FAILED");
        let results = report["runs"][0]["results"].as_array().unwrap();
        assert_eq!(results[0]["ruleId"], "POLYORCH_TASK_FAILED");
        assert_eq!(results[0]["level"], "error");
        assert_eq!(results[0]["message"]["text"], "build failed");
        assert_eq!(results[0]["properties"]["help"], "inspect the log");
        assert_eq!(results[0]["properties"]["target"], "cpp");
        assert_eq!(results[0]["properties"]["task"], "build");
        assert_eq!(results[0]["properties"]["detail"]["exitCode"], 2);
        assert_eq!(results[1]["level"], "warning");
        assert!(sarif_report(&[])
            .pointer("/runs/0/results")
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty());
    }

    #[test]
    fn junit_mapping_covers_success_failure_skip_cancel_timeout_and_escapes_xml() {
        let tasks = vec![
            TaskRecord {
                task_id: "ok".into(),
                kind: "exec".into(),
                status: "success".into(),
                exit_code: 0,
                duration_ms: 10,
                message: None,
            },
            TaskRecord {
                task_id: "bad<&>".into(),
                kind: "native".into(),
                status: "failed".into(),
                exit_code: 1,
                duration_ms: 25,
                message: Some("boom <&>".into()),
            },
            TaskRecord {
                task_id: "skip".into(),
                kind: "native".into(),
                status: "skipped".into(),
                exit_code: 0,
                duration_ms: 0,
                message: None,
            },
            TaskRecord {
                task_id: "cancel".into(),
                kind: "exec".into(),
                status: "cancelled".into(),
                exit_code: 1,
                duration_ms: 5,
                message: Some("cancelled".into()),
            },
            TaskRecord {
                task_id: "timeout".into(),
                kind: "exec".into(),
                status: "timed_out".into(),
                exit_code: 1,
                duration_ms: 20,
                message: Some("timed out".into()),
            },
        ];
        let xml = junit_report("r-1", "test", "linux-x64", &tasks);
        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"));
        assert!(xml.contains("tests=\"5\" failures=\"1\" skipped=\"1\" errors=\"2\""));
        assert!(xml.contains("name=\"bad&lt;&amp;&gt;\""));
        assert!(xml.contains("message=\"boom &lt;&amp;&gt;\""));
        assert!(xml.contains("<skipped />"));
        assert!(xml.contains("<error message=\"cancelled\" type=\"cancelled\" />"));
        assert!(xml.contains("<error message=\"timed out\" type=\"timed_out\" />"));
        assert!(xml.contains("<testcase name=\"ok\" classname=\"exec\" time=\"0.010\" />"));
        // Unknown task status falls through as successful without crashing.
        let unknown = vec![TaskRecord {
            task_id: "x".into(),
            kind: "exec".into(),
            status: "future".into(),
            exit_code: 0,
            duration_ms: 0,
            message: None,
        }];
        assert!(
            junit_report("r", "run", "linux-x64", &unknown).contains("tests=\"1\" failures=\"0\"")
        );
    }
}
