//! Portable per-platform lock, RFC 8785 canonical identity, and locked/frozen modes.
//!
//! The portable lock records resolution only: declared input digests, target graph
//! digests, adapter contract ids, logical provider/tool identities, embedded QuickJS
//! version + snapshot, and the artifact plan. Host paths/executable digests live in
//! `.polyorch/local-state.json`/provenance, never in the lock. Resolution identity is
//! the RFC 8785 JCS canonicalization of the lock document minus top-level `generatedBy`,
//! so whitespace reformatting and informational CLI/adapter patch versions do not churn
//! the lock.

#![allow(clippy::result_large_err)]

use polyorch_config as _;

pub mod jcs;
pub mod mode;
pub mod model;
pub mod portable;

mod error;

pub use error::codes;
pub use jcs::jcs;
pub use mode::{
    canonical_identity_of_projection, check_mode, resolve_dev_override, verify_lock,
    verify_projection, DevOverride, DevOverrideSource, EnvironmentAvailability, Mode,
    ProjectionSource, ProviderKind, ProviderSelection, ProviderStatus, ToolAvailability,
};
pub use model::{
    digest_json_jcs, digest_sha256, digest_sha256_bytes, is_sha256_digest, update_lock_file,
    AdapterContract, ArtifactPlanEntry, EnvironmentLock, GeneratedBy, InputDigests, LockInputs,
    Lockfile, PlatformLock, PluginIdentity, PluginKind, ProviderLock, Providers, ScriptEngine,
    ToolIdentity, ToolSource, LOCK_SCHEMA_VERSION, QUICKJS_ENGINE_NAME, QUICKJS_SNAPSHOT_DIGEST,
    QUICKJS_SNAPSHOT_SHA256, QUICKJS_VERSION,
};
pub use polyorch_core::diag::{Diagnostic, PolyError, Result};
pub use portable::{
    contains_host_observations, contains_host_observations_json, validate_portable,
    validate_portable_json,
};

/// Canonical RFC 8785 JCS identity over the lock's resolution projection
/// (document minus top-level `generatedBy`).
pub fn canonical_identity(lock: &Lockfile) -> String {
    jcs(&lock.resolution_projection())
}
