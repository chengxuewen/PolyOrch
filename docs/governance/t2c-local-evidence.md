# Phase 2c Local Scope Evidence (2026-12-22)

The user ruled to defer the named platform CI runner parts of Phase 2c (Linux arm64,
macOS, Windows) pending runner ownership/cost; see `docs/governance/lr7-deferrals.md`.
This record covers only the locally verifiable foundation and IDE adapter scope.
G2c is **not** claimed passed while T2C-1..3 runner/platform evidence remains pending.

Candidate commit: `272ea76`.

- **T2C-1 foundation (local scope):**
  - config schema/parser: optional target/task `prerequisites` closed object
    (`libc`, `glibc_min`, `libstdcxx_min`, `linux_kernel_min`, `distro_constraint`),
    matching artifact/provenance `platformPrereqs`; schema fixtures valid/invalid and
    config parser tests (`platform-prerequisites.json`,
    `platform-prerequisites-invalid.json`, `config_parser.rs`).
  - host probe: `HostPlatform::probe_host()` reports `Option<LibcFamily>` (unknown on
    non-Linux hosts), glibc version, libstdc++ GLIBCXX/CXXABI maxima from ELF verdef,
    kernel prefix, os-release id/version; ELF64 parser handles verneed GLIBC/GLIBCXX/
    CXXABI, verdef host library versions, interpreter static/musl/glibc, e_machine and
    class checks; static libc prerequisites skip libc checks while dynamic C++ families
    are still checked independently.
  - pre-execution check: active plan nodes are checked against the probed host before
    lock/provider/execution work; unmet prerequisites fail exit 2 with
    `POLYORCH_PLATFORM_PREREQUISITE_UNSATISFIED` and detail, unknown platform exit 2
    with `POLYORCH_CONFIG_UNKNOWN_PLATFORM`, `requires_host` or host/platform mismatch
    exit 3 with `POLYORCH_PLATFORM_UNSUPPORTED_CAPABILITY`; `doctor` reports host
    probe facts plus target `requires_host`/prerequisite failures.
  - negative proofs: incompatible libc/glibc/kernel/distro fail before marker/lock
    writes; static requirement passes; cross-architecture ELF rejected; non-ELF binary
    with ELF prerequisites rejected; derived `GLIBC_2.99` raises above a lower explicit
    `libc=glibc` declaration; non-Linux unknown libc rejects prerequisites; unknown
    platform/unsupported host matrix tested in `crates/polyorch-cli/tests/t2c_platform.rs`
    and core/config tests.
  - artifact import wiring (follow-up, 2026-12-22): produced artifacts from successful
    tasks with existing workspace-relative regular-file locators are inspected via
    `PlatformPrereqs::inspect_binary` before import; ELF-derived `prerequisites` are
    recorded on `taskArtifact` events and provenance artifact records, and a
    host-incompatible or malformed produced ELF fails the run exit 2 with stable
    PLATFORM diagnostics (locator message prefix plus task context) and is not emitted
    as `taskArtifact`, added to provenance artifacts, or included in `outputsDigest`.
    Symlink artifacts are digested as symlinks and not probed as ELF targets; failed
    tasks keep their original failure diagnostics (artifact validation is skipped).
    Test:
    `crates/polyorch-cli/tests/t2c_platform.rs::artifact_elf_prerequisites_are_recorded_and_incompatible_artifacts_are_rejected`
    (positive static ELF artifact recorded with derived prerequisites;
    cross-architecture ELF artifact rejected exit 2 with no artifact exposure, empty
    provenance artifacts, and absent outputsDigest; symlink artifact accepted without
    prerequisites). Non-ELF artifacts without declared ELF prerequisites are accepted
    and not probed. Remaining T2C-1 scope still pending: named Linux arm64 CI runner
    evidence (deferred pending owner/cost); G2c remains pending.

- **T2C-4 IDE thin CLI/JSON adapter:**
  - `polyorch ide <query> [selector]` supports only read-only query commands
    (`schema/list/graph/plan/describe/doctor/artifacts/explain/dependents`), always
    emits one stable query JSON envelope, rejects execution/extra arguments with usage
    exit 2, disables doctor subprocess probes, has no LSP/DAP server/duplicate engine/
    credential ownership, and emits identical data to the corresponding CLI query
    envelope; ordering MCP (2a-2) -> TUI (2b) -> IDE (2c) is documented and tested.
  - tests: `crates/polyorch-cli/tests/t2c_ide.rs`; unit coverage in `ide.rs` via CLI
    smoke.

Not claimed: Linux arm64/macOS/Windows runner ownership/cost, platform CI smoke,
platform support beyond local Linux x64, or T2C-2/T2C-3 implementation.
