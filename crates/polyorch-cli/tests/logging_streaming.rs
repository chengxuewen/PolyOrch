//! F2 live `taskLog` streaming contracts for external command adapters,
//! run.rs framing/redaction/limits, cancellation/timeout flush, and
//! exactly-once emission.

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

const LIVE_LINE_LIMIT: usize = 64 * 1024;

struct TempWs {
    path: PathBuf,
}

impl TempWs {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "polyorch-log-stream-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempWs {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_polyorch")
}

fn base_config() -> String {
    r#"[workspace]
name = "log-stream"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "system"
exec = "host"

[env.system]
provider = "system"

[exec.host]
provider = "host"
"#
    .to_string()
}

fn write_process_ws(tag: &str, script: &str, manifest_extra: &str, config_extra: &str) -> TempWs {
    let ws = TempWs::new(tag);
    fs::write(
        ws.path.join("polyorch.toml"),
        format!(
            "{}\n[targets.tool]\nadapter = \"process\"\nmanifest = \"tool.toml\"\n{}\n",
            base_config(),
            config_extra
        ),
    )
    .unwrap();
    fs::write(
        ws.path.join("tool.toml"),
        format!(
            "[build]\ncommand = [\"/bin/sh\", \"-c\", '{}']\noutputs = []\n{}\n",
            script, manifest_extra
        ),
    )
    .unwrap();
    ws
}

fn write_script_ws(tag: &str, js: &str) -> TempWs {
    let ws = TempWs::new(tag);
    fs::create_dir_all(ws.path.join("tools")).unwrap();
    fs::write(ws.path.join("tools/log.js"), js).unwrap();
    fs::write(
        ws.path.join("polyorch.toml"),
        format!(
            "{}\n[tasks.script]\nkind = \"exec\"\nscript = \"tools/log.js\"\nruntime = \"js\"\nsecrets = [\"TOKEN\"]\n",
            base_config()
        ),
    )
    .unwrap();
    ws
}

fn child_command(ws: &Path, args: &[&str], envs: &[(&str, &str)]) -> Command {
    let mut cmd = Command::new(binary());
    let path = format!(
        "{}:/usr/bin:/bin",
        std::env::var("PATH").unwrap_or_default()
    );
    cmd.current_dir(ws)
        .args(args)
        .env("PATH", path)
        .env(
            "HOME",
            std::env::var("HOME").unwrap_or_else(|_| "/tmp".into()),
        )
        .env("POLYORCH_CACHE_DIR", ws.join(".cache-polyorch"))
        .env_remove("POLYORCH_DEV_SOURCE")
        .env_remove("CI");
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd
}

fn run(ws: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    child_command(ws, args, envs).output().unwrap()
}

fn parse_events(stdout: &[u8]) -> Vec<Value> {
    let text = String::from_utf8_lossy(stdout);
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            assert!(!line.contains('\u{1b}'), "raw ESC in NDJSON: {line:?}");
            serde_json::from_str::<Value>(line)
                .unwrap_or_else(|error| panic!("invalid NDJSON line {line:?}: {error}"))
        })
        .collect()
}

fn task_logs(events: &[Value], task_id: &str, stream: &str) -> Vec<String> {
    events
        .iter()
        .filter(|event| {
            event["type"] == "taskLog" && event["taskId"] == task_id && event["stream"] == stream
        })
        .map(|event| event["text"].as_str().unwrap_or("").to_string())
        .collect()
}

fn concat(logs: &[String]) -> String {
    logs.concat()
}

fn run_dir(ws: &Path, events: &[Value]) -> PathBuf {
    let terminal = events.last().expect("terminal event");
    assert_eq!(terminal["type"], "runFinished");
    ws.join(terminal["runDir"].as_str().expect("runDir"))
}

fn tool_log_paths(events: &[Value], task_id: &str) -> (PathBuf, PathBuf) {
    let finished = events
        .iter()
        .rev()
        .find(|event| event["type"] == "taskFinished" && event["taskId"] == task_id)
        .unwrap_or_else(|| panic!("missing taskFinished for {task_id}"));
    let paths = finished["logPaths"].as_array().expect("logPaths");
    let mut stdout = None;
    let mut stderr = None;
    for path in paths.iter().filter_map(Value::as_str) {
        if path.ends_with(".stdout.log") {
            stdout = Some(PathBuf::from(path));
        } else if path.ends_with(".stderr.log") {
            stderr = Some(PathBuf::from(path));
        }
    }
    (stdout.expect("stdout log"), stderr.expect("stderr log"))
}

fn assert_live_matches_log_files(ws: &Path, events: &[Value], task_id: &str) {
    let (stdout_rel, stderr_rel) = tool_log_paths(events, task_id);
    let stdout_file = fs::read_to_string(ws.join(&stdout_rel)).unwrap();
    let stderr_file = fs::read_to_string(ws.join(&stderr_rel)).unwrap();
    assert_eq!(
        concat(&task_logs(events, task_id, "stdout")),
        stdout_file,
        "live stdout must match redacted stdout log file"
    );
    assert_eq!(
        concat(&task_logs(events, task_id, "stderr")),
        stderr_file,
        "live stderr must match redacted stderr log file"
    );
}

fn assert_no_secret(ws: &Path, events: &[Value], secret: &str) {
    let raw = serde_json::to_string(events).unwrap();
    assert!(!raw.contains(secret), "secret leaked into events: {raw}");
    let dir = run_dir(ws, events);
    for entry in fs::read_dir(&dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_file() {
            let text = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
            assert!(
                !text.contains(secret),
                "secret leaked into {}",
                path.display()
            );
        }
    }
}

fn spawn_streaming(ws: &Path, args: &[&str], envs: &[(&str, &str)]) -> (Child, Receiver<String>) {
    let mut child = child_command(ws, args, envs)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    (child, rx)
}

fn recv_line(rx: &Receiver<String>, child: &mut Child, timeout: Duration) -> Option<String> {
    match rx.recv_timeout(timeout) {
        Ok(line) => Some(line),
        Err(RecvTimeoutError::Disconnected) => None,
        Err(RecvTimeoutError::Timeout) => {
            let _ = child.kill();
            panic!("timed out waiting for NDJSON line");
        }
    }
}

#[test]
fn cli_live_tasklog_first_chunk_arrives_before_child_exit() {
    let ws = write_process_ws(
        "first-chunk",
        "printf \"first-line\\n\"; while [ ! -f go.flag ]; do /bin/sleep 0.01; done; printf \"second-line\\n\"",
        "",
        "",
    );
    let (mut child, rx) = spawn_streaming(&ws.path, &["build", "target:tool", "--json"], &[]);
    let mut events = Vec::new();
    let mut saw_first = false;
    while let Some(line) = recv_line(&rx, &mut child, Duration::from_secs(15)) {
        if line.trim().is_empty() {
            continue;
        }
        let event: Value = serde_json::from_str(&line).unwrap();
        if event["type"] == "taskLog" && event["text"].as_str().unwrap_or("").contains("first-line")
        {
            assert!(
                child.try_wait().unwrap().is_none(),
                "taskLog arrived only after child exit"
            );
            fs::write(ws.path.join("go.flag"), b"go").unwrap();
            saw_first = true;
            events.push(event);
            break;
        }
        events.push(event);
    }
    assert!(saw_first, "never observed first taskLog: {events:?}");
    let deadline = Instant::now() + Duration::from_secs(15);
    while let Some(line) = recv_line(&rx, &mut child, Duration::from_secs(15)) {
        if !line.trim().is_empty() {
            events.push(serde_json::from_str(&line).unwrap());
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("stream did not finish");
        }
    }
    let status = child.wait().unwrap();
    assert!(status.success());
    assert!(concat(&task_logs(&events, "tool", "stdout")).contains("second-line"));
    assert_live_matches_log_files(&ws.path, &events, "tool");
    let first_index = events
        .iter()
        .position(|e| {
            e["type"] == "taskLog" && e["text"].as_str().unwrap_or("").contains("first-line")
        })
        .unwrap();
    let finish_index = events
        .iter()
        .position(|e| e["type"] == "taskFinished" && e["taskId"] == "tool")
        .unwrap();
    assert!(first_index < finish_index, "{events:?}");
}

#[test]
fn live_tasklog_preserves_redaction_across_chunk_boundaries() {
    let ws = write_process_ws(
        "redact-chunks",
        "printf \"prefix sup\"; /bin/sleep 0.15; printf \"ersecret suffix\\n\"",
        "secrets = [\"TOKEN\"]",
        "",
    );
    let out = run(
        &ws.path,
        &["build", "target:tool", "--json"],
        &[("TOKEN", "supersecret")],
    );
    assert_eq!(out.status.code(), Some(0));
    let events = parse_events(&out.stdout);
    let stdout = concat(&task_logs(&events, "tool", "stdout"));
    assert_eq!(stdout, "prefix <redacted:TOKEN> suffix\n");
    assert!(!stdout.contains("supersecret"));
    assert_no_secret(&ws.path, &events, "supersecret");
    assert_live_matches_log_files(&ws.path, &events, "tool");
}

#[test]
fn live_tasklog_redaction_finish_flushes_retained_suffix_at_eof() {
    let ws = write_process_ws(
        "redact-finish",
        "printf \"tail sup\"",
        "secrets = [\"TOKEN\"]",
        "",
    );
    let out = run(
        &ws.path,
        &["build", "target:tool", "--json"],
        &[("TOKEN", "supersecret")],
    );
    assert_eq!(out.status.code(), Some(0));
    let events = parse_events(&out.stdout);
    let stdout = concat(&task_logs(&events, "tool", "stdout"));
    assert_eq!(stdout, "tail sup");
    assert_no_secret(&ws.path, &events, "supersecret");
    assert_live_matches_log_files(&ws.path, &events, "tool");
}

#[test]
fn live_tasklog_reassembles_lines_and_bounds_truncation() {
    let ws = write_process_ws(
        "lines-truncation",
        "printf \"part1\"; /bin/sleep 0.15; printf -- \"-part2\\nline2\\n\"; i=0; while [ $i -lt 70000 ]; do printf x; i=$((i+1)); done; printf \"\\nafter\\n\"",
        "",
        "",
    );
    let out = run(&ws.path, &["build", "target:tool", "--json"], &[]);
    assert_eq!(out.status.code(), Some(0));
    let events = parse_events(&out.stdout);
    let chunks = task_logs(&events, "tool", "stdout");
    for chunk in &chunks {
        assert!(
            chunk.len() <= LIVE_LINE_LIMIT + 64,
            "live taskLog chunk exceeded line bound: {} bytes",
            chunk.len()
        );
        assert!(
            chunk.ends_with('\n') || chunk == chunks.last().unwrap(),
            "split line emitted without a trailing newline: {chunk:?}"
        );
    }
    let stdout = concat(&chunks);
    assert!(stdout.contains("part1-part2\n"), "{stdout:?}");
    assert!(stdout.contains("line2\n"), "{stdout:?}");
    assert!(
        stdout.contains("<truncated>\n"),
        "missing truncation marker"
    );
    assert!(stdout.contains("after\n"), "post-truncation line lost");
    let (stdout_rel, _) = tool_log_paths(&events, "tool");
    let full = fs::read_to_string(ws.path.join(stdout_rel)).unwrap();
    assert!(
        full.contains(&"x".repeat(70000)),
        "log file lost full output"
    );
    assert!(full.contains("part1-part2\nline2\n"));
}

#[test]
fn live_tasklog_failure_preserves_full_detail_and_log_file() {
    let ws = write_process_ws(
        "failure-detail",
        "printf \"stdout-before-fail\\n\"; printf \"stderr-before-fail\\n\" >&2; exit 7",
        "",
        "",
    );
    let out = run(&ws.path, &["build", "target:tool", "--json"], &[]);
    assert_eq!(out.status.code(), Some(1));
    let events = parse_events(&out.stdout);
    let stdout = concat(&task_logs(&events, "tool", "stdout"));
    let stderr = concat(&task_logs(&events, "tool", "stderr"));
    assert!(stdout.contains("stdout-before-fail\n"));
    assert!(stderr.contains("stderr-before-fail\n"));
    let diagnostic = events
        .iter()
        .find(|event| event["type"] == "taskDiagnostic" && event["taskId"] == "tool")
        .expect("failure diagnostic");
    let detail = &diagnostic["diagnostic"]["detail"];
    assert!(
        detail["stdout"]
            .as_str()
            .unwrap_or("")
            .contains("stdout-before-fail"),
        "failure detail missing stdout: {diagnostic}"
    );
    assert!(
        detail["stderr"]
            .as_str()
            .unwrap_or("")
            .contains("stderr-before-fail"),
        "failure detail missing stderr: {diagnostic}"
    );
    assert_live_matches_log_files(&ws.path, &events, "tool");
    let finished = events
        .iter()
        .find(|event| event["type"] == "taskFinished" && event["taskId"] == "tool")
        .unwrap();
    assert_eq!(finished["status"], "failed");
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn live_tasklog_success_log_files_and_provenance_match_full_output() {
    let ws = write_process_ws(
        "success-files",
        "printf \"out-line\\n\"; printf \"err-line\\n\" >&2; printf \"out-two\\n\"",
        "secrets = [\"TOKEN\"]",
        "",
    );
    let out = run(
        &ws.path,
        &["build", "target:tool", "--json"],
        &[("TOKEN", "supersecret")],
    );
    assert_eq!(out.status.code(), Some(0));
    let events = parse_events(&out.stdout);
    assert_eq!(
        concat(&task_logs(&events, "tool", "stdout")),
        "out-line\nout-two\n"
    );
    assert_eq!(concat(&task_logs(&events, "tool", "stderr")), "err-line\n");
    assert_live_matches_log_files(&ws.path, &events, "tool");
    let dir = run_dir(&ws.path, &events);
    let provenance: Value =
        serde_json::from_str(&fs::read_to_string(dir.join("provenance.json")).unwrap()).unwrap();
    let tasks = provenance["tasks"].as_array().expect("provenance tasks");
    assert!(tasks.iter().any(|task| task["taskId"] == "tool"));
    assert_no_secret(&ws.path, &events, "supersecret");
    assert!(!fs::read_to_string(dir.join("provenance.json"))
        .unwrap()
        .contains("supersecret"));
}

#[test]
fn live_tasklog_cancel_timeout_flushes_partial_and_orders() {
    // Cancellation: partial line is flushed before taskFinished.
    let ws = write_process_ws(
        "cancel-partial",
        "printf \"partial-cancel\"; echo ready > started.flag; /bin/sleep 30",
        "",
        "",
    );
    let (mut child, rx) = spawn_streaming(&ws.path, &["build", "target:tool", "--json"], &[]);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ws.path.join("started.flag").exists() {
        assert!(Instant::now() < deadline, "tool never started");
        thread::sleep(Duration::from_millis(10));
    }
    let pid = child.id() as i32;
    unsafe {
        libc::kill(pid, libc::SIGINT);
    }
    let mut events = Vec::new();
    while let Some(line) = recv_line(&rx, &mut child, Duration::from_secs(15)) {
        if !line.trim().is_empty() {
            events.push(serde_json::from_str::<Value>(&line).unwrap());
        }
    }
    let status = child.wait().unwrap();
    assert_ne!(status.code(), Some(0));
    let stdout = concat(&task_logs(&events, "tool", "stdout"));
    assert_eq!(stdout, "partial-cancel");
    let log_index = events
        .iter()
        .position(|e| {
            e["type"] == "taskLog"
                && e["taskId"] == "tool"
                && e["text"].as_str().unwrap_or("").contains("partial-cancel")
        })
        .expect("partial taskLog missing");
    let finish_index = events
        .iter()
        .position(|e| e["type"] == "taskFinished" && e["taskId"] == "tool")
        .expect("taskFinished missing");
    assert!(
        log_index < finish_index,
        "partial log must precede taskFinished"
    );
    assert_eq!(events[finish_index]["status"], "cancelled");

    // Timeout: partial line is flushed and task finishes timed_out.
    let ws = write_process_ws(
        "timeout-partial",
        "printf \"partial-timeout\"; /bin/sleep 30",
        "",
        "[targets.tool.actions.build]\ntimeout = \"200ms\"",
    );
    let out = run(&ws.path, &["build", "target:tool", "--json"], &[]);
    assert_ne!(out.status.code(), Some(0));
    let events = parse_events(&out.stdout);
    assert_eq!(
        concat(&task_logs(&events, "tool", "stdout")),
        "partial-timeout"
    );
    let finished = events
        .iter()
        .find(|e| e["type"] == "taskFinished" && e["taskId"] == "tool")
        .unwrap();
    assert_eq!(finished["status"], "timed_out", "{finished}");
}

#[test]
fn live_tasklog_no_duplicate_final_emission() {
    let ws = write_process_ws(
        "no-duplicate",
        "printf \"only-once\\n\"; printf \"err-once\\n\" >&2",
        "",
        "",
    );
    let out = run(&ws.path, &["build", "target:tool", "--json"], &[]);
    assert_eq!(out.status.code(), Some(0));
    let events = parse_events(&out.stdout);
    assert_eq!(task_logs(&events, "tool", "stdout"), vec!["only-once\n"]);
    assert_eq!(task_logs(&events, "tool", "stderr"), vec!["err-once\n"]);
    assert_live_matches_log_files(&ws.path, &events, "tool");
}

#[test]
fn live_tasklog_zero_output_and_failure_before_output_no_missing_or_duplicate() {
    let ws = write_process_ws("zero-output", "exit 0", "", "");
    let out = run(&ws.path, &["build", "target:tool", "--json"], &[]);
    assert_eq!(out.status.code(), Some(0));
    let events = parse_events(&out.stdout);
    assert!(task_logs(&events, "tool", "stdout").is_empty());
    assert!(task_logs(&events, "tool", "stderr").is_empty());
    assert_eq!(
        events
            .iter()
            .filter(|e| e["type"] == "taskFinished" && e["taskId"] == "tool")
            .count(),
        1
    );
    assert_live_matches_log_files(&ws.path, &events, "tool");

    let ws = write_process_ws("fail-before-output", "exit 5", "", "");
    let out = run(&ws.path, &["build", "target:tool", "--json"], &[]);
    assert_eq!(out.status.code(), Some(1));
    let events = parse_events(&out.stdout);
    assert!(task_logs(&events, "tool", "stdout").is_empty());
    assert!(task_logs(&events, "tool", "stderr").is_empty());
    assert_eq!(
        events
            .iter()
            .filter(|e| e["type"] == "taskDiagnostic" && e["taskId"] == "tool")
            .count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| e["type"] == "taskFinished" && e["taskId"] == "tool")
            .count(),
        1
    );
    assert_eq!(
        events.iter().filter(|e| e["type"] == "runFinished").count(),
        1
    );
}

#[test]
fn live_tasklog_high_volume_no_event_loss_under_channel_backpressure() {
    let ws = write_process_ws(
        "high-volume",
        "i=0; while [ $i -lt 2000 ]; do printf \"hv-%s\\n\" \"$i\"; i=$((i+1)); done",
        "",
        "",
    );
    let out = run(&ws.path, &["build", "target:tool", "--json"], &[]);
    assert_eq!(out.status.code(), Some(0));
    let events = parse_events(&out.stdout);
    let chunks = task_logs(&events, "tool", "stdout");
    assert_eq!(chunks.len(), 2000, "unexpected taskLog event count");
    for (index, chunk) in chunks.iter().enumerate() {
        assert_eq!(chunk, &format!("hv-{index}\n"), "out-of-order or lost line");
    }
    assert_eq!(
        events
            .iter()
            .filter(|e| e["type"] == "taskStarted" && e["taskId"] == "tool")
            .count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| e["type"] == "taskFinished" && e["taskId"] == "tool")
            .count(),
        1
    );
    assert_eq!(
        events.iter().filter(|e| e["type"] == "runFinished").count(),
        1
    );
    assert_live_matches_log_files(&ws.path, &events, "tool");
}

#[test]
fn quickjs_script_task_output_stays_end_of_task_and_redacted() {
    let ws = write_script_ws(
        "script-boundary",
        "polyorch.log('script-line-1'); polyorch.log('script-token=' + polyorch.task.env.TOKEN);\n",
    );
    let out = run(
        &ws.path,
        &["run", "task:script", "--json"],
        &[("TOKEN", "supersecret")],
    );
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let events = parse_events(&out.stdout);
    let logs = task_logs(&events, "script", "stdout");
    assert_eq!(
        logs.len(),
        1,
        "QuickJS script must stay one end-of-task log chunk: {logs:?}"
    );
    let text = &logs[0];
    assert!(text.contains("script-line-1"));
    assert!(text.contains("<redacted:TOKEN>"));
    assert!(!text.contains("supersecret"));
    let log_index = events
        .iter()
        .position(|e| e["type"] == "taskLog" && e["taskId"] == "script")
        .unwrap();
    let finish_index = events
        .iter()
        .position(|e| e["type"] == "taskFinished" && e["taskId"] == "script")
        .unwrap();
    assert!(log_index < finish_index);
    assert_no_secret(&ws.path, &events, "supersecret");
    assert_live_matches_log_files(&ws.path, &events, "script");
}

fn canonicalize_task_logs(events: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut logs: BTreeMap<(String, String), Vec<Value>> = BTreeMap::new();
    for event in events {
        if event["type"] == "taskLog" {
            let task = event["taskId"].as_str().unwrap_or("").to_string();
            let stream = event["stream"].as_str().unwrap_or("").to_string();
            logs.entry((task, stream)).or_default().push(event.clone());
        } else {
            out.push(event.clone());
        }
    }
    // Append canonical taskLog rows sorted by task id then stream with stdout first.
    let mut keys: Vec<(String, String)> = logs.keys().cloned().collect();
    keys.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| match (a.1.as_str(), b.1.as_str()) {
                ("stdout", "stderr") => std::cmp::Ordering::Less,
                ("stderr", "stdout") => std::cmp::Ordering::Greater,
                _ => a.1.cmp(&b.1),
            })
    });
    for key in keys {
        out.extend(logs.remove(&key).unwrap());
    }
    out
}

#[test]
fn live_tasklog_stdout_stderr_order_contract_and_golden_normalization() {
    let ws = write_process_ws(
        "stdout-stderr-order",
        "printf \"out-1\\n\"; printf \"err-1\\n\" >&2; printf \"out-2\\n\"; printf \"err-2\\n\" >&2",
        "",
        "",
    );
    let out = run(&ws.path, &["build", "target:tool", "--json"], &[]);
    assert_eq!(out.status.code(), Some(0));
    let events = parse_events(&out.stdout);
    assert_eq!(
        task_logs(&events, "tool", "stdout"),
        vec!["out-1\n".to_string(), "out-2\n".to_string()]
    );
    assert_eq!(
        task_logs(&events, "tool", "stderr"),
        vec!["err-1\n".to_string(), "err-2\n".to_string()]
    );
    assert_live_matches_log_files(&ws.path, &events, "tool");

    let swapped = vec![
        json!({"type":"taskStarted","taskId":"tool","seq":1}),
        json!({"type":"taskLog","taskId":"tool","stream":"stderr","text":"err-1\n","seq":2}),
        json!({"type":"taskLog","taskId":"tool","stream":"stdout","text":"out-1\n","seq":3}),
        json!({"type":"taskLog","taskId":"tool","stream":"stderr","text":"err-2\n","seq":4}),
        json!({"type":"taskLog","taskId":"tool","stream":"stdout","text":"out-2\n","seq":5}),
        json!({"type":"taskFinished","taskId":"tool","seq":6}),
    ];
    let original = vec![
        json!({"type":"taskStarted","taskId":"tool","seq":1}),
        json!({"type":"taskLog","taskId":"tool","stream":"stdout","text":"out-1\n","seq":2}),
        json!({"type":"taskLog","taskId":"tool","stream":"stderr","text":"err-1\n","seq":3}),
        json!({"type":"taskLog","taskId":"tool","stream":"stdout","text":"out-2\n","seq":4}),
        json!({"type":"taskLog","taskId":"tool","stream":"stderr","text":"err-2\n","seq":5}),
        json!({"type":"taskFinished","taskId":"tool","seq":6}),
    ];
    let strip_seq = |events: Vec<Value>| -> Vec<Value> {
        events
            .into_iter()
            .map(|mut event| {
                if let Some(map) = event.as_object_mut() {
                    map.remove("seq");
                }
                event
            })
            .collect()
    };
    assert_eq!(
        strip_seq(canonicalize_task_logs(&original)),
        strip_seq(canonicalize_task_logs(&swapped)),
        "canonical grouping must make cross-stream arrival order non-semantic"
    );
}
