# PolyOrch Next-Generation Implementation Plan

| Field | Value |
|---|---|
| Status | Tracked implementation plan for the replacement line; proposal, not started |
| Date | 2026-12-18 |
| Decision basis | D56 (ten adjudications), D57 (ecosystem integration model), D58 (script/runtime policy) |
| Companion docs | [ARCHITECTURE.md](./ARCHITECTURE.md), [DESIGN.md](./DESIGN.md), [WHITEPAPER.md](./WHITEPAPER.md) |

## 1. Goal and Boundary

Build the next-generation PolyOrch as an independent Rust workspace orchestrator replacing
the current CMake helper surface on a new development branch, with no compatibility layer
and no sunk-cost carry-over. The core stays a thin orchestration layer: native build
systems, package managers, toolchains, and container engines remain authoritative.

Inherited invariants: pin build-affecting inputs in repo; bridges discover/derive/forward
never transcribe; single native build authority; zero intrusion; optional-missing degrades
with prompt while suspicious toolchains fail hard and capability gaps never silently pass;
do not reimplement engines.

Explicit non-goals for v1: compatibility with old `cmake/` embedding APIs; external plugin
protocol; vcpkg/Conan/Docker/Podman/conda providers; adapters beyond Cargo, CMake, process;
macOS/Windows/other architectures; TUI/Web/VS Code UI; task result caching, affected
analysis, remote execution, SBOM, signing; embedded orchestration/config scripting
(Starlark stays backlog; Pkl/CUE/Jsonnet/Nix not adopted); Lua runtime embedding.

## 2. Decision Baseline (Applied)

| Area | Ruling | Implementation consequence |
|---|---|---|
| CLI name | A: `polyorch` | No `porch` alias; package/brand consistent |
| Docs | B: English under `docs/plans/next-gen-orchestrator/` | WHITEPAPER + PLAN + ARCHITECTURE + DESIGN |
| Product form | Direct replacement, new branch | No legacy compat shim; old CMake surface not ported as first-class path |
| Config boundary | A: TOML connections only | Native manifests remain sole configuration truth |
| MVP scope | A: minimal vertical slice | Cargo/CMake/process + Pixi + JSON graph/plan/doctor/list/describe + lock/frozen + prebuilt checksum release + minimal provenance |
| External protocol | A: JSON-RPC 2.0 over stdio (newline-delimited) | External adapters/providers later; DAP/LSP/BSP/BEP/MCP reference only |
| Release | A: prebuilt binaries + SHA-256 + version pin/wrapper | First tag `v0.1.0`; Linux x64; signing/channels later |
| Platform/provider | A: Linux x64 + Pixi only in v1 | Others via explicit later scope ruling |
| Extension faces | A/D57: four faces; coupled suites vs orthogonal providers | BuildAdapter, EnvProvider, DepProvider, ExecProvider; first-party Rust traits, third-party JSON-RPC; xmake/xrepo lens only; Colcon wrapped |
| License | B: MIT OR Apache-2.0 | New branch adds `LICENSE-APACHE`, `LICENSE-MIT`, `Cargo.toml` SPDX expression |
| Script/runtime | A/D58: env-provider resolution, no bundled runtime; Python default glue; Starlark backlog | Explicit system fallback non-hermetic; Docker/Podman image later; task model copy/exec/script |

## 3. Delivery Dependency Graph

```text
Phase 0: foundation + license + workspace skeleton + schema contract
    |
    +--> Core model/config/graph/planner/lock/events/diagnostics
    |        |
    |        +--> Built-in adapters: cargo, cmake, process
    |        +--> Pixi EnvProvider + interpreter resolution + frozen guard
    |        +--> Task model: native alias, copy, exec/script (Python/PEP 723)
    |        +--> CLI JSON surface + schema export + provenance
    |                 |
    |                 +--> Fixture + contract + negative tests
    |                 +--> Linux x64 release pipeline v0.1.0 + wrapper
    |
    +--> Phase 2: external JSON-RPC protocol + providers/adapters/platforms + signing/channels
                 |
                 +--> Phase 3: optional WASM/cache/affected/remote/mirrors/SBOM/registry
```

## 4. Phase 0: Foundation and Boundaries

Deliverables:
- Confirm branch/repository topology for the replacement line (new branch; no compat shims);
  keep current CMake surface on its line until migration is consciously decided.
- Add `LICENSE-APACHE`, `LICENSE-MIT`, workspace `Cargo.toml` with
  `license = "MIT OR Apache-2.0"`; first tag policy `v0.1.0`; changelog/release notes stub.
- Create Rust workspace skeleton from [DESIGN.md](./DESIGN.md) §1; CI Linux x64 starting
  lanes (fmt, clippy, test, schema check) and commit-shape/tree hygiene integration.
- Freeze draft JSON schemas for `polyorch.toml`, `polyorch.lock`, event/diagnostic
  envelope; write CLI contract tests for JSON output and exit codes.
- Clean historical doc claims (O2/O5 in current status) and record baseline facts.

Acceptance:
- Workspace builds/tests on Linux x64 with `cargo test` (no runtime tools needed for
  unit tests); license files present; schema files valid JSON; branch policy recorded;
  no old CMake compatibility API exported from new crates.
- Existing governance gates still pass after doc/code changes.

## 5. Phase 1: Minimal Vertical Slice (v0.1.0, Linux x64 + Pixi)

Goal: one real multi-language fixture runs end-to-end: query -> plan -> build/test ->
lock/frozen -> artifacts/provenance -> downloaded release binary.

Workstreams:
1. **Config and model**: `polyorch.toml` parser + JSON Schema export; strict validation
   (unknown keys, absolute paths, forbidden build-semantic fields, one primary adapter);
   deterministic matrix expansion; target/artifact graph.
2. **Built-in adapters**:
   - `cmake`: CMakePresets + CMake File API/`compile_commands.json` discovery, C/C++ target
     metadata, build/test/install invocation, artifact reporting; zero source-dir writes.
   - `cargo`: `cargo metadata`, lockfile identity, build/test/pack invocation, target and
     artifact reporting; owns Cargo dependency resolution.
   - `process`: explicit external process adapter for fixture/glue targets.
3. **Pixi EnvProvider**: probe `pixi.toml`/`pixi.lock`, resolve toolchains/interpreters,
   return explicit environment delta; no PATH preparation; record snapshot digest;
   explicit `system` fallback marked `non-hermetic`; `--frozen` rejects downloads/fallback.
4. **Lock/frozen engine**: canonical JSON lock as DESIGN §4; graph/workspace digests; native
   lock path/digest references; atomic write; frozen diff/failure diagnostics.
5. **Tasks and scripts**: `native` alias, built-in `copy`, `exec` with command array or
   script file + runtime name; inputs/outputs/platforms/needs; no implicit hooks; Python 3
   default glue script with environment-provided interpreter; PEP 723/`uv lock --script`
   for script deps; Lua only for project ecosystem use (not fixture requirement).
6. **CLI JSON surface**: `graph`, `list`, `describe`, `plan`, `build`, `test`, `pack`,
   `doctor`, `env show`, `artifacts`, `explain`, `schema` with `--json`, `--frozen`,
   `--platform`, plus explicit dev source override flags. Stable stdout/stderr split and
   exit-code/diagnostic categories.
7. **Provenance**: source commit/dirty marker, target/adapter, command/cwd, toolchain/
   interpreter version/path/provider, environment snapshot digest, input/output digests,
   dev/release marker; dirty sources cannot be labeled release.
8. **Release pipeline**: GitHub Releases Linux x64 archive + `.sha256`; `.polyorch-version`
   and `tools/polyorch` wrapper verifying checksum; frozen rejects override/download;
   release only from clean tagged commit.
9. **Tests/fixtures**: integration fixture Cargo + CMake/C++ + Python script + Pixi; JSON
   golden snapshots; negative tests for frozen drift, missing tool/interpreter, wrong
   platform/host, dirty provenance, invalid config; fake internal seam tests for adapter/
   provider contracts; release smoke from downloaded artifact.

Acceptance for v0.1.0:
- From a clean checkout, fixture demonstrates `graph/plan/doctor` JSON, build/test via
  CMake + Cargo, copy/exec task, lock generated, `--frozen` pass and planted drift failure,
  artifact/provenance records.
- Release archive runs on Linux x64 without Rust/Python installation for core commands;
  script task resolves Python from Pixi; no bundled interpreter in archive; checksum and
  wrapper pin verified.
- All negative tests fail for the intended reason; clippy/fmt/test green; docs updated.

## 6. Phase 2: Multi-Language, Providers, Protocol, Platform Expansion

Trigger: Phase 1 acceptance passed and v0.1.0 released; scope additions require this plan's
update (and explicit ruling if vcpkg/Conan/Docker are pulled into v1).

Deliverables:
- External JSON-RPC 2.0 stdio protocol per DESIGN §6, including version negotiation,
  capability discovery, event stream, cancellation, error/diagnostic mapping, and contract
  fixtures with fake adapters/providers; reference external adapter/provider sample.
- Built-in providers: vcpkg and Conan DependencyProviders (native manifests/locks truth,
  no transcription, independent namespaces/conflict diagnostics); Docker/Podman
  ExecutionProvider (digest lock, mounts/UID/rootless/platform, separate image packaging
  target); conda provider via environment contract; optional Xrepo provider only if real
  demand (capability-gated, not core).
- Additional adapters, prioritized by real fixtures: Python PEP 517/uv, Node/pnpm
  workspaces, dotnet/NuGet, Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild, Colcon/ROS 2
  (wrap, map underlay/overlay to environment layers), LuaRocks only where rockspec exists.
- Platform expansion with real CI verification: macOS (x64/arm64 as supported), Windows x64,
  Linux arm64; targets declare `requires_host`; unsupported combinations explicit SKIP.
- Release governance: signing/attestation, package channels (Pixi/conda, Homebrew, Scoop,
  apt, Docker image, cargo/npm/PyPI wrappers as appropriate), cross-repo CI dual-track
  templates, dev link/status/unlink workflow, release provenance checks.
- UI prototypes: thin VS Code project graph/TUI clients over JSON/events (no DAP
  implementation), MCP server adapter over the same API.

Acceptance: each adapter/provider has contract tests and a real fixture; fake protocol
fixtures negative-tested; platform matrix verified only for platforms in CI; lock/frozen
and provenance semantics hold across providers; no second package lock; no silent
environment fallback.

## 7. Phase 3: Ecosystem and Scale (Only on Real Demand)

Candidate items, each requires its own trigger/ruling:
- WASM light plugins (after external protocol proven; experimental upstream status noted);
- task result cache, affected analysis, remote execution/sandboxing, remote cache;
- offline mirrors, SBOM, provenance attestations, plugin registry/discovery;
- Starlark config macros only if backlog trigger (multiple repos duplicating non-expressible
  macros); Pkl/CUE/Jsonnet/Nix remain unadopted;
- selective Bazel/Buck2 evaluation only at real scale, not wholesale replacement;
- migrate remaining embedded CMake consumers to CLI-based workflow only after new core is
  proven, without compatibility shims in core.

## 8. Risks and Mitigations

| Risk | Mitigation |
|---|---|
| Scope creep into build system/package manager | Enforce boundary in schema/contracts; reject build config transcription; phase-gate additions |
| External protocol complexity / plugin soup | Keep four faces orthogonal; capability-gated minimal methods; canonical fixtures; no plugin-to-plugin calls |
| Distribution/supply-chain gaps (bus factor 1, no tags today) | Release from clean tags; SHA-256 + version pin/wrapper in Phase 1; signing/channels Phase 2; documented release checklist |
| Script fragmentation / arbitrary code risk | Explicit task graph, plan/dry-run, no implicit hooks, no inline shell in TOML, inputs/outputs, provenance, opt-in secrets, environment resolution |
| Missing/stale provider executable (`pixi`, `uv`, `docker`) | Probe + explicit error with fix hint; record version; no silent fallback; `--frozen` rejects downloads |
| Hidden environment drift (system fallback, PATH) | Explicit provider selection; non-hermetic marking; injection-contract PATH (D51 lesson) |
| Historical docs drift/unsupported claims | Fix O2/O4/O5 status and keep next-gen docs authoritative for new line; governance gates |
| Single host/OS baseline | v1 Linux x64 only; expand only with verified CI runners; platform capability explicit |

## 9. Open Items (Not Yet Ruled / Deferred)

- Exact new branch/repository topology and whether old CMake code remains reachable on its
  line; migration guidance for existing consumers (no compatibility layer).
- vcpkg/Conan/Docker/Podman delivery timing remains Phase 2 unless user reopens Phase 1/8
  scope; same for extra adapters (Python/Node/dotnet/Gradle/Flutter/Colcon) and platforms.
- Pixi bootstrap policy: v1 expects discoverable `pixi` or explicit error; managed
  auto-download of provider tools is undecided (must respect `--frozen`).
- Release signing/attestation mechanism and package channel ownership; first-round
  `/v0.1.0` GitHub release credentials/CI secrets.
- Exact error/diagnostic code registry, event schema evolution rules, and whether exit
  code 3 for capability SKIP is exposed vs exit 0 with JSON status (choose in Phase 1 with
  tests).
- Cache/affected/remote execution/WASM/offline mirror/SBOM details (Phase 3 triggers);
  Starlark/Pkl/CUE evaluation only if repeated macro trigger occurs.
- Historical current-product open items (T-H7 legacy knob removal, python face beta, Rust
  deferred register, O2/O5 whitepaper claim cleanup) remain on the current line; O4 has a
  closure record in `history-archive.md` and should be reflected in status cleanup.

## 10. Definition of Done (Phase 1 / v0.1.0)

- [ ] `cargo fmt --check`, `cargo clippy`, `cargo test` green on Linux x64.
- [ ] JSON Schema files and golden CLI JSON snapshots committed; schema validation tests.
- [ ] Fixture workspace builds/tests through CMake, Cargo, copy/exec task, Pixi env.
- [ ] Lockfile generation and `--frozen` pass/negative tests; no implicit downloads/fallback.
- [ ] Provenance records complete; dirty-source release guard tested.
- [ ] External protocol seam internal tests (fake adapter) pass; protocol exposed in Phase 2.
- [ ] Release archive + `.sha256` + `.polyorch-version` + wrapper smoke-tested from clean
  download; release notes/changelog tagged `v0.1.0`; MIT OR Apache-2.0 files present.
- [ ] No runtime/interpreter bundled; no old CMake compatibility layer in new crates.
- [ ] Governance gates (`bash scripts/check.sh --strict`) remain green after doc updates.
