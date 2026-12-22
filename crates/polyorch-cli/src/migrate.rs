//! Explicit schema migration contract scaffold (no implicit/auto-edit migrations).

use serde_json::json;

use polyorch_core::diag::{Diagnostic, PolyError};

pub(crate) const CURRENT_CONFIG_SCHEMA: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Migration {
    pub from: u32,
    pub to: u32,
    pub id: &'static str,
}

/// Version dispatch table. v1 has no schema migrations: any invocation is an
/// explicit refusal with no file writes.
pub(crate) const MIGRATIONS: &[Migration] = &[];

pub(crate) fn migration_table() -> serde_json::Value {
    serde_json::Value::Array(
        MIGRATIONS
            .iter()
            .map(|m| json!({"from": m.from, "to": m.to, "id": m.id}))
            .collect(),
    )
}

pub(crate) fn dispatch(from: u32, to: u32) -> Result<&'static Migration, PolyError> {
    if let Some(found) = MIGRATIONS.iter().find(|m| m.from == from && m.to == to) {
        return Ok(found);
    }
    Err(PolyError::validation(
        Diagnostic::error(
            "POLYORCH_CONFIG_MIGRATION_UNSUPPORTED",
            format!(
                "no explicit migration applies from config schema {from} to {to} (current schema is {CURRENT_CONFIG_SCHEMA})"
            ),
        )
        .with_help(
            "polyorch migrate never rewrites files implicitly; edit polyorch.toml explicitly or use a future registered migration.",
        )
        .with_detail(json!({
            "from": from,
            "to": to,
            "currentSchema": CURRENT_CONFIG_SCHEMA,
            "available": MIGRATIONS.iter().map(|m| json!({"from": m.from, "to": m.to, "id": m.id})).collect::<Vec<_>>(),
        })),
    ))
}
