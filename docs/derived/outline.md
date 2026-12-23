# Project Outline

> **Authoritative for goals, non-goals, and roadmap summary.** Based on D56-D65; tracked
> implementation plan is [`../plans/next-gen-orchestrator/PLAN.md`](../plans/next-gen-orchestrator/PLAN.md).
> Phases 0a-2b passed locally on branch `next` (G2b 2026-12-22); Phase 2c local
> prerequisite/ELF and IDE scope landed, while named platform CI runners remain
> deferred pending owner/cost; T3-0 opt-in metrics basis landed and T3-9 threshold policy
> ruled, while T3-1..8 remain trigger/ruling-gated. D78 adds the tracked public five-stack example workspace, repo-root
> dogfood configuration, and executable TUI target view/execution; D80 upgraded the
> default interactive TTY path to a full-screen thin TUI (ratatui/crossterm;
> `--plain`/disabled line fallback) with terminal/signal lifecycle and automated PTY/unit
> coverage; D81 adds mouse/scrollbar interactions, responsive layouts, a unified
> Workspace Outline (Targets+Tasks plus read-only Environments/Dependencies/Execution
> nodes, Needs/Used by references), log wrap/follow, details scrolling, and a lightweight
> Action Palette; D82 adds `--env` binding display, resolved binding/tool details, and
> pixi-backed root/tutorial defaults with bundled release pixi. Roadmaps are not claims of shipped behavior. The frozen v1.0 record's
> goals/milestones are historical.

## Goals

1. **One scalable orchestration entry for polyglot monorepos.** Rust CLI (`polyorch`) and
   static TOML (`polyorch.toml`) connect native projects without replacing their build
   systems/package managers.
2. **Native tools stay authoritative.** CMake, Cargo, dotnet, Gradle, Flutter, Colcon,
   package managers, container engines retain compilation/linking/packaging/dependency
   resolution/internal graphs; PolyOrch owns connection, ordering, environment, validation,
   provenance.
3. **Explicit, auditable, reproducible orchestration.** Canonical platform IDs +
   `requires_host` + structured prerequisites, explicit typed `needs` and artifact locator
   handoff, portable per-platform lock, locked/frozen honest tiers, core-computed canonical
   tree digests, immutable diagnostics, versioned machine contracts, release integrity.
4. **Orthogonal extension faces with explicit external protocol.** BuildAdapter,
   Toolchain/EnvironmentProvider, DependencyProvider, ExecutionProvider; v1 first-party
   Rust capabilities/cards; Phase 2a-1 normative four-face JSON-RPC/stdio + fake fixtures;
   explicit `[plugins.<id>]` config/pinning/trust.
5. **Self-contained single-stack scripting.** Embedded official Bellard QuickJS
   `2026-06-04` snapshot in an isolated runner with limits/determinism; built-in `copy`/
   `link` + minimal host fs primitives share one Rust fd-relative implementation exposed
   to TOML/leaf CLI/JS host + generated `.d.ts`.
6. **Explicit environment and Linux compatibility.** Host-first tools with narrow Phase
   2a-2 managed store (`pixi`/optional `uv`); Pixi typed binding fields/mode mapping;
   structured platform prerequisites and Linux binary compatibility checks (glibc tuple,
   GLIBCXX/CXXABI families, static/musl, kernel/distro, ELF class/machine).
7. **Evidence-gated evolution.** Caching, affected analysis, remote execution, CAS/Bundle,
   Web/editor plugins, extra languages/platforms, other config languages start only with
   real fixtures/CI runners/measured triggers + new ruling (D80 supplied the ruling for the
   full-screen Workspace Outline thin TUI frontend); Phase 3 measurement formulas use
   opt-in exported events/provenance (no silent telemetry) and an updated benchmark
   protocol with T3-9 same-context 1.5x regression policy (mismatch advisory).

## Non-Goals

- Replacing native build systems, package managers, linkers, container engines.
- Reimplementing native build graphs, compiler flags, dependency resolution, package formats.
- Compatibility shim over old CMake helper surface or Xmake/Lua addon form; old line stays
  maintenance-only until v0.1.0 cutover/archival.
- Bundling external Python/Node/Lua orchestration runtimes, compilers, container engines,
  managed toolchains/plugins; Boa rejected; Starlark backlog-only.
- Inferring cross-target graph edges from native manifests or adding TOML condition/
  interpolation languages, free-form metadata, provider fallback lists.
- v1 task-result caching, CAS/Bundle export/import, Web UI, IDE plugin/LSP/DAP servers,
  signing channels (Phase 2/3 boundaries); `hermetic` claims on unsandboxed host
  execution; plugin sandboxing or OS-level host network isolation in v1. (D78 adds the
  executable thin TUI frontend and public examples; D80 makes the interactive TTY default
  full-screen with `--plain`/disabled line fallback and D81 unified Workspace Outline
  (Targets+Tasks, mouse/scrollbar, Action Palette); T2C-4
  adds the thin CLI/JSON IDE adapter.)

## Architecture Summary

| Layer / module | Responsibility |
|---|---|
| CLI and machine interface | Unified selectors, complete commands (graph/list/describe/plan/doctor/env show/artifacts/explain/dependents/schema, build/test/pack/run/clean/env install/init/fs), four versioned contracts/schema files, single-JSON query even on failure, NDJSON events ending runFinished, diagnostics+help, 0–3 exit/status matrix |
| Core model / graph / planner | Closed schema v1, single-provider bindings/platform_sets/plugins table, explicit typed needs/canonical artifact refs, explicit locator handoff, deterministic planner/scheduler |
| Built-in operations / filesystem | Single Rust registry `fs.copy`/`fs.link` + host fs primitives on fd-relative layer (openat2/dirfd fallback), reject special/multi-link, defined glob/symlink/atomic rules, secure archive extraction, workspace write lock, private run dirs |
| Embedded script runtime | Official QuickJS 2026-06-04 pinned/vendored/static; bytecode/std/os disabled; resource limits (60 s/256 MiB/1 MiB/16 MiB); deterministic clock/random/TZ; workspace-only modules; read-only context/declared-output writes; `.d.ts`; fuzz/ASan/update/notices policy |
| Providers and adapters | BuildAdapter CMake/Cargo/process with capability cards/readonly-configure probe/native selectors; EnvProvider Pixi typed fields + explicit system; DepProvider Phase 2a-2 vcpkg/Conan via contribution protocol; ExecProvider host v1/Docker-Podman Phase 2a-2; built-in copy/link host-side |
| Lock / platform / provenance | Portable per-platform resolution lock (JCS, logical tool identity, concrete QuickJS, host observations local-state/provenance), locked/frozen honest tiers/readonly probes, structured prerequisites/Linux checks, core-computed canonical tree SHA-256 provenance/artifacts, streaming literal redaction, exact release guard |
| External plugins | `[plugins.<id>]` explicit command/clean env/secrets, lock/local digest pinning, trust=project code/core revalidates metadata; four-face JSON-RPC 2.0/stdio spec + four-face fake fixtures/negative tests before exposure |
| Governance contract | Four versioned contracts/schema files + diagnostics registry/help/CI gate; strict config vs additive machine tolerance; docs single-source cleanup, CONTRIBUTING/SECURITY/DCO/license transition/credential backup |
| Contributor bootstrap | Repo-root `bootstrap.sh` (v1 Linux x64, implemented on `next`): `-h`/`--help`, A+ system compiler probe/consent auto-install or `--install-compiler`, `--no-install-compiler`, invocation-scoped `--mirror cn`, existing `CC`/virtual-env reuse; committed `rust-toolchain.toml`/`Cargo.lock`; no default Zig/Pixi/Nix; Dev Container optional; separate from `polyorch init`/`doctor` and runtime `--frozen` (D65) |

## Roadmap Summary (Tracked in PLAN)

| Phase | Scope | Status |
|---|---|---|
| Phase 0a | Branch topology/dual license/Rust skeleton + bootstrap.sh/rust-toolchain.toml/Cargo.lock (D65) + vendored QuickJS 2026-06-04; resolve D64 field/spelling/default/registry/table decisions; v1-valid fixture/examples/schema drafts; docs contradiction cleanup; benchmark protocol/CI skeleton | G0a passed locally 2026-12-21: contracts/drafts/CI skeleton/review evidence recorded; public release not performed |
| Phase 0b | Freeze gate: schemas/registry/CLI/event/query/provenance/protocol skeleton after lint/golden/example validation/four-face fixture skeletons | G0b passed locally 2026-12-22: schema/registry/CLI/contract tables frozen; review/evidence recorded |
| Phase 1a | Core vertical slice: config/graph/needs/artifact handoff/platform sets; CMake/Cargo/process + capability cards; Pixi/system; portable lock/locked/frozen/probe purity; copy/link + JS host API/QuickJS/limits/determinism/d.ts; CLI/query/events/diagnostics/exit incl init/doctor/dependents/verbose/leaf fs; provenance/digests/redaction/release guard; scheduler timeout/cancel/workspace lock/run dirs/backpressure; cache-key descriptor; tests/fixture | G1a passed locally 2026-12-22 (D69): vertical slice + CLI + review/evidence; public tag/publish not performed |
| Phase 1b | Release pipeline/wrapper/checksums/notices; unconditional old-glibc pinned-image smoke; benchmark baseline 100/1k/10k protocol; v1-valid tutorials; fresh-CI pinned setup-pixi docs + contributor bootstrap/mirror/Dev Container docs + clean-container compiler matrix; migration guide/cutover; docs/governance cleanup; v0.1.0 | G1b passed locally 2026-12-22 (D72): wrapper/archive/notices/old-glibc/benchmark/onboarding docs and review evidence recorded; public tag/publish not performed |
| Phase 2a-1 | Normative four-face JSON-RPC/stdio spec + fake external plugin fixtures/negative tests; plugin config/pinning/trust; close protocol open item | G2a1 passed locally 2026-12-22 (D73): protocol v1.0 frozen, 23 fixture cases + core/CLI plugin tests; public tag/publish not performed |
| Phase 2a-2 | vcpkg/Conan; Docker/Podman; narrow managed store pixi/optional uv; parallel `--jobs` jobserver/bounded adapter/exclusive/resource locks; Immutable Releases + Artifact Attestations; conda provider; additive SARIF/JUnit exporters; MCP server adapter after contract stability; demand-backed channels are Phase 2b | G2a2 passed locally 2026-12-22 (D74): all T2A2-1..9 landed with fresh-context review closure, 37 test binaries, six local lanes; public tag/publish and remote CI not performed |
| Phase 2b | Adapters by real fixture order Python(PEP 517/uv) -> Node/pnpm -> dotnet/NuGet -> Gradle/Android -> Flutter/Dart -> SwiftPM/xcodebuild -> Colcon/ROS 2; LuaRocks real rockspec; Xrepo only on recorded real demand; thin TUI frontend after MCP/contract stability; demand-backed release channels one at a time on recorded demand | G2b local scope: T2B-1..7 language adapters + T2B-9 TUI landed with real fixtures/contract tests; D78 upgraded the TUI to an executable thin frontend with target count/tree/detail view and safe execution gating; D80 landed the default full-screen interactive UI (ratatui 0.29/crossterm 0.28.1, panes/navigation/help/cancel/restore, `--plain` line fallback, automated PTY/unit acceptance matrix); D81 landed mouse/scrollbar drag, responsive layouts, unified Workspace Outline Targets+Tasks with Needs/Used by, log wrap/follow, details scroll, and Action Palette; D82 landed `--env` override, clean provider activation delivery, doctor bound-env tool/compiler metadata, Node explicit package_manager, pixi-backed root/tutorial locks, bundled release pixi, and TUI Environments/Dependencies/Execution nodes; T2B-8 LuaRocks/Xrepo and T2B-10 release channels explicitly deferred by user LR7 ruling (no demand records; see [`lr7-deferrals.md`](../governance/lr7-deferrals.md)) |
| Phase 2c | Linux arm64 -> macOS -> Windows x64 with named CI runner ownership/evidence; structured prerequisite probe/ELF validation; IDE thin CLI/JSON adapter after MCP/TUI; Web deferred | Local foundation + IDE landed: structured target/task prerequisites, host probe, ELF64 validation (pre-execution and produced-artifact import), pre-execution exit 2/3 matrix and `polyorch ide` thin CLI/JSON adapter; platform CI runner tasks Linux arm64/macOS/Windows deferred by user ruling pending named owner/cost |
| Phase 3 | Opt-in exported metrics meeting documented trigger formulas + new ruling: task cache, affected analysis, remote execution/cache, WASM plugins, offline mirrors/SBOM, Bundle/CAS + future CacheBackend/BundleStore, Starlark/Pkl/CUE, selective Bazel/Buck2 evaluation; benchmark baseline protocol fixed, thresholds after data | T3-0 measurement/export basis landed (formula version 2; see [`metrics.md`](./metrics.md)); 2026-12-23 trigger assessment (see [`t3-trigger-assessment.md`](../governance/t3-trigger-assessment.md)) found no T3-1..8 trigger met; T3-1 still needs real declared-input evidence; T3-9 ruled A and landed (same-context 1.5x median time/memory gate, context mismatch advisory; see [`t3-9-evidence.md`](../governance/t3-9-evidence.md)); T3-1..8 require measured trigger + new ruling |

## Doc Map

| Doc | Primary content |
|---|---|
| [Whitepaper](../whitepaper.md) | Frozen v1.0 record (historical; not working authority) |
| [Documentation Index](../README.md) | Navigation and reading paths |
| [Architecture Design](../architecture.md) | Target architecture baseline, invariants, diagrams, platform/Linux compatibility, phases |
| [Module Reference](../modules/00-overview.md) | Core crate/module structure and contracts |
| [Adapters and Providers](./adapters.md) | Four extension faces, plugin protocol summary, v1/Phase 2 scope |
| [Environment, Platforms, Dependencies](./environment.md) | QuickJS runtime, Pixi/host-first tools, platform prerequisites/Linux compatibility |
| [CLI and Configuration](./cli.md) | Target command surface, closed `polyorch.toml` schema/rules/tasks, locked/frozen, TUI contract |
| [Tutorials](../tutorials.md) / [Examples](../../examples/README.md) | Workflow guide and public five-stack example workspace |
| [Naming](./naming.md) | Brand naming history, PBOS, rejected candidates |
| [Competitive Analysis](./competitive-analysis.md) | Positioning and comparison summary (sourced, conservative) |
| [Next-Generation Design](../plans/next-gen-orchestrator/DESIGN.md) | Detailed contracts, schemas, protocol, CLI, tests, release, C2 evidence |
| [Next-Generation Plan](../plans/next-gen-orchestrator/PLAN.md) | Tracked phases 0a/0b/1a/1b/2a-1/2a-2/2b/2c/3, acceptance, open items |
| [Next-Generation Whitepaper](../plans/next-gen-orchestrator/WHITEPAPER.md) | History, rationale, D56-D65 adjudication records |

## Related Docs

- [`../architecture.md`](../architecture.md)
- [`../plans/next-gen-orchestrator/PLAN.md`](../plans/next-gen-orchestrator/PLAN.md)
- [`../plans/next-gen-orchestrator/WHITEPAPER.md`](../plans/next-gen-orchestrator/WHITEPAPER.md)
- [`../README.md`](../README.md)
