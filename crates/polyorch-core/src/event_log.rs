//! Shared event-to-log presentation projection.
//!
//! Machine events (`events.schema.json`) stay the single structured contract.
//! This module derives severity, tone, stream, timestamp display and trusted
//! link metadata without guessing from text substrings.

use crate::diag::Severity;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogSeverity {
    Error,
    Warning,
    Note,
    Help,
    Success,
    Info,
}

impl LogSeverity {
    pub fn from_diag(severity: Severity) -> Self {
        match severity {
            Severity::Error => LogSeverity::Error,
            Severity::Warning => LogSeverity::Warning,
            Severity::Note => LogSeverity::Note,
            Severity::Help => LogSeverity::Help,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            LogSeverity::Error => "error",
            LogSeverity::Warning => "warning",
            LogSeverity::Note => "note",
            LogSeverity::Help => "help",
            LogSeverity::Success => "success",
            LogSeverity::Info => "info",
        }
    }

    fn parse_diag(text: &str) -> Option<Self> {
        match text {
            "error" => Some(LogSeverity::Error),
            "warning" => Some(LogSeverity::Warning),
            "note" => Some(LogSeverity::Note),
            "help" => Some(LogSeverity::Help),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogTone {
    Error,
    Warning,
    Success,
    Normal,
}

impl LogSeverity {
    pub fn tone(self) -> LogTone {
        match self {
            LogSeverity::Error => LogTone::Error,
            LogSeverity::Warning => LogTone::Warning,
            LogSeverity::Success => LogTone::Success,
            LogSeverity::Note | LogSeverity::Help | LogSeverity::Info => LogTone::Normal,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogKind {
    RunStarted,
    TaskStarted,
    TaskLog,
    TaskDiagnostic,
    TaskArtifact,
    TaskFinished,
    RunFinished,
    Raw,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogStream {
    Stdout,
    Stderr,
    None,
}

impl LogStream {
    pub fn as_str(self) -> &'static str {
        match self {
            LogStream::Stdout => "stdout",
            LogStream::Stderr => "stderr",
            LogStream::None => "-",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLinkKind {
    Ref,
    Artifact,
    Log,
    Run,
    Provenance,
    Code,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogLinkTarget {
    Ref {
        selector: String,
        verb: Option<String>,
    },
    Artifact {
        rel: String,
    },
    Log {
        rel: String,
    },
    Run {
        rel: String,
    },
    Provenance {
        rel: String,
    },
    Code {
        path: String,
        line: u32,
        column: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLink {
    pub kind: LogLinkKind,
    pub label: String,
    pub target: LogLinkTarget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogSegment {
    pub text: String,
    pub link: Option<LogLink>,
}

impl LogSegment {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            link: None,
        }
    }

    pub fn linked(link: LogLink) -> Self {
        Self {
            text: link.label.clone(),
            link: Some(link),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogRecord {
    pub kind: LogKind,
    pub severity: LogSeverity,
    pub tone: LogTone,
    pub stream: LogStream,
    pub timestamp: Option<String>,
    pub task_id: Option<String>,
    pub ref_: Option<String>,
    pub verb: Option<String>,
    pub code: Option<String>,
    pub segments: Vec<LogSegment>,
}

impl LogRecord {
    fn raw(raw: &str, timestamp: Option<String>) -> Self {
        Self {
            kind: LogKind::Raw,
            severity: LogSeverity::Info,
            tone: LogTone::Normal,
            stream: LogStream::None,
            timestamp,
            task_id: None,
            ref_: None,
            verb: None,
            code: None,
            segments: vec![LogSegment::plain(format!(
                "event: {}",
                sanitize_terminal_text(raw)
            ))],
        }
    }

    pub fn plain_text(&self) -> String {
        self.segments.iter().map(|seg| seg.text.as_str()).collect()
    }

    pub fn links(&self) -> Vec<&LogLink> {
        self.segments
            .iter()
            .filter_map(|seg| seg.link.as_ref())
            .collect()
    }

    fn push_plain(&mut self, text: impl Into<String>) {
        self.segments.push(LogSegment::plain(text));
    }

    fn push_link(&mut self, link: LogLink) {
        self.segments.push(LogSegment::linked(link));
    }

    fn push_ref_or_token(&mut self, ref_: Option<&str>, verb: Option<&str>, token: &str) {
        match ref_link(ref_, verb, token) {
            Some(link) => self.push_link(link),
            None => self.push_plain(token.to_string()),
        }
    }
}

/// Terminal-safe text rendering mirroring the CLI TUI sanitizer.
pub fn sanitize_terminal_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\r' => out.push_str("\\r"),
            '\x1b' => out.push_str("\\x1b"),
            '\t' => out.push('\t'),
            c if (c as u32) < 0x20 || c == '\x7f' => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c if ('\u{80}'..='\u{9f}').contains(&c)
                || c == '\u{00ad}'
                || c == '\u{061c}'
                || c == '\u{180e}'
                || ('\u{200b}'..='\u{200f}').contains(&c)
                || c == '\u{2028}'
                || c == '\u{2029}'
                || ('\u{202a}'..='\u{202e}').contains(&c)
                || c == '\u{2060}'
                || ('\u{2066}'..='\u{2069}').contains(&c)
                || ('\u{fe00}'..='\u{fe0f}').contains(&c)
                || c == '\u{feff}'
                || ('\u{fff9}'..='\u{fffb}').contains(&c)
                || c == '\u{e0001}'
                || ('\u{e0020}'..='\u{e007f}').contains(&c)
                || ('\u{e0100}'..='\u{e01ef}').contains(&c) =>
            {
                out.push_str(&format!("\\u{{{:04X}}}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

fn field_str(obj: &serde_json::Map<String, Value>, key: &str) -> String {
    obj.get(key)
        .and_then(Value::as_str)
        .map(sanitize_terminal_text)
        .unwrap_or_else(|| "-".to_string())
}

fn field_i64(obj: &serde_json::Map<String, Value>, key: &str) -> String {
    obj.get(key)
        .and_then(Value::as_i64)
        .map(|value| value.to_string())
        .unwrap_or_else(|| "-".to_string())
}

fn sanitize_or_none(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(sanitize_terminal_text)
}

/// Validate an RFC3339 UTC timestamp as required by the event schema.
pub fn valid_utc_timestamp(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() < 20 {
        return false;
    }
    let digit = |index: usize| bytes.get(index).is_some_and(|b| b.is_ascii_digit());
    for range in [0..4, 5..7, 8..10, 11..13, 14..16, 17..19] {
        if !range.into_iter().all(digit) {
            return false;
        }
    }
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
        || *bytes.last().unwrap_or(&0) != b'Z'
    {
        return false;
    }
    let mut rest = &bytes[19..bytes.len() - 1];
    if let Some(fraction) = rest.strip_prefix(b".") {
        if fraction.is_empty() || !fraction.iter().all(u8::is_ascii_digit) {
            return false;
        }
        rest = b"";
    }
    if !rest.is_empty() {
        return false;
    }
    let parse = |range: std::ops::Range<usize>| -> u32 { text[range].parse::<u32>().unwrap_or(0) };
    let month = parse(5..7);
    let day = parse(8..10);
    let hour = parse(11..13);
    let minute = parse(14..16);
    let second = parse(17..19);
    (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour <= 23
        && minute <= 59
        && second <= 60
}

/// Timestamp prefix token for human lines.
pub fn timestamp_token(timestamp: Option<&str>) -> String {
    match timestamp {
        Some(text) if valid_utc_timestamp(text) => text.to_string(),
        _ => "-".to_string(),
    }
}

/// Normalize and validate a workspace-relative path for trusted links.
pub fn validate_workspace_rel_path(path: &str) -> Option<String> {
    if path.is_empty()
        || path.len() > 4096
        || path.starts_with('/')
        || path.starts_with('\\')
        || path.contains('\\')
        || path.contains('\0')
        || path
            .chars()
            .any(|ch| ch.is_control() || ch == '\u{1b}' || ch == '\n' || ch == '\r')
    {
        return None;
    }
    let mut parts = Vec::new();
    for (index, part) in path.split('/').enumerate() {
        match part {
            "" | "." => {}
            ".." => return None,
            value if index == 0 && value.contains(':') => return None,
            value => parts.push(value),
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("/"))
}

fn parse_location(detail: Option<&Value>) -> Option<(String, u32, u32)> {
    let location = detail?.get("location")?.as_object()?;
    let path = location.get("path")?.as_str()?;
    let path = validate_workspace_rel_path(path)?;
    let line = location.get("line")?.as_u64()?;
    let column = location.get("column")?.as_u64()?;
    if line == 0 || column == 0 || line > u32::MAX as u64 || column > u32::MAX as u64 {
        return None;
    }
    Some((path, line as u32, column as u32))
}

fn code_link(path: String, line: u32, column: u32) -> LogLink {
    let label = format!("{}:{}:{}", sanitize_terminal_text(&path), line, column);
    LogLink {
        kind: LogLinkKind::Code,
        label,
        target: LogLinkTarget::Code { path, line, column },
    }
}

fn task_token(task_id: &str, ref_: Option<&str>, verb: Option<&str>) -> String {
    if let Some(ref_) = ref_ {
        if let Some(rest) = ref_.strip_prefix("target:") {
            let (base, hash_verb) = match rest.split_once('#') {
                Some((base, hash)) if !base.is_empty() && !hash.is_empty() => (base, Some(hash)),
                _ => (rest, None),
            };
            let verb = verb
                .filter(|value| !value.is_empty())
                .or(hash_verb)
                .filter(|value| !value.is_empty());
            let token = match verb {
                Some(verb) => format!("{base}#{verb}"),
                None => base.to_string(),
            };
            return sanitize_terminal_text(&token);
        }
    }
    if task_id != "-" {
        task_id.to_string()
    } else if let Some(ref_) = ref_ {
        sanitize_terminal_text(ref_)
    } else {
        "-".to_string()
    }
}

fn ref_link(ref_: Option<&str>, verb: Option<&str>, label: &str) -> Option<LogLink> {
    let selector = ref_?;
    if selector.is_empty() || selector.len() > 512 || selector.chars().any(char::is_control) {
        return None;
    }
    let (base, hash_verb) = match selector.split_once('#') {
        Some((base, verb)) if !base.is_empty() && !verb.is_empty() => (base, Some(verb)),
        _ => (selector, None),
    };
    let verb = verb
        .filter(|value| !value.is_empty() && !value.chars().any(char::is_control))
        .map(str::to_string)
        .or_else(|| {
            hash_verb
                .filter(|value| !value.chars().any(char::is_control))
                .map(str::to_string)
        });
    Some(LogLink {
        kind: LogLinkKind::Ref,
        label: label.to_string(),
        target: LogLinkTarget::Ref {
            selector: base.to_string(),
            verb,
        },
    })
}

fn path_link(kind: LogLinkKind, raw: Option<&str>, label: impl Into<String>) -> Option<LogLink> {
    let rel = validate_workspace_rel_path(raw?)?;
    let target = match kind {
        LogLinkKind::Artifact => LogLinkTarget::Artifact { rel: rel.clone() },
        LogLinkKind::Log => LogLinkTarget::Log { rel: rel.clone() },
        LogLinkKind::Run => LogLinkTarget::Run { rel: rel.clone() },
        LogLinkKind::Provenance => LogLinkTarget::Provenance { rel: rel.clone() },
        _ => return None,
    };
    Some(LogLink {
        kind,
        label: label.into(),
        target,
    })
}

fn log_link(raw: Option<&str>) -> Option<LogLink> {
    let raw = raw?;
    let rel = validate_workspace_rel_path(raw)?;
    let label = if rel.ends_with(".stdout.log") {
        "↗ stdout".to_string()
    } else if rel.ends_with(".stderr.log") {
        "↗ stderr".to_string()
    } else {
        let name = rel.rsplit('/').next().unwrap_or(&rel);
        format!("↗ log {}", sanitize_terminal_text(name))
    };
    Some(LogLink {
        kind: LogLinkKind::Log,
        label,
        target: LogLinkTarget::Log { rel },
    })
}

struct ParsedDiagnostic {
    severity: LogSeverity,
    code: String,
    message: String,
    detail: Option<Value>,
}

fn parse_diagnostic(value: &Value) -> Option<ParsedDiagnostic> {
    let obj = value.as_object()?;
    let severity = LogSeverity::parse_diag(obj.get("severity")?.as_str()?)?;
    let code = obj.get("code")?.as_str()?.to_string();
    let message = obj.get("message")?.as_str()?.to_string();
    if code.is_empty() || message.is_empty() {
        return None;
    }
    Some(ParsedDiagnostic {
        severity,
        code,
        message,
        detail: obj.get("detail").cloned(),
    })
}

fn timestamp_from(obj: &serde_json::Map<String, Value>) -> Option<String> {
    let text = obj.get("timestamp").and_then(Value::as_str);
    match text {
        Some(text) if valid_utc_timestamp(text) => Some(text.to_string()),
        _ => None,
    }
}

fn base_record(
    kind: LogKind,
    severity: LogSeverity,
    stream: LogStream,
    timestamp: Option<String>,
    task_id: Option<String>,
    ref_: Option<String>,
    verb: Option<String>,
) -> LogRecord {
    let mut tone = severity.tone();
    if stream == LogStream::Stderr && tone == LogTone::Normal {
        tone = LogTone::Warning;
    }
    LogRecord {
        kind,
        severity,
        tone,
        stream,
        timestamp,
        task_id,
        ref_,
        verb,
        code: None,
        segments: Vec::new(),
    }
}

/// Project one event JSON value into zero or more human log records.
pub fn project_event(value: &Value) -> Vec<LogRecord> {
    let Some(obj) = value.as_object() else {
        return vec![LogRecord::raw(&value.to_string(), None)];
    };
    let raw = value.to_string();
    let timestamp = timestamp_from(obj);
    let event_type = match obj.get("type").and_then(Value::as_str) {
        Some(value) => value,
        None => return vec![LogRecord::raw(&raw, timestamp)],
    };
    match event_type {
        "runStarted" => {
            let mut record = base_record(
                LogKind::RunStarted,
                LogSeverity::Info,
                LogStream::None,
                timestamp,
                None,
                None,
                None,
            );
            record.push_plain(format!(
                "run start command={} mode={} platform={} runId={}",
                field_str(obj, "command"),
                field_str(obj, "mode"),
                field_str(obj, "platform"),
                field_str(obj, "runId")
            ));
            vec![record]
        }
        "taskStarted" => {
            let task_id = field_str(obj, "taskId");
            let ref_ = obj.get("ref").and_then(Value::as_str);
            let verb = sanitize_or_none(obj.get("verb"));
            let mut record = base_record(
                LogKind::TaskStarted,
                LogSeverity::Info,
                LogStream::None,
                timestamp,
                Some(task_id.clone()),
                ref_.map(sanitize_terminal_text),
                verb.clone(),
            );
            let token = task_token(&task_id, ref_, verb.as_deref());
            record.push_plain("task ");
            record.push_ref_or_token(ref_, verb.as_deref(), &token);
            record.push_plain(format!(" start kind={}", field_str(obj, "kind")));
            vec![record]
        }
        "taskLog" => {
            let task_id = field_str(obj, "taskId");
            let stream_text = obj.get("stream").and_then(Value::as_str).unwrap_or("");
            let stream = match stream_text {
                "stdout" => LogStream::Stdout,
                "stderr" => LogStream::Stderr,
                _ => LogStream::None,
            };
            let ref_ = obj.get("ref").and_then(Value::as_str);
            let verb = sanitize_or_none(obj.get("verb"));
            let text = obj
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("-")
                .replace("\r\n", "\n");
            let mut parts: Vec<&str> = text.split('\n').collect();
            if parts.len() > 1 && parts.last() == Some(&"") {
                parts.pop();
            }
            if parts.is_empty() {
                parts.push("");
            }
            let token = sanitize_terminal_text(&task_id);
            parts
                .into_iter()
                .map(|part| {
                    let mut record = base_record(
                        LogKind::TaskLog,
                        LogSeverity::Info,
                        stream,
                        timestamp.clone(),
                        Some(task_id.clone()),
                        ref_.map(sanitize_terminal_text),
                        verb.clone(),
                    );
                    record.push_plain("log ");
                    record.push_ref_or_token(ref_, verb.as_deref(), &token);
                    record.push_plain(format!(" {}: ", field_str(obj, "stream")));
                    record.push_plain(sanitize_terminal_text(part));
                    record
                })
                .collect()
        }
        "taskDiagnostic" => {
            let Some(diag_value) = obj.get("diagnostic") else {
                return vec![LogRecord::raw(&raw, timestamp)];
            };
            let Some(diag) = parse_diagnostic(diag_value) else {
                return vec![LogRecord::raw(&raw, timestamp)];
            };
            let task_id = field_str(obj, "taskId");
            let ref_ = obj.get("ref").and_then(Value::as_str);
            let verb = sanitize_or_none(obj.get("verb"));
            let mut record = base_record(
                LogKind::TaskDiagnostic,
                diag.severity,
                LogStream::None,
                timestamp,
                Some(task_id.clone()),
                ref_.map(sanitize_terminal_text),
                verb.clone(),
            );
            record.code = Some(diag.code.clone());
            let token = task_token(&task_id, ref_, verb.as_deref());
            record.push_plain(format!("diagnostic {} ", diag.severity.as_str()));
            record.push_ref_or_token(ref_, verb.as_deref(), &token);
            record.push_plain(format!(
                " {}: {}",
                sanitize_terminal_text(&diag.code),
                sanitize_terminal_text(&diag.message)
            ));
            if let Some((path, line, column)) = parse_location(diag.detail.as_ref()) {
                record.push_plain(" at ");
                record.push_link(code_link(path, line, column));
            }
            vec![record]
        }
        "taskArtifact" => {
            let task_id = field_str(obj, "taskId");
            let ref_ = obj.get("ref").and_then(Value::as_str);
            let verb = sanitize_or_none(obj.get("verb"));
            let mut record = base_record(
                LogKind::TaskArtifact,
                LogSeverity::Info,
                LogStream::None,
                timestamp,
                Some(task_id.clone()),
                ref_.map(sanitize_terminal_text),
                verb.clone(),
            );
            let token = task_token(&task_id, ref_, verb.as_deref());
            record.push_plain("artifact ");
            record.push_ref_or_token(ref_, verb.as_deref(), &token);
            record.push_plain(" ");
            let artifact_id = obj
                .get("artifact")
                .and_then(Value::as_object)
                .and_then(|img| img.get("id"))
                .and_then(Value::as_str)
                .map(sanitize_terminal_text);
            let locator = obj
                .get("artifact")
                .and_then(Value::as_object)
                .and_then(|img| img.get("locator"))
                .and_then(Value::as_str);
            let artifact_link = match (&artifact_id, locator) {
                (Some(id), Some(raw)) => {
                    path_link(LogLinkKind::Artifact, Some(raw), sanitize_terminal_text(id))
                }
                _ => None,
            };
            match artifact_link {
                Some(link) => record.push_link(link),
                None => record.push_plain(artifact_id.unwrap_or_else(|| "-".to_string())),
            }
            vec![record]
        }
        "taskFinished" => {
            let task_id = field_str(obj, "taskId");
            let ref_ = obj.get("ref").and_then(Value::as_str);
            let verb = sanitize_or_none(obj.get("verb"));
            let status = obj
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("failed");
            let severity = match status {
                "success" => LogSeverity::Success,
                "skipped" => LogSeverity::Warning,
                _ => LogSeverity::Error,
            };
            let mut record = base_record(
                LogKind::TaskFinished,
                severity,
                LogStream::None,
                timestamp,
                Some(task_id.clone()),
                ref_.map(sanitize_terminal_text),
                verb.clone(),
            );
            let token = task_token(&task_id, ref_, verb.as_deref());
            record.push_plain("task ");
            record.push_ref_or_token(ref_, verb.as_deref(), &token);
            record.push_plain(format!(
                " {} exit={} duration={}",
                field_str(obj, "status"),
                field_i64(obj, "exitCode"),
                field_i64(obj, "durationMs")
            ));
            if let Some(paths) = obj.get("logPaths").and_then(Value::as_array) {
                for path in paths.iter().filter_map(Value::as_str) {
                    if let Some(link) = log_link(Some(path)) {
                        record.push_plain("  ");
                        record.push_link(link);
                    }
                }
            }
            vec![record]
        }
        "runFinished" => {
            let status = obj
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("failed");
            let severity = match status {
                "success" | "success_with_skips" => LogSeverity::Success,
                "skipped" => LogSeverity::Warning,
                _ => LogSeverity::Error,
            };
            let tasks = obj
                .get("counts")
                .and_then(Value::as_object)
                .and_then(|counts| counts.get("tasks"))
                .and_then(Value::as_i64)
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string());
            let mut record = base_record(
                LogKind::RunFinished,
                severity,
                LogStream::None,
                timestamp.clone(),
                None,
                None,
                None,
            );
            record.push_plain(format!(
                "run {} exitCode={} tasks={}",
                field_str(obj, "status"),
                field_i64(obj, "exitCode"),
                tasks
            ));
            match path_link(
                LogLinkKind::Run,
                obj.get("runDir").and_then(Value::as_str),
                "runDir",
            ) {
                Some(link) => {
                    record.push_plain("  ");
                    record.push_link(link);
                }
                None => {
                    let value = obj
                        .get("runDir")
                        .and_then(Value::as_str)
                        .map(sanitize_terminal_text)
                        .unwrap_or_else(|| "-".to_string());
                    record.push_plain(format!(" runDir={value}"));
                }
            }
            match path_link(
                LogLinkKind::Provenance,
                obj.get("provenancePath").and_then(Value::as_str),
                "provenance",
            ) {
                Some(link) => {
                    record.push_plain("  ");
                    record.push_link(link);
                }
                None => {
                    let value = obj
                        .get("provenancePath")
                        .and_then(Value::as_str)
                        .map(sanitize_terminal_text)
                        .unwrap_or_else(|| "-".to_string());
                    record.push_plain(format!(" provenance={value}"));
                }
            }
            let mut records = vec![record];
            if let Some(diagnostics) = obj.get("diagnostics").and_then(Value::as_array) {
                for diagnostic in diagnostics {
                    let Some(diag) = parse_diagnostic(diagnostic) else {
                        records.push(LogRecord::raw(
                            &serde_json::to_string(diagnostic)
                                .unwrap_or_else(|_| "null".to_string()),
                            timestamp.clone(),
                        ));
                        continue;
                    };
                    let mut diag_record = base_record(
                        LogKind::RunFinished,
                        diag.severity,
                        LogStream::None,
                        timestamp.clone(),
                        None,
                        None,
                        None,
                    );
                    diag_record.code = Some(diag.code.clone());
                    diag_record.push_plain(format!(
                        "diagnostic {} {}: {}",
                        diag.severity.as_str(),
                        sanitize_terminal_text(&diag.code),
                        sanitize_terminal_text(&diag.message)
                    ));
                    if let Some((path, line, column)) = parse_location(diag.detail.as_ref()) {
                        diag_record.push_plain(" at ");
                        diag_record.push_link(code_link(path, line, column));
                    }
                    records.push(diag_record);
                }
            }
            records
        }
        _ => vec![LogRecord::raw(&raw, timestamp)],
    }
}

/// Parse one NDJSON event line and project it; malformed lines degrade to raw.
pub fn project_event_line(line: &str) -> Vec<LogRecord> {
    match serde_json::from_str::<Value>(line) {
        Ok(value) => {
            if value.is_object() {
                project_event(&value)
            } else {
                vec![LogRecord::raw(line, None)]
            }
        }
        Err(_) => vec![LogRecord::raw(line, None)],
    }
}

/// Canonical human log line (formatting is not part of the machine schema).
pub fn format_record(record: &LogRecord) -> String {
    let mut text = timestamp_token(record.timestamp.as_deref());
    text.push(' ');
    for segment in &record.segments {
        text.push_str(&segment.text);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn one(value: Value) -> LogRecord {
        let records = project_event(&value);
        assert_eq!(records.len(), 1, "{value}");
        records.into_iter().next().unwrap()
    }

    #[test]
    fn event_log_projections_cover_all_event_types_and_severities() {
        let ts = "2026-12-27T12:27:15Z";
        let ev = json!({"type":"runStarted","timestamp":ts,"command":"run","mode":"default","platform":"linux-x64","runId":"r1"});
        let rec = one(ev);
        assert_eq!(rec.kind, LogKind::RunStarted);
        assert_eq!(rec.timestamp.as_deref(), Some(ts));
        assert_eq!(
            format_record(&rec),
            format!("{ts} run start command=run mode=default platform=linux-x64 runId=r1")
        );

        let rec = one(
            json!({"type":"taskStarted","timestamp":ts,"taskId":"build","kind":"native","ref":"target:a","verb":"test"}),
        );
        assert_eq!(rec.kind, LogKind::TaskStarted);
        assert_eq!(
            format_record(&rec),
            format!("{ts} task a#test start kind=native")
        );
        assert_eq!(rec.links()[0].kind, LogLinkKind::Ref);

        let records = project_event(
            &json!({"type":"taskLog","timestamp":ts,"taskId":"t","stream":"stdout","text":"one\n\ntwo\r\n"}),
        );
        assert_eq!(records.len(), 3);
        assert_eq!(
            format_record(&records[0]),
            format!("{ts} log t stdout: one")
        );
        assert_eq!(format_record(&records[1]), format!("{ts} log t stdout: "));
        assert_eq!(
            format_record(&records[2]),
            format!("{ts} log t stdout: two")
        );

        let rec = one(
            json!({"type":"taskDiagnostic","timestamp":ts,"taskId":"t","diagnostic":{"code":"C1","severity":"warning","message":"m"}}),
        );
        assert_eq!(rec.kind, LogKind::TaskDiagnostic);
        assert_eq!(rec.tone, LogTone::Warning);
        assert_eq!(
            format_record(&rec),
            format!("{ts} diagnostic warning t C1: m")
        );

        let rec = one(
            json!({"type":"taskArtifact","timestamp":ts,"taskId":"t","artifact":{"id":"artifact:a/lib"}}),
        );
        assert_eq!(rec.kind, LogKind::TaskArtifact);
        assert_eq!(
            format_record(&rec),
            format!("{ts} artifact t artifact:a/lib")
        );

        let rec = one(
            json!({"type":"taskFinished","timestamp":ts,"taskId":"t","status":"success","exitCode":0,"durationMs":7}),
        );
        assert_eq!(rec.kind, LogKind::TaskFinished);
        assert_eq!(rec.tone, LogTone::Success);
        assert_eq!(
            format_record(&rec),
            format!("{ts} task t success exit=0 duration=7")
        );

        let records = project_event(
            &json!({"type":"runFinished","timestamp":ts,"status":"failed","exitCode":1,"counts":{"tasks":2},"runDir":".polyorch/runs/r","provenancePath":".polyorch/runs/r/provenance.json","diagnostics":[{"code":"E1","severity":"error","message":"bad"},{"code":"W1","severity":"warning","message":"warn"}]}),
        );
        assert_eq!(records.len(), 3);
        assert_eq!(records[0].tone, LogTone::Error);
        assert_eq!(
            format_record(&records[0]),
            format!("{ts} run failed exitCode=1 tasks=2  runDir  provenance")
        );
        assert_eq!(records[1].tone, LogTone::Error);
        assert_eq!(
            format_record(&records[1]),
            format!("{ts} diagnostic error E1: bad")
        );
        assert_eq!(records[2].tone, LogTone::Warning);
        assert_eq!(
            format_record(&records[2]),
            format!("{ts} diagnostic warning W1: warn")
        );

        let rec = one(json!({"type":"unknown"}));
        assert_eq!(rec.kind, LogKind::Raw);
        assert_eq!(rec.tone, LogTone::Normal);
        assert!(format_record(&rec).starts_with("- event: "));
    }

    #[test]
    fn event_log_diagnostic_severity_token_and_stream_fields() {
        let ts = "2026-12-27T12:27:15.123456Z";
        for (severity, token, tone) in [
            ("error", "error", LogTone::Error),
            ("warning", "warning", LogTone::Warning),
            ("note", "note", LogTone::Normal),
            ("help", "help", LogTone::Normal),
        ] {
            let rec = one(
                json!({"type":"taskDiagnostic","timestamp":ts,"taskId":"t","ref":"target:a","verb":"build","diagnostic":{"code":"C","severity":severity,"message":"msg"}}),
            );
            assert_eq!(rec.severity.as_str(), token);
            assert_eq!(rec.tone, tone);
            assert_eq!(
                format_record(&rec),
                format!("{ts} diagnostic {token} a#build C: msg")
            );
        }
        let rec = one(
            json!({"type":"taskLog","timestamp":ts,"taskId":"t","stream":"stdout","text":"ok"}),
        );
        assert_eq!(rec.stream, LogStream::Stdout);
        assert_eq!(rec.tone, LogTone::Normal);
        assert_eq!(format_record(&rec), format!("{ts} log t stdout: ok"));
        let rec = one(
            json!({"type":"taskLog","timestamp":ts,"taskId":"t","stream":"stderr","text":"warn"}),
        );
        assert_eq!(rec.stream, LogStream::Stderr);
        assert_eq!(rec.tone, LogTone::Warning);
        assert_eq!(format_record(&rec), format!("{ts} log t stderr: warn"));
    }

    #[test]
    fn event_log_timestamp_prefix_and_fallback() {
        let ts = "2026-12-27T12:27:15Z";
        let rec = one(json!({"type":"runStarted","timestamp":ts,"command":"run"}));
        assert_eq!(timestamp_token(rec.timestamp.as_deref()), ts);
        assert!(format_record(&rec).starts_with(&format!("{ts} ")));
        for bad in [
            Value::Null,
            json!(""),
            json!("2026-12-27 12:27:15"),
            json!("2026-12-27T12:27:15+00:00"),
            json!("not-a-time"),
            json!("2026-99-27T12:27:15Z\u{1b}"),
        ] {
            let mut value = json!({"type":"runStarted","command":"run"});
            value["timestamp"] = bad;
            let rec = one(value);
            assert_eq!(timestamp_token(rec.timestamp.as_deref()), "-", "{rec:?}");
            assert!(format_record(&rec).starts_with("- run start "));
        }
        assert_eq!(format_record(&LogRecord::raw("x", None)), "- event: x");
    }

    #[test]
    fn event_log_tone_matrix() {
        let ts = "2026-12-27T12:27:15Z";
        assert_eq!(one(json!({"type":"taskDiagnostic","timestamp":ts,"taskId":"t","diagnostic":{"code":"C","severity":"error","message":"m"}})).tone, LogTone::Error);
        assert_eq!(one(json!({"type":"taskDiagnostic","timestamp":ts,"taskId":"t","diagnostic":{"code":"C","severity":"warning","message":"m"}})).tone, LogTone::Warning);
        for (status, tone) in [
            ("success", LogTone::Success),
            ("failed", LogTone::Error),
            ("cancelled", LogTone::Error),
            ("timed_out", LogTone::Error),
            ("skipped", LogTone::Warning),
        ] {
            let rec = one(
                json!({"type":"taskFinished","timestamp":ts,"taskId":"t","status":status,"exitCode":1,"durationMs":1}),
            );
            assert_eq!(rec.tone, tone, "{status}");
        }
        for (status, tone) in [
            ("success", LogTone::Success),
            ("success_with_skips", LogTone::Success),
            ("failed", LogTone::Error),
            ("validation_failed", LogTone::Error),
            ("cancelled", LogTone::Error),
            ("timed_out", LogTone::Error),
            ("skipped", LogTone::Warning),
        ] {
            let rec = one(
                json!({"type":"runFinished","timestamp":ts,"status":status,"exitCode":0,"counts":{},"runDir":".polyorch/runs/r","provenancePath":".polyorch/runs/r/provenance.json","diagnostics":[]}),
            );
            assert_eq!(rec.tone, tone, "{status}");
        }
        let rec =
            one(json!({"type":"taskLog","timestamp":ts,"taskId":"t","stream":"stderr","text":"e"}));
        assert_eq!(rec.tone, LogTone::Warning);
        let rec = one(
            json!({"type":"taskLog","timestamp":ts,"taskId":"t","stream":"stdout","text":"success failed"}),
        );
        assert_eq!(rec.tone, LogTone::Normal);
    }

    #[test]
    fn event_log_raw_fallback_and_sanitization() {
        assert_eq!(
            format_record(&LogRecord::raw("not json\u{1b}[31m", None)),
            "- event: not json\\x1b[31m"
        );
        assert_eq!(project_event_line("[]")[0].plain_text(), "event: []");
        assert_eq!(format_record(&project_event_line("")[0]), "- event: ");
        let rec = one(
            json!({"type":"taskLog","timestamp":"2026-12-27T12:27:15Z","taskId":"t","stream":"stderr","text":"a\u{1b}[31m\r\u{9b}"}),
        );
        assert_eq!(
            format_record(&rec),
            "2026-12-27T12:27:15Z log t stderr: a\\x1b[31m\\r\\u{009B}"
        );
        let bad = json!({"type":"taskDiagnostic","timestamp":"2026-12-27T12:27:15Z","taskId":"t","diagnostic":{"code":"C","message":"no severity"}});
        let rec = one(bad.clone());
        assert_eq!(rec.kind, LogKind::Raw);
        assert!(format_record(&rec).contains("event: {"));
        let bad_sev = json!({"type":"taskDiagnostic","timestamp":"2026-12-27T12:27:15Z","taskId":"t","diagnostic":{"code":"C","severity":"fatal","message":"no"}});
        assert_eq!(one(bad_sev).kind, LogKind::Raw);
        let unknown = json!({"type":"unknown","x":"a\nb\u{9b}"});
        assert_eq!(
            one(unknown.clone()).plain_text(),
            format!("event: {}", sanitize_terminal_text(&unknown.to_string()))
        );
        assert_eq!(one(json!({"type":"runStarted","timestamp":"2026-12-27T12:27:15Z","command":"run\u{1b}[31m","mode":"default\r","platform":"linux-x64","runId":"a\u{202e}b"})).plain_text(),
            "run start command=run\\x1b[31m mode=default\\r platform=linux-x64 runId=a\\u{202E}b");
    }

    #[test]
    fn event_log_substrings_never_change_classification() {
        for text in [
            "success",
            "failed",
            "error boom",
            "run success",
            "task t failed exit=1",
            "diagnostic error",
        ] {
            let rec = one(
                json!({"type":"taskLog","timestamp":"2026-12-27T12:27:15Z","taskId":"t","stream":"stdout","text":text}),
            );
            assert_eq!(rec.tone, LogTone::Normal, "{text}");
            assert_eq!(rec.severity, LogSeverity::Info);
        }
        let rec = one(
            json!({"type":"taskLog","timestamp":"2026-12-27T12:27:15Z","taskId":"t","stream":"stderr","text":"success"}),
        );
        assert_eq!(rec.tone, LogTone::Warning);
    }

    #[test]
    fn event_log_link_projection_and_validation() {
        let ts = "2026-12-27T12:27:15Z";
        let rec = one(
            json!({"type":"taskFinished","timestamp":ts,"taskId":"t","ref":"target:a","verb":"build","status":"success","exitCode":0,"durationMs":1,"logPaths":[".polyorch/runs/r/logs/t.stdout.log"]}),
        );
        assert_eq!(rec.links().len(), 2);
        assert!(
            matches!(&rec.links()[0].target, LogLinkTarget::Ref { selector, verb } if selector == "target:a" && verb.as_deref() == Some("build"))
        );
        assert!(
            matches!(&rec.links()[1].target, LogLinkTarget::Log { rel } if rel == ".polyorch/runs/r/logs/t.stdout.log")
        );

        let rec = one(
            json!({"type":"taskArtifact","timestamp":ts,"taskId":"t","artifact":{"id":"artifact:a/lib","kind":"file","classification":"core-computed","locator":"dist/lib.a"}}),
        );
        assert_eq!(rec.links().len(), 1);
        assert!(
            matches!(&rec.links()[0].target, LogLinkTarget::Artifact { rel } if rel == "dist/lib.a")
        );
        let rec = one(
            json!({"type":"taskArtifact","timestamp":ts,"taskId":"t","artifact":{"id":"artifact:a/lib","kind":"file","classification":"core-computed","locator":"../escape"}}),
        );
        assert!(rec.links().is_empty());

        let rec = one(
            json!({"type":"runFinished","timestamp":ts,"status":"success","exitCode":0,"counts":{"tasks":1},"runDir":".polyorch/runs/r","provenancePath":".polyorch/runs/r/provenance.json","diagnostics":[]}),
        );
        assert_eq!(rec.links().len(), 2);
        assert!(
            matches!(&rec.links()[0].target, LogLinkTarget::Run { rel } if rel == ".polyorch/runs/r")
        );
        assert!(
            matches!(&rec.links()[1].target, LogLinkTarget::Provenance { rel } if rel == ".polyorch/runs/r/provenance.json")
        );

        let diag = |location: Value| json!({"type":"taskDiagnostic","timestamp":ts,"taskId":"t","diagnostic":{"code":"C","severity":"error","message":"m","detail":{"location":location}}});
        let rec = one(diag(
            json!({"path":"src/main.cpp","line":4,"column":9,"endLine":4,"endColumn":12}),
        ));
        assert_eq!(rec.links().len(), 1);
        assert!(
            matches!(&rec.links()[0].target, LogLinkTarget::Code { path, line, column } if path == "src/main.cpp" && *line == 4 && *column == 9)
        );
        assert!(rec.links()[0].label.contains("src/main.cpp:4:9"));
        for location in [
            json!({"path":"/etc/passwd","line":1,"column":1}),
            json!({"path":"../x.c","line":1,"column":1}),
            json!({"path":"a/../b.c","line":1,"column":1}),
            json!({"path":"a\u{1b}b.c","line":1,"column":1}),
            json!({"path":"a\nb.c","line":1,"column":1}),
            json!({"path":"","line":1,"column":1}),
            json!({"path":"src/x.c","line":0,"column":1}),
            json!({"path":"src/x.c","line":1,"column":0}),
            json!({"path":"src/x.c","line":"1","column":1}),
            json!({"path":"C:\\x.c","line":1,"column":1}),
        ] {
            let rec = one(diag(location.clone()));
            assert!(
                rec.links().is_empty(),
                "accepted unsafe location: {location}"
            );
        }
        assert_eq!(
            validate_workspace_rel_path("a/./b.c"),
            Some("a/b.c".to_string())
        );
        for bad in ["", "/a", "a/../b", "C:/a", "a\\b", "a\0b", "a\u{1b}b"] {
            assert_eq!(validate_workspace_rel_path(bad), None, "{bad}");
        }
    }

    fn link_segments(record: &LogRecord) -> Vec<(&str, &LogLink)> {
        record
            .segments
            .iter()
            .filter_map(|seg| seg.link.as_ref().map(|link| (seg.text.as_str(), link)))
            .collect()
    }

    fn assert_inline_segments(record: &LogRecord) {
        let rendered = format_record(record);
        let ts = timestamp_token(record.timestamp.as_deref());
        let expected = format!("{ts} {}", record.plain_text());
        assert_eq!(rendered, expected, "format_record must join segments only");
        for seg in &record.segments {
            if let Some(link) = &seg.link {
                assert_eq!(seg.text, link.label, "link span text equals label");
            }
        }
    }

    #[test]
    fn event_log_inline_links_no_duplicate_targets() {
        let ts = "2026-12-27T12:27:15Z";
        let cases = [
            json!({"type":"taskStarted","timestamp":ts,"taskId":"cpp","kind":"native","ref":"target:cpp#build","verb":"build"}),
            json!({"type":"taskLog","timestamp":ts,"taskId":"cpp","stream":"stdout","ref":"target:cpp#build","verb":"build","text":"hello"}),
            json!({"type":"taskArtifact","timestamp":ts,"taskId":"cpp","ref":"target:cpp#build","verb":"build","artifact":{"id":"artifact:cpp/out","kind":"file","classification":"core-computed","locator":"dist/out"}}),
            json!({"type":"taskFinished","timestamp":ts,"taskId":"cpp","ref":"target:cpp#build","verb":"build","status":"success","exitCode":0,"durationMs":1,"logPaths":[".polyorch/runs/r/logs/cpp-build.stdout.log",".polyorch/runs/r/logs/cpp-build.stderr.log"]}),
            json!({"type":"runFinished","timestamp":ts,"status":"success","exitCode":0,"counts":{"tasks":1},"runDir":".polyorch/runs/r","provenancePath":".polyorch/runs/r/provenance.json","diagnostics":[]}),
            json!({"type":"taskDiagnostic","timestamp":ts,"taskId":"cpp","ref":"target:cpp#build","verb":"build","diagnostic":{"code":"C","severity":"error","message":"m","detail":{"location":{"path":"src/main.cpp","line":4,"column":9}}}}),
        ];
        for event in cases {
            let rec = one(event);
            assert_inline_segments(&rec);
            let line = format_record(&rec);
            assert!(!line.contains("  ↗ ref"), "{line}");
            assert!(!line.contains("  ↗ artifact"), "{line}");
            assert!(!line.contains("  ↗ run "), "{line}");
            assert!(!line.contains("  ↗ provenance "), "{line}");
            assert!(!line.contains("  ↗ log "), "{line}");
            for (text, link) in link_segments(&rec) {
                match &link.target {
                    LogLinkTarget::Artifact { rel }
                    | LogLinkTarget::Log { rel }
                    | LogLinkTarget::Run { rel }
                    | LogLinkTarget::Provenance { rel } => {
                        assert!(
                            line.matches(rel.as_str()).count() <= 1,
                            "path {rel} duplicated in {line}"
                        );
                        assert_eq!(line.matches(text).count(), 1, "span {text} in {line}");
                    }
                    LogLinkTarget::Ref { selector, .. } => {
                        let compact = selector
                            .strip_prefix("target:")
                            .unwrap_or(selector.as_str());
                        assert!(line.contains(compact), "{line} missing {compact}");
                        assert_eq!(line.matches("↗ ref").count(), 0, "{line}");
                    }
                    LogLinkTarget::Code {
                        path,
                        line: row,
                        column,
                    } => {
                        let token = format!("{path}:{row}:{column}");
                        assert_eq!(text, token);
                        assert_eq!(line.matches(&token).count(), 1, "{line}");
                    }
                }
            }
        }
    }

    #[test]
    fn event_log_inline_segments_unique_for_duplicate_text_and_sanitized_values() {
        let ts = "2026-12-27T12:27:15Z";
        let rec = one(
            json!({"type":"taskLog","timestamp":ts,"taskId":"t","stream":"stdout","text":"src/main.cpp:4:9 appears in output but is not a link"}),
        );
        assert!(rec.links().is_empty());
        assert_inline_segments(&rec);
        let rec = one(
            json!({"type":"taskDiagnostic","timestamp":ts,"taskId":"t","diagnostic":{"code":"C","severity":"warning","message":"see src/main.cpp:4:9","detail":{"location":{"path":"src/main.cpp","line":4,"column":9}}}}),
        );
        assert_inline_segments(&rec);
        assert_eq!(rec.links().len(), 1);
        let segments = link_segments(&rec);
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].0, "src/main.cpp:4:9");
        assert_eq!(rec.plain_text().matches("src/main.cpp:4:9").count(), 2);

        let rec = one(
            json!({"type":"taskArtifact","timestamp":ts,"taskId":"t","ref":"target:a#build","verb":"build","artifact":{"id":"artifact:a/out","locator":"dist/out"}}),
        );
        assert_inline_segments(&rec);
        assert_eq!(rec.links().len(), 2);
        let tokens: Vec<&str> = rec.segments.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(tokens, vec!["artifact ", "a#build", " ", "artifact:a/out"]);

        let rec = one(
            json!({"type":"taskStarted","timestamp":ts,"taskId":"t","kind":"native","ref":"target:bad\u{1b}]8;;x\u{7}","verb":"build"}),
        );
        assert_inline_segments(&rec);
        assert!(rec.links().is_empty());
        let line = format_record(&rec);
        assert!(!line.contains('\u{1b}') && line.contains("\\x1b"), "{line}");
        assert!(line.contains("start kind=native"), "{line}");
    }

    #[test]
    fn event_log_line_mode_no_duplicate_targets_and_one_event_one_line() {
        let ts = "2026-12-27T12:27:15Z";
        let events = [
            json!({"type":"runStarted","timestamp":ts,"command":"run","mode":"default","platform":"linux-x64","runId":"r"}),
            json!({"type":"taskStarted","timestamp":ts,"taskId":"t","kind":"native","ref":"target:t#build","verb":"build"}),
            json!({"type":"taskLog","timestamp":ts,"taskId":"t","stream":"stdout","text":"one\ntwo\n"}),
            json!({"type":"taskArtifact","timestamp":ts,"taskId":"t","artifact":{"id":"artifact:t/out","locator":"dist/out"}}),
            json!({"type":"taskDiagnostic","timestamp":ts,"taskId":"t","diagnostic":{"code":"W","severity":"warning","message":"msg"}}),
            json!({"type":"taskFinished","timestamp":ts,"taskId":"t","status":"success","exitCode":0,"durationMs":1,"logPaths":[".polyorch/runs/r/logs/t.stdout.log"]}),
            json!({"type":"runFinished","timestamp":ts,"status":"success","exitCode":0,"counts":{"tasks":1},"runDir":".polyorch/runs/r","provenancePath":".polyorch/runs/r/provenance.json","diagnostics":[]}),
        ];
        let mut total_lines = 0;
        for event in events {
            for record in project_event(&event) {
                let line = format_record(&record);
                assert_eq!(line.lines().count(), 1, "{line:?}");
                assert!(line.starts_with(&format!("{ts} ")), "{line:?}");
                assert!(
                    !line.contains(['┌', '│', '├', '└']),
                    "line mode must not contain TUI block markers: {line:?}"
                );
                assert_inline_segments(&record);
                total_lines += line.lines().count();
            }
        }
        assert_eq!(total_lines, 8);
    }

    #[test]
    fn event_log_task_block_indentation_is_tui_only() {
        let ts = "2026-12-27T12:27:15Z";
        let started = one(
            json!({"type":"taskStarted","timestamp":ts,"taskId":"t","kind":"native","ref":"target:t#build","verb":"build"}),
        );
        let log = one(
            json!({"type":"taskLog","timestamp":ts,"taskId":"t","stream":"stderr","ref":"target:t#build","verb":"build","text":"warn"}),
        );
        let artifact = one(
            json!({"type":"taskArtifact","timestamp":ts,"taskId":"t","artifact":{"id":"artifact:t/out","locator":"dist/out"}}),
        );
        let diag = one(
            json!({"type":"taskDiagnostic","timestamp":ts,"taskId":"t","diagnostic":{"code":"W","severity":"warning","message":"m"}}),
        );
        let finished = one(
            json!({"type":"taskFinished","timestamp":ts,"taskId":"t","status":"success","exitCode":0,"durationMs":1}),
        );
        for record in [&started, &log, &artifact, &diag, &finished] {
            let line = format_record(record);
            assert!(line.starts_with(&format!("{ts} ")), "{line}");
            assert!(
                !line.contains(['┌', '│', '├', '└']),
                "core line mode must stay unindented: {line}"
            );
        }
        assert_eq!(
            format_record(&started),
            format!("{ts} task t#build start kind=native")
        );
        assert_eq!(format_record(&log), format!("{ts} log t stderr: warn"));
        assert_eq!(
            format_record(&finished),
            format!("{ts} task t success exit=0 duration=1")
        );
    }
}
