# PolyOrch Modules — Overview

> Internals reference for the next-generation replacement (D56-D62). Read
> [`../architecture.md`](../architecture.md) first: it carries the invariants, target
> system overview, and policy boundaries. These documents describe target contracts; the
> implementation is not started yet. The old CMake helper surface on this branch is
> maintenance-only (D61/R1) and its historical function reference is retained in git
> history and the old line, not part of the new module contract.

## Target Implementation Form

PolyOrch is a standalone Rust workspace producing the `polyorch` CLI binary. It is a
direct replacement with no compatibility layer over the old CMake helper surface. Phase 1
(v0.1.0) targets Linux x64 + Pixi with built-in Cargo, CMake, and process adapters.

```text
Cargo.toml                       # workspace; license = "MIT OR Apache-2.0"
LICENSE-APACHE / LICENSE-MIT
crates/
  polyorch-cli/                  # binary entry, CLI/JSON/events/exit codes, leaf fs ops
  polyorch-core/                 # model, graph, planner, scheduler, operations, provenance
  polyorch-config/               # polyorch.toml parser + JSON schema export
  polyorch-lock/                 # lock schema, canonical digest, locked/frozen checks
  polyorch-script/               # embedded QuickJS engine, JS host API, isolated runner
  polyorch-adapters/             # built-in cargo, cmake, process adapters (v1)
  polyorch-providers/            # built-in Pixi environment provider (v1); later providers
schemas/
  polyorch.schema.json
  polyorch-lock.schema.json
  events.schema.json
  diagnostics.schema.json
tests/
  contract/                      # fake adapter/provider contract fixtures
  fixtures/                      # CMake + Cargo + Pixi + embedded JS script workspaces
  negative/                      # locked/frozen drift, invalid config, security, dirty
tools/                           # JS/ES module task glue (embedded QuickJS; release wrapper)
.github/workflows/               # CI and release (Linux x64 first; C build for vendored QuickJS)
```

The core is a single Rust binary with vendored, statically linked QuickJS for JS script
tasks. No external Python/Lua/Node runtime is bundled or required for PolyOrch
orchestration scripts; native build tools and project dependencies come from the selected
EnvironmentProvider/host. Building PolyOrch from source requires a C compiler for
vendored QuickJS; end-user releases are self-contained.

## Module Areas

| Area | Responsibility |
|---|---|
| Config/model/graph/planner | Static TOML validation, explicit bindings, typed `needs`, target/artifact graph, platform matrix, deterministic topological+lexicographic plan |
| Built-in operations | One Rust implementation per atomic op (`fs.copy`, `fs.link`), exposed as TOML task, leaf CLI command, and generated JS host binding; no archive/package implementation |
| Script runtime | Embedded QuickJS runner subprocess, resource limits/cancellation, workspace-confined host fs/task context, JS/ES modules (`runtime = "js"`), provenance |
| Extension faces | BuildAdapter, Toolchain/EnvironmentProvider, DependencyProvider, ExecutionProvider; first-party Rust traits; Phase 2 external JSON-RPC 2.0/stdio |
| Lock/platform/provenance | `polyorch.lock` resolution/plan only (no output digests), JCS canonicalization, locked/frozen modes, structured platform prerequisites + Linux checks, provenance |
| Interface/contracts | CLI queries/events, diagnostics registry, schema versions, release/wrapper, branch/cutover rules |

## Modules

| Module | Covers |
|---|---|
| [`01-contract.md`](./01-contract.md) | Authority, configuration, task/operation, adapter/provider, lock/provenance, schema contracts |
| [`02-dependency-workflow.md`](./02-dependency-workflow.md) | How a project depends on PolyOrch (release/wrapper/dev override), branch and co-development workflow |
| [`03-error-model.md`](./03-error-model.md) | Exit codes, diagnostics registry, fail-hard vs explicit SKIP, platform/frozen failures |
| [`04-testing-strategy.md`](./04-testing-strategy.md) | Planned unit/contract/integration/negative/release test layers and C0 negative-proof discipline |
| [`05-surface-inventory.md`](./05-surface-inventory.md) | Target CLI/operation/JS host/schema surface (planned, not shipped) |
| [`06-thirdparty-face.md`](./06-thirdparty-face.md) | External DependencyProvider/ExecutionProvider/JSON-RPC extension design |

## Related Documents

- [`../architecture.md`](../architecture.md) — design baseline
- [`../README.md`](../README.md) — documentation index
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) — detailed contracts
- [`../plans/next-gen-orchestrator/PLAN.md`](../plans/next-gen-orchestrator/PLAN.md) — implementation phases
- [`../derived/outline.md`](../derived/outline.md) — goals and roadmap summary
