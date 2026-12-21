# Project Outline

> **Authoritative for goals, non-goals, and the product roadmap summary.** Based on the
> next-generation architecture decisions D56-D62; the tracked implementation plan is
> [`../plans/next-gen-orchestrator/PLAN.md`](../plans/next-gen-orchestrator/PLAN.md).
> Implementation has not started; roadmaps are not claims of shipped behavior. The frozen
> v1.0 record's goals/milestones are historical.

## Goals

1. **One scalable orchestration entry for polyglot monorepos.** A Rust CLI (`polyorch`)
   and static TOML (`polyorch.toml`) connect heterogeneous native projects without
   replacing their build systems or package managers.
2. **Native tools stay authoritative.** CMake, Cargo, dotnet, Gradle, Flutter, Colcon,
   package managers, and container engines retain compilation, linking, packaging,
   dependency resolution, and internal build graph ownership; PolyOrch orchestrates
   connection, order, environment, validation, and provenance.
3. **Explicit, auditable, reproducible orchestration.** Canonical platform IDs, explicit
   bindings and typed cross-target `needs`, lock/frozen modes, RFC 8785 JCS canonical
   digests, immutable diagnostics, structured events, and release integrity are built in.
4. **Orthogonal extension faces.** BuildAdapter, Toolchain/EnvironmentProvider,
   DependencyProvider, and ExecutionProvider compose independently; first-party traits in
   v1 and third-party JSON-RPC 2.0/stdio in Phase 2.
5. **Self-contained, single-stack scripting.** Embedded QuickJS runs JS script tasks in an
   isolated same-binary runner; built-in atomic operations (`copy`, `link`) have one Rust
   implementation exposed to TOML tasks, leaf CLI commands, and generated JS host bindings.
6. **Explicit environment and Linux compatibility.** Host-first tool discovery with a
   narrow explicit managed store; structured platform prerequisites and pre-run checks
   for glibc/libstdc++/libc/kernel/distro/OS requirements.
7. **Evidence-gated evolution.** Caching, affected analysis, remote execution, CAS/Bundle,
   TUI/Web, extra languages/platforms, and additional config languages start only with
   real fixtures, CI runners, or measured triggers and a new ruling (D61/R6, D62/S2-S5).

## Non-Goals

- Replacing native build systems, package managers, linkers, or container engines.
- Reimplementing native build graphs, compiler flags, dependency resolution, or package
  formats in PolyOrch core.
- A compatibility shim over the old CMake helper surface or Xmake/Lua addon form (D16,
  D56-D61); the old line stays maintenance-only until v0.1.0 cutover/archival.
- Bundling external Python/Node/Lua orchestration runtimes, compilers, container engines,
  or managed toolchains in v1; Boa is rejected; Starlark remains backlog-only.
- Inferring cross-target graph edges from native manifests or adding TOML condition/
  interpolation languages in v1.
- v1 task-result caching, CAS/Bundle export/import, TUI/Web/IDE clients, or signing/
  distribution channels (Phase 2/3 boundaries).

## Architecture Summary

| Layer / module | Responsibility |
|---|---|
| CLI and machine interface | `polyorch` commands, single-JSON queries, NDJSON execution events, diagnostics/exit codes, leaf `fs` operations; clients are thin (MCP before IDE, TUI Phase 2, Web deferred) |
| Core model / graph / planner | Static TOML schema, explicit bindings/typed `needs`, target/artifact graph, platform matrix, deterministic planner/scheduler |
| Built-in operations | Single Rust registry for `fs.copy`/`fs.link`, exposed as TOML tasks, leaf CLI, generated JS host bindings; no archive/package implementation |
| Embedded script runtime | Vendored static QuickJS, JS/ES module tasks (`runtime = "js"`), same-binary isolated runner, limits, workspace-confined host fs/task context |
| Providers and adapters | BuildAdapter (v1 CMake/Cargo/process; later by fixture order), EnvironmentProvider (Pixi v1 + explicit system; Phase 2 narrow `pixi`/`uv` store), DependencyProvider (Phase 2 vcpkg/Conan), ExecutionProvider (host v1; Phase 2 Docker/Podman) |
| Lock / platform / provenance | Lock resolution/plan only (no output digests), locked/frozen modes, structured platform prerequisites, Linux compatibility checks, provenance with script/engine/env/input/output metadata |
| Governance contract | Versioned JSON schemas, immutable diagnostic-code registry `POLYORCH_<AREA>_<SLUG>`, additive same-major schema evolution, release trust/channel boundaries |

## Roadmap Summary (Tracked in PLAN)

| Phase | Scope | Status |
|---|---|---|
| Phase 0 | Branch topology (`next`, old line maintenance-only), dual license, Rust workspace skeleton with vendored QuickJS build lane, draft schemas/diagnostic registry, CLI contract tests, benchmark harness skeleton, cutover/migration policy | Not started |
| Phase 1 / v0.1.0 | Linux x64 + Pixi; Cargo/CMake/process adapters; `copy`/`link` operations and QuickJS JS scripts; explicit typed graph; lock/locked/frozen; task security; diagnostics/schema versions; sequential scheduler; host PATH discovery; release archive/checksum/wrapper; Linux baseline metadata; provenance | Not started |
| Phase 2a | External JSON-RPC 2.0/stdio protocol freeze+fixtures; vcpkg/Conan; Docker/Podman; narrow managed store (`pixi`/optional `uv`); `--jobs N` parallel scheduler; attestations + first demanded channel | Not started |
| Phase 2b | Adapters in real-fixture order: Python PEP 517/uv → Node/pnpm → dotnet/NuGet → Gradle/Android → Flutter/Dart → SwiftPM/xcodebuild → Colcon/ROS 2; LuaRocks only real rockspec; Xrepo only real demand | Not started |
| Phase 2c | Linux arm64 → macOS → Windows x64 with CI runner evidence; structured prerequisite probe/ELF validation; MCP first, TUI thin client after contract stability, Web deferred | Not started |
| Phase 3 | Measured-trigger candidates only: task cache, affected analysis, remote execution/cache, WASM plugins, offline mirrors/SBOM, Bundle/CAS + future CacheBackend/BundleStore, Starlark/Pkl/CUE, selective Bazel/Buck2 evaluation; benchmark 100/1k/10k targets before SLOs | Not started |

## Doc Map

| Doc | Primary content |
|---|---|
| [Whitepaper](../whitepaper.md) | Frozen v1.0 record (historical; not the working authority) |
| [Documentation Index](../README.md) | Navigation and reading paths |
| [Architecture Design](../architecture.md) | Target architecture baseline, invariants, diagrams, platform/Linux compatibility, phases |
| [Module Reference](../modules/00-overview.md) | Core crate/module structure and contracts |
| [Adapters and Providers](./adapters.md) | Four extension faces, v1/Phase 2 adapter and provider scope |
| [Environment, Platforms, Dependencies](./environment.md) | QuickJS script stack, Pixi/host-first tools, platform prerequisites/Linux compatibility |
| [CLI and Configuration](./cli.md) | Target command surface, `polyorch.toml` schema/rules/tasks, locked/frozen modes |
| [Naming](./naming.md) | Brand naming history, PBOS, rejected candidates |
| [Competitive Analysis](./competitive-analysis.md) | Positioning and comparison summary (sourced, conservative) |
| [Next-Generation Design](../plans/next-gen-orchestrator/DESIGN.md) | Detailed contracts, schemas, protocol, tests, release design, C2 evidence |
| [Next-Generation Plan](../plans/next-gen-orchestrator/PLAN.md) | Tracked phases, acceptance, risks, open items |

## Related Docs

- [`../architecture.md`](../architecture.md)
- [`../plans/next-gen-orchestrator/PLAN.md`](../plans/next-gen-orchestrator/PLAN.md)
- [`../plans/next-gen-orchestrator/WHITEPAPER.md`](../plans/next-gen-orchestrator/WHITEPAPER.md)
- [`../README.md`](../README.md)
