//! Stable diagnostic objects, exit codes and error wrapper.

use serde::{Deserialize, Serialize};
use std::fmt;

pub const EXIT_SUCCESS: i32 = 0;
pub const EXIT_FAILURE: i32 = 1;
pub const EXIT_VALIDATION: i32 = 2;
pub const EXIT_UNSUPPORTED: i32 = 3;

/// Severity of a diagnostic object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Note,
    Help,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Note => "note",
            Severity::Help => "help",
        })
    }
}

/// Wire-shaped diagnostic object (schemas/diagnostics.schema.json).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    pub code: String,
    pub severity: Severity,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<serde_json::Value>,
}

impl Diagnostic {
    pub fn new(code: impl Into<String>, severity: Severity, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            severity,
            message: message.into(),
            help: None,
            target: None,
            task: None,
            related: None,
            detail: None,
        }
    }

    pub fn error(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(code, Severity::Error, message)
    }

    pub fn warning(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(code, Severity::Warning, message)
    }

    pub fn note(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(code, Severity::Note, message)
    }

    pub fn help(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(code, Severity::Help, message)
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    pub fn with_target(mut self, target: impl Into<String>) -> Self {
        self.target = Some(target.into());
        self
    }

    pub fn with_task(mut self, task: impl Into<String>) -> Self {
        self.task = Some(task.into());
        self
    }

    pub fn with_related(mut self, related: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.related = Some(related.into_iter().map(Into::into).collect());
        self
    }

    pub fn with_detail(mut self, detail: impl Into<serde_json::Value>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

/// Error carrying one stable diagnostic and the process exit code (0..=3).
#[derive(Clone, Debug, PartialEq)]
pub struct PolyError {
    pub diagnostic: Diagnostic,
    pub exit_code: i32,
}

impl PolyError {
    pub fn new(diagnostic: Diagnostic, exit_code: i32) -> Self {
        debug_assert!((0..=3).contains(&exit_code));
        Self {
            diagnostic,
            exit_code: exit_code.clamp(0, 3),
        }
    }

    /// Validation/config/usage/confinement failure (exit 2).
    pub fn validation(diagnostic: Diagnostic) -> Self {
        Self::new(diagnostic, EXIT_VALIDATION)
    }

    /// Runtime/task/internal failure (exit 1).
    pub fn runtime(diagnostic: Diagnostic) -> Self {
        Self::new(diagnostic, EXIT_FAILURE)
    }

    /// Valid request but unsupported capability (exit 3).
    pub fn unsupported(diagnostic: Diagnostic) -> Self {
        Self::new(diagnostic, EXIT_UNSUPPORTED)
    }

    pub fn success(diagnostic: Diagnostic) -> Self {
        Self::new(diagnostic, EXIT_SUCCESS)
    }

    pub fn code(&self) -> &str {
        &self.diagnostic.code
    }

    pub fn diagnostic(&self) -> &Diagnostic {
        &self.diagnostic
    }

    pub fn exit_code(&self) -> i32 {
        self.exit_code
    }

    pub fn into_diagnostic(self) -> Diagnostic {
        self.diagnostic
    }

    /// Convenience for an internal I/O failure (exit 1).
    pub fn io(context: impl Into<String>, error: &std::io::Error) -> Self {
        let context = context.into();
        let detail = serde_json::json!({
            "kind": format!("{:?}", error.kind()),
            "message": error.to_string(),
        });
        Self::runtime(
            Diagnostic::error("POLYORCH_INTERNAL_IO_ERROR", format!("{context}: {error}"))
                .with_detail(detail),
        )
    }
}

impl fmt::Display for PolyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.diagnostic.code, self.diagnostic.message)
    }
}

impl std::error::Error for PolyError {}

pub type Result<T> = std::result::Result<T, PolyError>;
