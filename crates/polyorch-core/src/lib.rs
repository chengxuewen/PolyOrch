//! PolyOrch core: diagnostics, graph planning, platform/ELF checks,
//! fd-relative filesystem operations, digests/redaction/provenance/release guard,
//! and scheduler/workspace lifecycle helpers.

// Diagnostic objects are intentionally carried by value in PolyError.
#![allow(clippy::result_large_err)]

pub mod archive;
pub mod device;
pub mod device_artifact;
pub mod device_lock;
pub mod device_spawn;
pub mod diag;
pub mod digest;
pub mod elf;
pub mod event_log;
pub mod fs;
pub mod glob;
pub mod graph;
pub mod install;
pub mod local_state;
pub mod parallel;
pub mod platform;
pub mod plugin;
pub mod provenance;
pub mod redact;
pub mod release;
pub mod scheduler;
pub mod state_fs;

pub use diag::{
    Diagnostic, PolyError, Result, Severity, EXIT_FAILURE, EXIT_SUCCESS, EXIT_UNSUPPORTED,
    EXIT_VALIDATION,
};
pub use graph::{build_plan, dependents, explain, ArtifactPlanEntry, Explanation, Plan, PlanNode};
pub use platform::{
    is_canonical_platform, DistroConstraint, HostPlatform, LibcFamily, PlatformPrereqs,
};
pub use provenance::{
    ArtifactClassification, Origin, ProvenanceBuilder, RunMode, RunStatus, TaskKind,
    QUICKJS_SNAPSHOT, QUICKJS_VERSION,
};
pub use redact::{RedactionStream, SecretRedactor};

#[cfg(test)]
pub(crate) static PROCESS_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
