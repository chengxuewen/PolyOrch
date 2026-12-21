# PolyOrch Modules — Overview

> Internals reference for the next-generation replacement (D56-D65). Read
> [`../architecture.md`](../architecture.md) first. These documents describe target
> contracts; Phase 0a foundation is in progress on branch `next`, with product
> implementation starting after G0b freeze. The old CMake helper surface lives on the old
> line, maintenance-only (D61/R1), and its historical function reference lives in git
> history/old line, not in the new module contract.

## Target Implementation Form

PolyOrch is a standalone Rust workspace producing the `polyorch` CLI binary. It is a
direct replacement without a compatibility layer over the old CMake helper surface.
Delivery is staged (D64 #13): Phase 0a decisions/basis -> 0b schema-freeze gate; Phase 1a
core vertical slice -> 1b release/adoption; Phase 2a-1 external protocol/fixtures ->
2a-2 providers/store/parallel/attestations/exporters; 2b adapters; 2c platforms; Phase 3
measured-trigger candidates. v0.1.0 targets Linux x64 + Pixi with built-in Cargo, CMake,
and process adapters.

```text
Cargo.toml                       # workspace; license = "MIT OR Apache-2.0"
Cargo.lock                       # committed workspace dependency lock (D65)
rust-toolchain.toml              # pinned Rust toolchain + rustfmt/clippy (D65)
bootstrap.sh                     # sole contributor bootstrap; v1 Linux x64 (D65)
CONTRIBUTING.md                  # contributor onboarding (Phase 1b; D65)
LICENSE-APACHE / LICENSE-MIT
THIRD_PARTY_NOTICES              # incl. vendored QuickJS MIT notices
vendor/quickjs/                  # official Bellard QuickJS 2026-06-04 snapshot + patches
crates/
  polyorch-cli/                  # binary entry, CLI/JSON/events/exit codes, leaf fs ops
  polyorch-core/                 # model, graph, planner, scheduler, operations, fs layer, provenance
  polyorch-config/               # polyorch.toml parser + JSON schema export
  polyorch-lock/                 # portable lock schema, canonical digest, locked/frozen checks
  polyorch-script/               # embedded QuickJS engine, JS host API, isolated runner
  polyorch-adapters/             # built-in cargo, cmake, process adapters (v1)
  polyorch-providers/            # built-in pixi/system environment provider (v1)
schemas/
  polyorch.schema.json           # config (schema)
  polyorch-lock.schema.json      # lock (schemaVersion)
  query.schema.json              # query envelope + per-command data
  events.schema.json             # NDJSON events
  diagnostics.json               # diagnostic registry
  diagnostics.schema.json        # diagnostic object/registry schema
  provenance.schema.json         # provenance + artifact records
tests/
  contract/                      # fake in-process + external four-face fixtures
  fixtures/                      # CMake + Cargo + Pixi + embedded JS script workspaces
  negative/                      # locked/frozen drift, invalid config, security, dirty
  golden/                        # schema/query/event snapshots
tools/                           # JS/ES module task glue (embedded QuickJS; release wrapper)
.github/workflows/               # CI/release (Linux x64 first; C build for vendored QuickJS)
.polyorch/                       # gitignored runtime state: runs/<id>/... + local-state.json
```

The core is a single Rust binary with pinned official Bellard QuickJS `2026-06-04`
statically linked (D64 #6). No external Python/Lua/Node runtime is bundled/required for
orchestration scripts; native build tools/project deps come from EnvironmentProvider
(Pixi/system v1) or host. Building from source requires a C compiler; releases are
self-contained. Host observations (tool paths/digests) live in local state/provenance,
not in the portable committed lock (D64 #1).

## Module Areas

| Area | Responsibility |
|---|---|
| Config/model/graph/planner | Closed static TOML schema v1 (single-provider bindings/platform_sets/plugins table), typed needs/canonical artifact refs/locator handoff, platform slices, deterministic topological+lexicographic plan, readonly vs configure probes |
| Built-in operations/filesystem | Single Rust op registry (`fs.copy`/`fs.link`) + host fs primitives over fd-relative confinement layer (openat2/dirfd fallback), fd-safe copy/link/atomic rules, secure archive extraction, workspace write lock, private run dirs |
| Script runtime | Pinned QuickJS runner subprocess, limits/determinism/workspace-only modules, `polyorch.fs`/task context/logging/errors, generated `.d.ts`, fuzz/ASan/update/notices policy |
| Extension faces | BuildAdapter/EnvProvider/DepProvider/ExecProvider with capability cards, provider contribution protocol, artifact handoff; first-party Rust traits; Phase 2a-1 external four-face JSON-RPC 2.0/stdio spec + fixtures; `[plugins.<id>]` explicit config/pinning/trust |
| Lock/platform/provenance | Portable per-platform resolution lock (JCS, logical tool identity, concrete QuickJS, no output digests/host paths), locked/frozen honest tiers/readonly probes, structured platform prerequisites/Linux checks, core-computed canonical tree SHA-256 provenance/artifacts, streaming literal redaction, exact release guard |
| Interface/contracts | Unified selectors/commands/flags (incl init/doctor/dependents/clean/fs), four versioned contracts/schema files, query single JSON always, execution NDJSON ending runFinished, diagnostics registry/help/CI gate, 0–3 exit/status matrix, release wrapper/notices/benchmark protocol, contributor bootstrap contract, docs/governance |

## Modules

| Module | Covers |
|---|---|
| [`01-contract.md`](./01-contract.md) | Authority, closed config schema, tasks/operations/JS runtime, adapter/provider/plugin contracts, platform/Linux, lock/provenance/schema contracts |
| [`02-dependency-workflow.md`](./02-dependency-workflow.md) | How a project depends on PolyOrch (release/wrapper/dev override), fresh-CI prerequisites, contributor bootstrap, branch/cutover, phases |
| [`03-error-model.md`](./03-error-model.md) | Exit/status matrix, diagnostics registry/object/help, failure policy |
| [`04-testing-strategy.md`](./04-testing-strategy.md) | Planned Phase 0b gate + unit/contract/integration/negative/golden/release/plugin/protocol tests and C0 discipline |
| [`05-surface-inventory.md`](./05-surface-inventory.md) | Target CLI/query/event/diagnostic/schema/JS host/plugin surface (planned, not shipped) |
| [`06-thirdparty-face.md`](./06-thirdparty-face.md) | External plugin config/pinning/trust, four-face JSON-RPC protocol, freeze fixtures |

## Related Documents

- [`../architecture.md`](../architecture.md) — design baseline
- [`../README.md`](../README.md) — documentation index
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) — detailed contracts
- [`../plans/next-gen-orchestrator/PLAN.md`](../plans/next-gen-orchestrator/PLAN.md) — phases 0a/0b/1a/1b/2a-1/2a-2/2b/2c/3
- [`../derived/outline.md`](../derived/outline.md) — goals and roadmap summary
