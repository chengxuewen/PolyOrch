//! Deterministic F1 log-shape contracts: inline links, no duplicate target
//! suffixes, line-mode one-event-per-line, and segment-based link spans.
//! Full-screen block indentation and hit regions are covered by the TUI unit
//! tests in `tui_fullscreen/tests.rs`.

use polyorch_core::event_log::{
    format_record, project_event, timestamp_token, LogLinkTarget, LogRecord,
};
use serde_json::{json, Value};

const TS: &str = "2026-12-27T12:27:15Z";

fn records(event: Value) -> Vec<LogRecord> {
    project_event(&event)
}

fn one(event: Value) -> LogRecord {
    let mut records = records(event);
    assert_eq!(records.len(), 1);
    records.remove(0)
}

fn line(record: &LogRecord) -> String {
    let rendered = format_record(record);
    let expected = format!(
        "{} {}",
        timestamp_token(record.timestamp.as_deref()),
        record.plain_text()
    );
    assert_eq!(rendered, expected, "line must be timestamp + segments only");
    rendered
}

#[test]
fn log_shape_artifact_task_run_finished_have_no_duplicate_target_labels() {
    let started = one(json!({
        "type":"taskStarted","timestamp":TS,"taskId":"cpp","kind":"native",
        "ref":"target:cpp#build","verb":"build"
    }));
    assert_eq!(
        line(&started),
        format!("{TS} task cpp#build start kind=native")
    );

    let log = one(json!({
        "type":"taskLog","timestamp":TS,"taskId":"cpp","stream":"stdout",
        "ref":"target:cpp#build","verb":"build","text":"hello"
    }));
    assert_eq!(line(&log), format!("{TS} log cpp stdout: hello"));

    let artifact = one(json!({
        "type":"taskArtifact","timestamp":TS,"taskId":"cpp","ref":"target:cpp#build","verb":"build",
        "artifact":{"id":"artifact:cpp/out","kind":"file","classification":"core-computed","locator":"dist/out"}
    }));
    assert_eq!(
        line(&artifact),
        format!("{TS} artifact cpp#build artifact:cpp/out")
    );

    let finished = one(json!({
        "type":"taskFinished","timestamp":TS,"taskId":"cpp","ref":"target:cpp#build","verb":"build",
        "status":"success","exitCode":0,"durationMs":3,
        "logPaths":[".polyorch/runs/r/logs/cpp-build.stdout.log",".polyorch/runs/r/logs/cpp-build.stderr.log"]
    }));
    assert_eq!(
        line(&finished),
        format!("{TS} task cpp#build success exit=0 duration=3  ↗ stdout  ↗ stderr")
    );

    let run = one(json!({
        "type":"runFinished","timestamp":TS,"status":"success","exitCode":0,"counts":{"tasks":1},
        "runDir":".polyorch/runs/r","provenancePath":".polyorch/runs/r/provenance.json","diagnostics":[]
    }));
    assert_eq!(
        line(&run),
        format!("{TS} run success exitCode=0 tasks=1  runDir  provenance")
    );

    for (record, forbidden) in [
        (&started, "↗ ref"),
        (&log, "↗ ref"),
        (&artifact, "↗ artifact"),
        (&finished, ".polyorch/runs/"),
        (&run, ".polyorch/runs/"),
    ] {
        let rendered = line(record);
        assert!(!rendered.contains(forbidden), "{rendered}");
        assert!(!rendered.contains("  ↗ ref"), "{rendered}");
        assert!(!rendered.contains("  ↗ artifact"), "{rendered}");
        assert!(!rendered.contains("  ↗ log "), "{rendered}");
    }
    let artifact_line = line(&artifact);
    assert_eq!(artifact_line.matches("artifact:cpp/out").count(), 1);
    let finished_line = line(&finished);
    assert_eq!(finished_line.matches("↗ stdout").count(), 1);
    assert_eq!(finished_line.matches("↗ stderr").count(), 1);
    let run_line = line(&run);
    assert_eq!(run_line.matches("runDir").count(), 1);
    assert_eq!(run_line.matches("provenance").count(), 1);
}

#[test]
fn log_shape_line_mode_remains_one_line_per_event_without_block_indent() {
    let events = [
        json!({"type":"taskStarted","timestamp":TS,"taskId":"a","kind":"native","ref":"target:a#build","verb":"build"}),
        json!({"type":"taskLog","timestamp":TS,"taskId":"a","stream":"stderr","text":"warn-a"}),
        json!({"type":"taskStarted","timestamp":TS,"taskId":"b","kind":"native","ref":"target:b#build","verb":"build"}),
        json!({"type":"taskLog","timestamp":TS,"taskId":"b","stream":"stdout","text":"out-b"}),
        json!({"type":"taskDiagnostic","timestamp":TS,"taskId":"a","diagnostic":{"code":"W","severity":"warning","message":"m"}}),
        json!({"type":"taskArtifact","timestamp":TS,"taskId":"a","artifact":{"id":"artifact:a/out","locator":"dist/out"}}),
        json!({"type":"taskFinished","timestamp":TS,"taskId":"a","status":"success","exitCode":0,"durationMs":1}),
        json!({"type":"taskFinished","timestamp":TS,"taskId":"b","status":"success","exitCode":0,"durationMs":1}),
        json!({"type":"runFinished","timestamp":TS,"status":"success","exitCode":0,"counts":{"tasks":2},"runDir":".polyorch/runs/r","provenancePath":".polyorch/runs/r/provenance.json","diagnostics":[]}),
    ];
    let mut lines = Vec::new();
    for event in events {
        for record in project_event(&event) {
            lines.push(line(&record));
        }
    }
    assert_eq!(lines.len(), 9);
    for rendered in &lines {
        assert_eq!(rendered.lines().count(), 1, "{rendered:?}");
        assert!(rendered.starts_with(&format!("{TS} ")), "{rendered:?}");
        assert!(
            !rendered.contains(['┌', '│', '├', '└']),
            "line mode must not include TUI block markers: {rendered:?}"
        );
    }
    assert!(lines[1].contains("log a stderr: warn-a"));
    assert!(lines[3].contains("log b stdout: out-b"));
}

#[test]
fn log_shape_task_blocks_preserve_event_order_and_parallel_task_ids() {
    // Line mode never reorders or groups events by task; the full-screen TUI
    // applies block indentation keyed by task id while preserving this order.
    let events = [
        json!({"type":"taskStarted","timestamp":TS,"taskId":"a","kind":"native","ref":"target:a#build","verb":"build"}),
        json!({"type":"taskStarted","timestamp":TS,"taskId":"b","kind":"native","ref":"target:b#build","verb":"build"}),
        json!({"type":"taskLog","timestamp":TS,"taskId":"a","stream":"stdout","text":"a1"}),
        json!({"type":"taskLog","timestamp":TS,"taskId":"b","stream":"stdout","text":"b1"}),
        json!({"type":"taskLog","timestamp":TS,"taskId":"a","stream":"stdout","text":"a2"}),
        json!({"type":"taskFinished","timestamp":TS,"taskId":"a","status":"success","exitCode":0,"durationMs":1}),
        json!({"type":"taskFinished","timestamp":TS,"taskId":"b","status":"success","exitCode":0,"durationMs":1}),
    ];
    let mut projected = Vec::new();
    for event in events {
        for record in project_event(&event) {
            projected.push((record.kind, record.task_id.clone(), line(&record)));
        }
    }
    let bodies: Vec<&str> = projected.iter().map(|(_, _, line)| line.as_str()).collect();
    assert!(bodies[0].ends_with("task a#build start kind=native"));
    assert!(bodies[1].ends_with("task b#build start kind=native"));
    assert!(bodies[2].ends_with("log a stdout: a1"));
    assert!(bodies[3].ends_with("log b stdout: b1"));
    assert!(bodies[4].ends_with("log a stdout: a2"));
    assert!(bodies[5].ends_with("task a success exit=0 duration=1"));
    assert!(bodies[6].ends_with("task b success exit=0 duration=1"));
    assert_eq!(projected[2].1.as_deref(), Some("a"));
    assert_eq!(projected[3].1.as_deref(), Some("b"));
    // Parallel interleaving must not be rewritten into contiguous task groups.
    let a_lines: Vec<usize> = projected
        .iter()
        .enumerate()
        .filter(|(_, (_, task, _))| task.as_deref() == Some("a"))
        .map(|(index, _)| index)
        .collect();
    assert_eq!(a_lines, vec![0, 2, 4, 5]);
}

#[test]
fn log_shape_inline_links_have_single_hit_region_per_segment() {
    let records = [
        one(
            json!({"type":"taskStarted","timestamp":TS,"taskId":"cpp","kind":"native","ref":"target:cpp#build","verb":"build"}),
        ),
        one(
            json!({"type":"taskArtifact","timestamp":TS,"taskId":"cpp","artifact":{"id":"artifact:cpp/out","kind":"file","classification":"core-computed","locator":"dist/out"}}),
        ),
        one(
            json!({"type":"taskDiagnostic","timestamp":TS,"taskId":"cpp","diagnostic":{"code":"D","severity":"error","message":"m","detail":{"location":{"path":"src/main.cpp","line":4,"column":9}}}}),
        ),
        one(
            json!({"type":"taskFinished","timestamp":TS,"taskId":"cpp","status":"success","exitCode":0,"durationMs":1,"logPaths":[".polyorch/runs/r/logs/cpp.stdout.log"]}),
        ),
        one(
            json!({"type":"runFinished","timestamp":TS,"status":"success","exitCode":0,"counts":{"tasks":1},"runDir":".polyorch/runs/r","provenancePath":".polyorch/runs/r/provenance.json","diagnostics":[]}),
        ),
        one(
            json!({"type":"taskLog","timestamp":TS,"taskId":"cpp","stream":"stdout","text":"src/main.cpp:4:9 is plain output"}),
        ),
    ];
    for record in &records {
        let linked_segments: Vec<_> = record
            .segments
            .iter()
            .enumerate()
            .filter_map(|(index, segment)| {
                segment
                    .link
                    .as_ref()
                    .map(|link| (index, &segment.text, link))
            })
            .collect();
        assert_eq!(linked_segments.len(), record.links().len());
        for (index, text, link) in &linked_segments {
            assert_eq!(*text, &link.label, "segment {index} is the hit token");
            assert!(
                record
                    .segments
                    .iter()
                    .enumerate()
                    .filter(|(other, segment)| *other != *index
                        && segment.link.as_ref().is_some_and(|candidate| {
                            candidate.kind == link.kind && candidate.target == link.target
                        }))
                    .count()
                    == 0,
                "link target must appear in a single structured segment"
            );
        }
        if record.kind == polyorch_core::event_log::LogKind::TaskLog {
            assert!(
                record.links().is_empty(),
                "plain task output must never synthesize links by substring"
            );
            assert!(!line(record).contains("↗"));
        }
    }
    let diagnostic = &records[2];
    let code = diagnostic
        .links()
        .into_iter()
        .find(|link| matches!(link.target, LogLinkTarget::Code { .. }))
        .expect("code link");
    assert_eq!(code.label, "src/main.cpp:4:9");
    let artifact = &records[1];
    assert!(matches!(
        artifact.links()[0].target,
        LogLinkTarget::Artifact { .. }
    ));
}
