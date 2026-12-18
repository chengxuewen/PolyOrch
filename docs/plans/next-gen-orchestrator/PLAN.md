# PolyOrch Next-Generation Implementation Plan

| Field | Value |
|---|---|
| Status | Tracked implementation plan for the replacement line; proposal, not started |
| Date | 2026-12-18 |
| Decision basis | D56 (ten adjudications), D57 (ecosystem integration model), D58 (script/runtime policy), D60 (expert-panel review adjudications) |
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
| Extension faces | A/D57: four faces; coupled suites vs orthogonal providers | BuildAdapter, Toolchain/EnvironmentProvider, DependencyProvider, ExecutionProvider; first-party Rust traits, third-party JSON-RPC; xmake/xrepo lens only; Colcon wrapped |
| License | B: MIT OR Apache-2.0 | New branch adds `LICENSE-APACHE`, `LICENSE-MIT`, `Cargo.toml` SPDX expression |
| Script/runtime | A/D58: env-provider resolution, no bundled runtime; Python default glue; Starlark backlog | Explicit system fallback non-hermetic; Docker/Podman image later; task model copy/exec/script |

### 2.1 Expert-panel adjudications (D60, user-adjudicated one by one)

| # | Decision | Ruling | Consequence |
|---|---|---|---|
| 1 | Locked/frozen modes | A: `--locked` asserts lock unchanged, allows locked provisioning; `--frozen` = locked + no network/downloads/installs/writes, hermetic only | Fresh CI: `env install --locked` then `--frozen`; dev overrides rejected in both |
| 2 | Lock content/canonicalization | A: lock stores resolution/plan only, artifact digests go to provenance/artifacts; RFC 8785 JCS canonical hashing; reformat-invariant comparison | Lock stable across rebuilds; provenance carries output digests |
| 3 | Config bindings/platforms/refs | A: explicit `env`/`deps`/`exec` bindings or `[defaults]`; canonical platform table; typed `needs` refs with cycle detection | No implicit filename/platform matching; multi-env per platform supported |
| 4 | Task/script security | A: confined copy with symlink/overwrite rules; no implicit shell; default clean env; `pass_env`/`secrets` allowlists with redaction; fixed precedence; release guard | Safe reproducible tasks; no implicit hooks; secrets values never recorded |
| 5 | Tool/provider bootstrap | A: host PATH first (v1 records path/version); explicit `polyorch tool install` managed store Phase 2 (pinned/checksum, never implicit); frozen requires hermetic preinstalled state | No bundled tools; locked allows non-hermetic marked; frozen rejects it |
| 6 | Release/version contract | A: v1 SHA-256 integrity only (not authentication); Phase 2 attestations/signing; `.polyorch-version` exact; wrapper cache/atomic/offline; `.polyorch.local.toml` precedence; semver `polyorch` requirement + exact `schema`, no auto-migrate | Honest v1 security posture; deterministic wrapper/version behavior |
| 7 | External protocol | A: Phase 1 internal seam + fake fixtures; Phase 2 entry gate freezes protocol spec; explicit cancellation/no batch/no reverse requests/size/timeout/crash/seq/backpressure/error-code rules | Stable third-party protocol before exposure |
| 8 | Scheduler and CLI contract | B: v1 sequential deterministic topological execution (native internal parallelism preserved); Phase 2 `--jobs N` opt-in; strict query JSON/execution NDJSON/diagnostic object/exit codes 0-3/dry-run/ordering | Stable machine interface and no nested parallelism oversubscription |

## 3. Delivery Dependency Graph

```text
Phase 0: foundation + license + workspace skeleton + schema contract
    |
    +--> Core model/config/graph/planner/lock/events/diagnostics
    |        |
    |        +--> Built-in adapters: cargo, cmake, process
    |        +--> Pixi EnvironmentProvider + interpreter resolution + frozen guard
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
   (unknown keys, absolute paths, forbidden build-semantic fields, single primary adapter,
   explicit `env`/`exec`/optional `deps` bindings or `[defaults]`); canonical platform
   table; typed `needs` refs with cycle detection; deterministic matrix expansion;
   target/artifact graph.
2. **Built-in adapters**:
   - `cmake`: CMakePresets + CMake File API/`compile_commands.json` discovery, C/C++ target
     metadata, build/test/install invocation, artifact reporting; zero source-dir writes;
     native parallelism preserved.
   - `cargo`: `cargo metadata`, lockfile identity, build/test/pack invocation, target and
     artifact reporting; owns Cargo dependency resolution; native `-j` preserved.
   - `process`: explicit external process adapter for fixture/glue targets.
3. **Pixi EnvironmentProvider + tool discovery**: probe `pixi.toml`/`pixi.lock`, resolve
   toolchains/interpreters, return explicit environment delta; no PATH preparation; record
   snapshot digest; v1 tool discovery from host PATH records path/version (host-provided);
   explicit `system` fallback marked `non-hermetic`; managed `polyorch tool install` is
   Phase 2 (never implicit download).
4. **Lock/locked/frozen engine**: lock per DESIGN §4 (no artifact content digests; RFC
   8785 JCS canonical digests; deterministic serialization). Default may write lock/
   materialize env; `--locked` never modifies lock but allows locked provisioning (including
   explicit `polyorch env install --locked`); `--frozen` = locked + no network/downloads/
   installs/env writes + hermetic only; missing tools/env/non-hermetic hard fail; dev
   overrides rejected under locked/frozen.
5. **Tasks and scripts**: `native` alias, `copy` (workspace-confined paths, symlink/conflict/
   permission rules), `exec` (command array no shell/`$` expansion or script file + runtime
   from env; `cwd` in workspace; literal env + `pass_env`/`secrets` allowlists, fixed
   precedence, redaction); typed needs/inputs/outputs/platforms; no implicit hooks; Python 3
   default glue script; PEP 723/`uv lock --script` for script deps; Lua only ecosystem use.
6. **CLI/machine contract**: query commands single JSON document
   `{schemaVersion, command, data, diagnostics}`; execution commands NDJSON events with
   schemaVersion/seq/type/taskId and final runFinished exitCode; diagnostic object/categories;
   exit codes 0/1/2/3 (3 = explicit SKIP); deterministic topological+lexicographic order;
   `plan` and `--dry-run` show resolved commands/cwd/redacted env inputs/outputs without
   executing; explicit dev source flags (`--source`, `POLYORCH_DEV_SOURCE`).
   v1 scheduler runs one action node at a time deterministically (native tool parallelism
   preserved); `--jobs` >1 rejected until Phase 2.
7. **Provenance**: source commit/dirty marker, target/adapter, task kind, script path+
   digest, command/cwd, toolchain/interpreter version/path/provider, environment snapshot
   digest, input/output digests, secret names only, dev/release marker; dirty sources and
   dev overrides cannot be labeled release.
8. **Release pipeline**: GitHub Releases Linux x64 archive + `.sha256`; `.polyorch-version`
   exact `X.Y.Z`; `tools/polyorch` wrapper verifies checksum, atomically caches per
   version/platform with lock, works offline from cache, rejects downloads under frozen and
   dev overrides under locked/frozen; `.polyorch.local.toml` gitignored override mechanism;
   `polyorch` semver requirement and `schema` exact-match validation; v1 checksums are
   integrity only (not publisher authentication); release only from clean tagged commit.
9. **Tests/fixtures**: integration fixture Cargo + CMake/C++ + Python script + Pixi; JSON
   schema/event golden snapshots; negative tests for locked/frozen drift, non-hermetic under
   frozen, missing tool/interpreter, wrong platform/host, dirty provenance, copy escape/
   symlink/overwrite, env-secret redaction, invalid config/refs/cycles, version range/schema
   mismatch; fake internal seam contract tests; release wrapper smoke from clean download.

Acceptance for v0.1.0:
- From a clean checkout, fixture demonstrates explicit bindings/typed refs/canonical
  platforms, `graph/plan/doctor` single-JSON output, build/test via CMake + Cargo, copy/exec
  task, lock generated, `env install --locked` provisioning, `--frozen` pass and planted
  drift/non-hermetic/missing-tool failures, NDJSON event order and exit codes, dry-run
  no-execution/redaction, provenance records.
- Release archive runs on Linux x64 without Rust/Python installation for core commands;
  script task resolves Python from Pixi; no bundled interpreter in archive; checksum/cache/
  offline wrapper pin verified; dev override rejected under locked/frozen.
- All negative tests fail for the intended reason; clippy/fmt/test green; docs updated.

## 6. Phase 2: Multi-Language, Providers, Protocol, Platform Expansion

Trigger: Phase 1 acceptance passed and v0.1.0 released; scope additions require this plan's
update (and explicit ruling if vcpkg/Conan/Docker are pulled into v1).

Entry gates before external protocol/parallel work:
- Protocol specification frozen per DESIGN §6 (explicit cancellation, no batch, reverse
  requests forbidden, size/timeout/crash/EOF/seq/backpressure/error-code/version rules) and
  fake external-process contract fixtures passing; Phase 1 internal seam plus fixtures
  already reviewed.

Deliverables:
- External JSON-RPC 2.0 stdio protocol per DESIGN §6, including version negotiation,
  capability discovery, event stream, explicit `$/cancelRequest`, error/diagnostic mapping,
  timeouts/limits/crash handling/backpressure, and contract fixtures with fake adapters/
  providers; reference external adapter/provider sample.
- Built-in providers: vcpkg and Conan DependencyProviders (native manifests/locks truth, no
  transcription, independent namespaces/conflict diagnostics); Docker/Podman
  ExecutionProvider (digest lock, mounts/UID/rootless/platform, separate image packaging
  target); conda provider via environment contract; optional Xrepo provider only if real
  demand (capability-gated, not core).
- Managed tool store (`polyorch tool install`) with pinned version+checksum; explicit only,
  never implicit build-time download; `--frozen` always cache/preinstalled-only.
- Parallel scheduler `--jobs N` (default 1, opt-in; preserve deterministic event/schema
  contract, detect overlapping output conflicts, support fail-fast cancellation of
  siblings).
- Additional adapters, prioritized by real fixtures: Python PEP 517/uv, Node/pnpm
  workspaces, dotnet/NuGet, Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild, Colcon/ROS 2
  (wrap, map underlay/overlay to environment layers), LuaRocks only where rockspec exists.
- Platform expansion with real CI verification: macOS (x64/arm64 as supported), Windows x64,
  Linux arm64; targets declare `requires_host`; unsupported combinations explicit SKIP.
- Release governance: GitHub Artifact Attestations/Sigstore verification, code signing,
  package channels (Pixi/conda, Homebrew, Scoop, apt, Docker image, cargo/npm/PyPI wrappers
  as appropriate), cross-repo CI dual-track templates, dev link/status/unlink workflow,
  release provenance checks.
- UI prototypes: thin VS Code project graph/TUI clients over JSON/events (no DAP
  implementation), MCP server adapter over the same API.

Acceptance: each adapter/provider has contract tests and a real fixture; fake protocol
fixtures negative-tested (cancel still responds, batch/reverse rejected, oversize/timeout/
crash mapped); parallel scheduler does not change event schema/exit codes and passes
conflict tests; platform matrix verified only for platforms in CI; lock/frozen and
provenance semantics hold across providers; no second package lock; no silent environment
fallback.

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
| Missing/stale provider executable (`pixi`, `uv`, `docker`) | Probe + explicit error with fix hint; record version/source; no implicit downloads; `--locked` may provision locked env, `--frozen` requires preinstalled hermetic state |
| Hidden environment drift (system fallback, PATH) | Explicit provider selection; non-hermetic marking allowed only normal/`--locked`, rejected in `--frozen`; injection-contract PATH (D51 lesson) |
| Frozen vs fresh CI confusion | Two-mode contract (`--locked` lock-immutable + locked provisioning; `--frozen` locked+offline+no writes+hermetic); tests for planted drift and non-hermetic lock |
| Task secret/path leakage | Confined copy rules, `pass_env`/`secrets` allowlists, fixed env precedence, redaction tests, release guard script digests and dirty-source block |
| Checksum overclaim / wrapper supply chain | Docs state SHA-256 integrity only; Phase 2 attestations/signing; wrapper cache lock/atomic checksum/offline behavior and dev-override rejection tested |
| Parallel oversubscription | v1 sequential core execution with native tool parallelism; Phase 2 opt-in `--jobs` with conflict tests |
| Historical docs drift/unsupported claims | Fix O2/O4/O5 status and keep next-gen docs authoritative for new line; governance gates |
| Single host/OS baseline | v1 Linux x64 only; expand only with verified CI runners; platform capability explicit |

## 9. Open Items (Not Yet Ruled / Deferred)

- Exact new branch/repository topology and whether old CMake code remains reachable on its
  line; migration guidance for existing consumers (no compatibility layer).
- vcpkg/Conan/Docker/Podman delivery timing remains Phase 2 unless user reopens Phase 1/8
  scope; same for extra adapters (Python/Node/dotnet/Gradle/Flutter/Colcon) and platforms.
- Managed tool store implementation details (`polyorch tool install` pin sources/checksum
  algorithm/offline cache/mirror flags) in Phase 2; v1 uses host PATH discovery only.
- Release signing/attestation mechanism (GitHub Artifact Attestations vs cosign keys) and
  package channel ownership; first-round `/v0.1.0` GitHub release credentials/CI secrets;
  GitHub Immutable Release availability.
- Exact stable values of the diagnostic-code registry and event schema evolution policy
  (categories and exit codes are fixed; Phase 1 registers concrete codes with tests).
- Phase 2 parallel scheduler conflict detection/resource-budget details for `--jobs N`;
  fail-fast cancellation and output multiplexing; no event/schema changes allowed.
- Cache/affected/remote execution/WASM/offline mirror/SBOM details (Phase 3 triggers);
  Starlark/Pkl/CUE evaluation only if repeated macro trigger occurs.
- Historical current-product open items (T-H7 legacy knob removal, python face beta, Rust
  deferred register, O2/O5 whitepaper claim cleanup) remain on the current line; O4 has a
  closure record in `history-archive.md` and status is updated.

## 10. Definition of Done (Phase 1 / v0.1.0)

- [ ] `cargo fmt --check`, `cargo clippy`, `cargo test` green on Linux x64.
- [ ] JSON Schema files (config/lock/events/diagnostics) and golden CLI JSON snapshots
  committed; schema validation tests; config binding/platform/ref/cycle validation tests.
- [ ] Fixture workspace builds/tests through CMake, Cargo, copy/exec task, Pixi env with
  explicit bindings, canonical platforms, typed needs.
- [ ] Lockfile generation (no artifact content digests, JCS canonical digests),
  `env install --locked`, `--locked`/`--frozen` pass and negative tests (drift,
  non-hermetic, missing tool/env, dev override rejected).
- [ ] Task security tests: copy escape/symlink/overwrite/permissions, env precedence,
  `pass_env`/`secrets` redaction, no shell expansion; provenance complete and dirty-source
  release guard tested.
- [ ] Query single-JSON envelope and execution NDJSON event schema/order/final exitCode
  tests; diagnostics object/categories; exit codes 0/1/2/3; dry-run no-execution/redaction.
- [ ] Sequence: v1 executes nodes sequentially in deterministic topological order; native
  tools keep internal parallelism; `--jobs` >1 rejected until Phase 2. External protocol
  internal seam/fixtures tested; protocol exposed only in Phase 2 after freeze gate.
- [ ] Release archive + `.sha256` + exact `.polyorch-version` + wrapper cache/checksum/
  offline/dev-override tests; release notes/changelog tagged `v0.1.0`; MIT OR Apache-2.0
  files present; v1 integrity-only wording documented.
- [ ] No runtime/interpreter/tool bundled; no old CMake compatibility layer in new crates.
- [ ] Governance gates (`bash scripts/check.sh --strict`) remain green after doc updates.

## 11. Evidence Notes (C2)

External facts referenced by this plan (CI tools, lock semantics, protocol precedents,
checksum/attestation limits, task practices, binding/platform approaches) are cited with
primary-source URLs and the 2026-12-18 check date in [DESIGN.md](./DESIGN.md) §11 and the
whitepaper adjudication record. Unimplemented ecosystem-specific adapter behavior remains
TBD until each phase verifies primary sources (C2).
