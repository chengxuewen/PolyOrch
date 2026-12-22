//! TUI execution command parsing, safety gating, and line classification.
//! Actual child execution lives in the streaming runner in this module.

use std::io::{self, IsTerminal, Write};

use crate::tui::{render_error, render_query, sanitize_terminal_text};
use crate::{query_data, Flags};

const EXEC_VERBS: &[&str] = &["build", "test", "pack", "run", "clean"];
const READ_ONLY_COMMANDS: &[&str] = &[
    "schema",
    "list",
    "graph",
    "plan",
    "describe",
    "doctor",
    "artifacts",
    "explain",
    "dependents",
];

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct TuiExecRequest {
    pub(crate) verb: &'static str,
    pub(crate) selector: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TuiAction {
    None,
    Quit,
    Print(String),
    Exec(TuiExecRequest),
}

pub(crate) fn is_exec_verb(cmd: &str) -> bool {
    EXEC_VERBS.contains(&cmd)
}

fn canonical_verb(cmd: &str) -> Option<&'static str> {
    EXEC_VERBS.iter().copied().find(|verb| *verb == cmd)
}

pub(crate) fn parse_exec_request(
    cmd: &str,
    selector: Option<&str>,
) -> Result<TuiExecRequest, String> {
    let verb = canonical_verb(cmd).ok_or_else(|| "unknown execution verb".to_string())?;
    let selector = selector.unwrap_or("");
    if selector.trim().is_empty() {
        return Err("selector is required".to_string());
    }
    if selector.starts_with('-') || selector.chars().any(char::is_control) {
        return Err("invalid selector".to_string());
    }
    if selector.chars().any(char::is_whitespace) {
        return Err("unexpected argument".to_string());
    }
    Ok(TuiExecRequest {
        verb,
        selector: selector.to_string(),
    })
}

pub(crate) fn disabled_reason_for(
    dry_run: bool,
    ci: bool,
    stdin_tty: bool,
    stdout_tty: bool,
    term: Option<&str>,
) -> Option<&'static str> {
    if dry_run {
        return Some("dry-run");
    }
    if ci {
        return Some("CI");
    }
    let term_ok = matches!(term, Some(value) if !value.is_empty() && value != "dumb");
    if !term_ok {
        return Some("TERM unavailable or dumb");
    }
    if !stdin_tty || !stdout_tty {
        return Some("non-TTY");
    }
    None
}

pub(crate) fn disabled_reason(flags: &Flags) -> Option<&'static str> {
    let ci = std::env::var("CI")
        .map(|value| !value.is_empty())
        .unwrap_or(false);
    let term = std::env::var("TERM").ok();
    disabled_reason_for(
        flags.dry_run,
        ci,
        io::stdin().is_terminal(),
        io::stdout().is_terminal(),
        term.as_deref(),
    )
}

pub(crate) fn disabled_error(verb: &str, reason: &str) -> String {
    format!(
        "error {}: execution disabled ({})",
        sanitize_terminal_text(verb),
        sanitize_terminal_text(reason)
    )
}

fn selector_command(cmd: &str) -> bool {
    matches!(cmd, "plan" | "describe" | "explain" | "dependents")
}

pub(crate) fn classify_line(line: &str, flags: &Flags, disabled: Option<&str>) -> TuiAction {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return TuiAction::None;
    }
    if matches!(trimmed, "q" | "quit" | "exit") {
        return TuiAction::Quit;
    }
    if trimmed == "help" {
        return TuiAction::Print(crate::tui::render_help(disabled));
    }
    let (cmd, selector) = match trimmed.split_once(char::is_whitespace) {
        Some((cmd, rest)) => (cmd, Some(rest.trim()).filter(|value| !value.is_empty())),
        None => (trimmed, None),
    };
    if is_exec_verb(cmd) {
        return match parse_exec_request(cmd, selector) {
            Err(error) => {
                TuiAction::Print(format!("error {}: {}", sanitize_terminal_text(cmd), error))
            }
            Ok(request) => match disabled {
                Some(reason) => TuiAction::Print(disabled_error(request.verb, reason)),
                None => TuiAction::Exec(request),
            },
        };
    }
    if !READ_ONLY_COMMANDS.contains(&cmd) {
        return TuiAction::Print(format!(
            "error {}: unknown TUI command; type help for commands",
            sanitize_terminal_text(cmd)
        ));
    }
    if selector_command(cmd) && selector.is_none() {
        return TuiAction::Print(format!(
            "error {}: selector is required",
            sanitize_terminal_text(cmd)
        ));
    }
    if !selector_command(cmd) && selector.is_some() {
        return TuiAction::Print(format!(
            "error {}: unexpected argument",
            sanitize_terminal_text(cmd)
        ));
    }
    match query_data(cmd, selector, flags) {
        Ok(data) => TuiAction::Print(render_query(cmd, &data)),
        Err(error) => TuiAction::Print(render_error(cmd, &error)),
    }
}

/// Execute an enabled request through the current CLI binary (implemented in Task 3).
pub(crate) fn run(flags: &Flags, request: &TuiExecRequest, output: &mut dyn Write) -> i32 {
    if flags.dry_run {
        let _ = writeln!(output, "{}", disabled_error(request.verb, "dry-run"));
        return 1;
    }
    let _ = writeln!(
        output,
        "error {}: execution unavailable",
        sanitize_terminal_text(request.verb)
    );
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_verb_matrix_and_parser_errors() {
        for verb in ["build", "test", "pack", "run", "clean"] {
            assert!(is_exec_verb(verb));
            let req = parse_exec_request(verb, Some("target:python")).unwrap();
            assert_eq!(req.verb, verb);
            assert_eq!(req.selector, "target:python");
        }
        for verb in ["schema", "list", "graph", "help", "quit", "unknown", ""] {
            assert!(!is_exec_verb(verb));
        }
        assert_eq!(
            parse_exec_request("build", None).unwrap_err(),
            "selector is required"
        );
        assert_eq!(
            parse_exec_request("build", Some("  ")).unwrap_err(),
            "selector is required"
        );
        assert_eq!(
            parse_exec_request("build", Some("-dry")).unwrap_err(),
            "invalid selector"
        );
        assert_eq!(
            parse_exec_request("build", Some("target:a\x1b")).unwrap_err(),
            "invalid selector"
        );
        assert_eq!(
            parse_exec_request("build", Some("target:a extra")).unwrap_err(),
            "unexpected argument"
        );
        assert_eq!(
            parse_exec_request("schema", Some("target:a")).unwrap_err(),
            "unknown execution verb"
        );
    }

    #[test]
    fn gate_precedence_and_reasons_are_exact() {
        assert_eq!(
            disabled_reason_for(false, false, true, true, Some("xterm")),
            None
        );
        assert_eq!(
            disabled_reason_for(true, true, false, false, None),
            Some("dry-run")
        );
        assert_eq!(
            disabled_reason_for(false, true, true, true, Some("xterm")),
            Some("CI")
        );
        assert_eq!(
            disabled_reason_for(false, true, false, false, None),
            Some("CI")
        );
        assert_eq!(
            disabled_reason_for(false, false, true, true, None),
            Some("TERM unavailable or dumb")
        );
        assert_eq!(
            disabled_reason_for(false, false, true, true, Some("")),
            Some("TERM unavailable or dumb")
        );
        assert_eq!(
            disabled_reason_for(false, false, true, true, Some("dumb")),
            Some("TERM unavailable or dumb")
        );
        assert_eq!(
            disabled_reason_for(false, false, false, true, Some("xterm")),
            Some("non-TTY")
        );
        assert_eq!(
            disabled_reason_for(false, false, true, false, Some("xterm")),
            Some("non-TTY")
        );
        assert_eq!(
            disabled_reason_for(false, false, true, false, None),
            Some("TERM unavailable or dumb")
        );
        assert_eq!(
            disabled_error("run", "non-TTY"),
            "error run: execution disabled (non-TTY)"
        );
        assert_eq!(
            disabled_error("build", "dry-run"),
            "error build: execution disabled (dry-run)"
        );
    }

    #[test]
    fn classify_line_routes_queries_exec_and_help() {
        let flags = Flags::default();
        assert_eq!(classify_line("", &flags, None), TuiAction::None);
        assert_eq!(classify_line("quit", &flags, None), TuiAction::Quit);
        assert!(matches!(
            classify_line("help", &flags, Some("CI")),
            TuiAction::Print(text) if text.contains("execution: disabled (CI)")
        ));
        assert_eq!(
            classify_line("build target:a", &flags, Some("non-TTY")),
            TuiAction::Print("error build: execution disabled (non-TTY)".into())
        );
        assert_eq!(
            classify_line("build -x", &flags, None),
            TuiAction::Print("error build: invalid selector".into())
        );
        assert_eq!(
            classify_line("run task:hello", &flags, None),
            TuiAction::Exec(TuiExecRequest {
                verb: "run",
                selector: "task:hello".into()
            })
        );
        assert!(matches!(
            classify_line("frobnicate", &flags, None),
            TuiAction::Print(text) if text.contains("unknown TUI command")
        ));
    }
}
