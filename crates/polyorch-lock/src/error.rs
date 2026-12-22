//! Lock/frozen diagnostic codes and error construction helpers.

use polyorch_core::diag::{Diagnostic, PolyError};

/// Immutable diagnostic codes used by the lock crate (schemas/diagnostics.json).
pub mod codes {
    pub const LOCK_MISSING: &str = "POLYORCH_LOCK_MISSING";
    pub const LOCK_MISMATCH: &str = "POLYORCH_LOCK_MISMATCH";
    pub const LOCK_INPUT_DIGEST_MISMATCH: &str = "POLYORCH_LOCK_INPUT_DIGEST_MISMATCH";
    pub const LOCK_TARGET_GRAPH_MISMATCH: &str = "POLYORCH_LOCK_TARGET_GRAPH_MISMATCH";
    pub const LOCK_ADAPTER_CONTRACT_MISMATCH: &str = "POLYORCH_LOCK_ADAPTER_CONTRACT_MISMATCH";
    pub const LOCK_PROVIDER_MISMATCH: &str = "POLYORCH_LOCK_PROVIDER_MISMATCH";
    pub const LOCK_QUICKJS_VERSION_MISMATCH: &str = "POLYORCH_LOCK_QUICKJS_VERSION_MISMATCH";
    pub const LOCK_QUICKJS_SNAPSHOT_MISMATCH: &str = "POLYORCH_LOCK_QUICKJS_SNAPSHOT_MISMATCH";
    pub const LOCK_HOST_PATH_FORBIDDEN: &str = "POLYORCH_LOCK_HOST_PATH_FORBIDDEN";
    pub const LOCK_OUTPUT_DIGEST_FORBIDDEN: &str = "POLYORCH_LOCK_OUTPUT_DIGEST_FORBIDDEN";

    pub const FROZEN_PROVIDER_NOT_VERIFIABLE: &str = "POLYORCH_FROZEN_PROVIDER_NOT_VERIFIABLE";
    pub const FROZEN_SYSTEM_SUBSTITUTION_REJECTED: &str =
        "POLYORCH_FROZEN_SYSTEM_SUBSTITUTION_REJECTED";
    pub const FROZEN_DEV_OVERRIDE_REJECTED: &str = "POLYORCH_FROZEN_DEV_OVERRIDE_REJECTED";
    pub const FROZEN_TOOL_MISSING: &str = "POLYORCH_FROZEN_TOOL_MISSING";
    pub const FROZEN_ENVIRONMENT_NOT_MATERIALIZED: &str =
        "POLYORCH_FROZEN_ENVIRONMENT_NOT_MATERIALIZED";
    pub const FROZEN_NETWORK_FORBIDDEN: &str = "POLYORCH_FROZEN_NETWORK_FORBIDDEN";
    pub const TOOL_VERSION_MISMATCH: &str = "POLYORCH_TOOL_VERSION_MISMATCH";
}

pub(crate) fn lock_error(code: &'static str, message: impl Into<String>) -> PolyError {
    PolyError::validation(Diagnostic::error(code, message))
}

pub(crate) fn lock_error_help(
    code: &'static str,
    message: impl Into<String>,
    help: impl Into<String>,
) -> PolyError {
    PolyError::validation(Diagnostic::error(code, message).with_help(help))
}
