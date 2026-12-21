# PolyOrch Next-Generation Implementation Plan

| Field | Value |
|---|---|
| Status | Tracked implementation plan for the replacement line; proposal, not started |
| Date | 2026-12-18 (D62 revision 2026-12-21) |
| Decision basis | D56 (ten adjudications), D57 (ecosystem integration model), D58 (script/runtime policy), D60 (expert-panel review adjudications), D61 (remaining open-item adjudications), D62 (second-round adjudications) |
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
analysis, remote execution, CAS/Bundle distribution, SBOM, signing; external
Python/Node/Lua orchestration script runtimes; Starlark config macros (backlog);
Pkl/CUE/Jsonnet/Nix. Embedded QuickJS JS scripts ARE in v1 (D62/S1): `runtime = "js"` is
the single core script stack; native build tools/packagers remain environment-provided.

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
| Script/runtime | D62/S1 (supersedes D58 script-runtime parts): embedded QuickJS single JS stack; single operation registry; no external Python/Node/Lua orchestration runtime; Starlark backlog | Self-contained release binary (vendored C/FFI build-time); JS/ES module tasks via `runtime = "js"`; built-in copy/link exposed to TOML/leaf CLI/JS host; isolated same-binary runner with limits |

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

### 2.2 Remaining open-item adjudications (D61, user-adjudicated one by one)

| # | Decision | Ruling | Consequence |
|---|---|---|---|
| R1 | Branch/repository topology | A | Same repo long-lived branch (working name `next`); keep history/governance assets, remove old product tree on new branch; old line maintenance-only (safety/blockers); v0.1.0 switch default + archive tag/migration guide; no compat layer |
| R2 | Managed tool store | A | Narrow catalog: `pixi`, optional `uv` only; built-in pinned catalog (version/platform -> official URL + SHA-256) shipped with PolyOrch; explicit `tool install <name>@<version>` only, mirror must match digest; cache atomic/locked, `tool list/verify/remove`; lock records source/path/digest (host tool digest too); `--frozen` verifies/never installs; no implicit tool download |
| R3 | Release trust & channels | A | GitHub Artifact Attestations (OIDC/Sigstore, SLSA Build L2, offline verify) + Immutable Releases primary; wrapper optional verify/print command; cosign/minisign only on non-GitHub/offline need; channels: v1 Releases → 2a attestations + optional Docker digest image → 2b one channel at a time on demand (Homebrew own tap, Scoop/winget, Pixi/conda-forge, apt, cargo/npm/PyPI wrappers) with documented owner/credentials/rollback |
| R4 | Phase 2 parallel scheduler | A | `--jobs N` (default 1) bounded deterministic; topo+lexicographic queue, global seq; declared-output overlap/nesting serialized + diagnostics, task `exclusive = true`; fail-fast cancels siblings/process trees, `--keep-going` independent continuation/dependent skip; per-task log isolation, `[taskId]`/`--output=group`, bounded queues; `supports_job_hint` receives `max(1, floor(N/active))`; adapters without hint keep native defaults documented; event/exit schema unchanged |
| R5 | Diagnostics & schema evolution | A | Immutable string codes `POLYORCH_<AREA>_<SLUG>` fixed areas; registry `schemas/diagnostics.json` + generated docs + CI gate; message mutable/code stable; four independent integer schema versions (toml `schema`, lock `schemaVersion`, query/event/diagnostic `schemaVersion`); same major additive-only (consumers ignore unknown), breaking requires major/version bump + migration/dual-emit; explicit `polyorch migrate`, no auto-edit |
| R6 | Phase 2 priority & Phase 3 triggers | A | Phase 2: 2a protocol/vcpkg/Conan/Docker/Podman/tool store/`--jobs`/attestations + first channel; 2b adapters by real fixture order Python→Node→dotnet→Gradle→Flutter→SwiftPM→Colcon (LuaRocks only real rockspec, xrepo only real demand); 2c platforms Linux arm64→macOS→Windows only with CI runner verification; Phase 3 each item requires measured trigger + ruling (cache/affected/remote/WASM/offline mirrors/SBOM/Starlark/Bazel eval); benchmark 100/1000/10000 targets before setting performance targets |

### 2.3 Second-round adjudications (D62, user-adjudicated one by one)

| # | Decision | Ruling | Consequence |
|---|---|---|---|
| S1 | Script stack and atomic operations | A (revised to embedded QuickJS) | Single JS script stack: pinned vendored QuickJS statically linked in PolyOrch, same-binary isolated runner/limits, JS/ES modules (`runtime = "js"`); no external Python/Node/Lua orchestration runtime, no Boa; built-in `copy` + new filesystem `link` ops with one Rust registry exposed as TOML tasks, leaf CLI (`polyorch fs copy` / `polyorch fs link`), and generated JS host bindings (`polyorch.fs.*` + `.d.ts`); no duplicate maintained script libraries; host API workspace-confined fs/task context only, no arbitrary shell/child-process binding; packaging/compiler link delegated to native tools/adapter tasks; script engine version/script digest/env/input/output in provenance; `--frozen` needs no interpreter download |
| S2 | Bundle/CAS/cache scope | A | v1 has no task cache, CAS, Bundle export/import, CacheBackend/BundleStore; Bundle+CAS are Phase 3 candidates with measured triggers + new ruling; lock still never stores output content digests; future Bundle needs separate schema/trust/attestation/platform-prerequisite/licensing/GC design; no bypass of R3/R2 boundaries |
| S3 | TUI/Web/IDE/MCP clients | A | v1 CLI + single-JSON queries + NDJSON events/diagnostics/exit codes only; TUI is Phase 2 thin client after contract stability (no views for nonexistent features), MCP before dedicated IDE plugin, IDE thin CLI/JSON adapter (no DAP), Web deferred; future serve loopback/read-only with token/auth for writes; clients never own subprocesses/credentials; no LSP/debugger/full Docker UI |
| S4 | Platform IDs and structured prerequisites | A + Linux binary compatibility model | Keep canonical `os-arch` IDs; no arch-first rename; no loongarch/riscv64 before CI evidence; optional additive prerequisites (`libc: glibc|musl|static`, `glibc_min`, `libstdcxx_min`, optional kernel/distro/macOS/MSVC) beside ID; distro names never in platform IDs; Phase 2c/3 host/ELF validation before execution/import; glibc `(major,minor)` PEP 600 comparison, libstdc++ symbol-version check, static/musl rules, explicit PLATFORM diagnostics; release metadata records measured baseline + old-glibc smoke test; no glibc bundling |
| S5 | Toolchain resolution/managed tools | A | Keep explicit `[env.*]` binding + host-first discovery; Phase 2 narrow managed store `pixi`/optional `uv` only; no `mode = auto|managed|system|path`, no implicit adapter-default discovery, no core delegation to rustup/mise/proto, no managed compilers/engines/plugins, no toolchain Bundle; lock source/path/digest, frozen verify-only |
| S6 | Dependency authority/config schema | A | Native manifests own project-internal deps/locks only; cross-target edges explicit typed `needs`; no manifest auto-inference of cross-target edges; reject `[workspace] members`, singular `[target.*]`, untyped mixed `deps`, target-level `outputs`, TOML condition/variable interpolation; stay static TOML + deterministic matrix/template; `why`/`explain` don't promise cache-miss before cache exists |

## 3. Delivery Dependency Graph

```text
Phase 0: foundation + license + workspace skeleton + schema contract
    |
    +--> Core model/config/graph/planner/lock/events/diagnostics
    |        |
    |        +--> Built-in adapters: cargo, cmake, process
    |        +--> Pixi EnvironmentProvider + toolchain resolution + frozen guard
    |        +--> Task model: native alias, copy, link, exec/JS (embedded QuickJS runner)
    |        +--> Operation registry: TOML tasks + leaf CLI + JS host bindings/.d.ts
    |        +--> CLI JSON surface + schema export + provenance + Linux baseline metadata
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
- Apply R1 topology: create long-lived branch (working name `next`) from the latest
  mainline/governance baseline; keep repository history plus governance assets
  (`.agents/`, `scripts/agents/`, governance gates, memory, plans); remove the old
  product tree (`cmake/`, old examples/tests/activation scripts and corresponding old
  docs) on the new branch; add Rust workspace at root and `LICENSE-APACHE`/`LICENSE-MIT`
  (old line keeps Apache-2.0); old line enters maintenance-only mode (security/blocking
  fixes, no new features); document cutover criteria: v0.1.0 release → switch default
  branch, archive/tag old line, publish manual consumer migration guide (no compatibility
  layer).
- First tag policy `v0.1.0`; changelog/release notes stub; CI Linux x64 starting lanes
  (fmt, clippy, test, schema check) and commit-shape/tree hygiene integration.
- Create Rust workspace skeleton from [DESIGN.md](./DESIGN.md) §1 (including vendored
  QuickJS dependency/C build lane); freeze draft JSON schemas for `polyorch.toml`
  (including copy/link tasks and optional structured platform prerequisites),
  `polyorch.lock`, event/diagnostic envelopes and diagnostic registry/schema-version rules
  (R5, D62/S1/S4).
- Write CLI contract tests for JSON output/exit codes; benchmark harness skeleton for
  synthetic 100/1,000/10,000 targets (measure graph/plan time/memory; targets set after
  baseline, R6).
- Clean historical doc claims (O2/O5 in current status) and record baseline facts.

Acceptance:
- Workspace builds/tests on Linux x64 with `cargo test` (including embedded QuickJS C
  build; no external Python/Node/Lua runtime needed for unit tests); license files
  present; schema/diagnostic registry files valid JSON; branch policy/cutover/maintenance
  policy recorded; no old CMake compatibility API exported from new crates; old-product
  docs clearly separated on old line.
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
3. **Pixi EnvironmentProvider + tool discovery (D62/S5)**: probe `pixi.toml`/`pixi.lock`,
   resolve build toolchains/project interpreters, return explicit environment delta; no
   PATH preparation; record snapshot digest; v1 tool discovery from host PATH records
   path/version (host-provided); explicit `system` fallback marked `non-hermetic`;
   managed `polyorch tool install` is Phase 2 (never implicit download). Explicit bindings
   only: no `mode` selector, implicit adapter-default discovery, or core delegation to
   rustup/mise/proto. PolyOrch orchestration scripts use embedded QuickJS, not a
   provider-resolved interpreter (D62/S1).
4. **Lock/locked/frozen engine**: lock per DESIGN §4 (no artifact content digests; RFC
   8785 JCS canonical digests; deterministic serialization). Default may write lock/
   materialize env; `--locked` never modifies lock but allows locked provisioning (including
   explicit `polyorch env install --locked`); `--frozen` = locked + no network/downloads/
   installs/env writes + hermetic only; missing tools/env/non-hermetic hard fail; dev
   overrides rejected under locked/frozen.
5. **Tasks, built-in operations, and embedded JS scripts (D62/S1)**:
   - built-in `copy` (existing confinement/atomic-replace/permission rules) and new
     filesystem `link` (`symlink`/`hardlink`, workspace-confined, same-device hardlink,
     explicit platform/permission diagnostics, never silent copy downgrade);
   - single Rust operation registry for built-in ops, exposed identically as TOML tasks,
     leaf CLI (`polyorch fs copy`/`polyorch fs link`), and generated JS host bindings
     (`polyorch.fs.copy`/`polyorch.fs.link` + `.d.ts`); parity tests across entry points;
     no duplicate PolyOrch-maintained script libraries;
   - `exec` command array (no shell/`$` expansion) or JS/ES module script (`runtime = "js"`,
     optional literal `args`) executed by embedded QuickJS (pinned vendored C/FFI,
     statically linked into PolyOrch) inside a self-spawned same-binary isolated runner
     subprocess with captured logs/exit, cancellation/process-tree cleanup, and
     time/instruction/memory limits;
   - JS host API v1 is workspace-confined fs/task context only; no arbitrary shell/child-
     process binding; native tools/packagers run as adapter actions or `exec` command tasks;
     packaging formats/compiler link steps are not built-in;
   - `cwd` in workspace; literal env + `pass_env`/`secrets` allowlists, fixed precedence,
     redaction; typed needs/inputs/outputs/platforms; no implicit hooks; no external
     Python/Node/Lua orchestration runtime; Starlark stays backlog; native toolchains
     still provided by Pixi/system. `--frozen` needs no script interpreter download;
     host scripts are not claimed as OS-sandboxed (Docker/Podman later).
6. **CLI/machine contract**: query commands single JSON document
   `{schemaVersion, command, data, diagnostics}`; execution commands NDJSON events with
   schemaVersion/seq/type/taskId and final runFinished exitCode; diagnostic object/categories;
   exit codes 0/1/2/3 (3 = explicit SKIP); deterministic topological+lexicographic order;
   `plan` and `--dry-run` show resolved commands/cwd/redacted env inputs/outputs without
   executing; explicit dev source flags (`--source`, `POLYORCH_DEV_SOURCE`). Add leaf
   `polyorch fs copy`/`polyorch fs link` commands from the shared operation registry.
   v1 scheduler runs one action node at a time deterministically (native tool parallelism
   preserved); `--jobs` >1 rejected until Phase 2. No TUI/Web/IDE in v1; `why`/`explain`
   cover graph/dependency/plan/blocking only, not cache misses (D62/S2/S3/S6).
7. **Provenance**: source commit/dirty marker, target/adapter, task kind, script path+
   digest, embedded QuickJS/PolyOrch version, command/cwd, toolchain/interpreter
   version/path/provider, artifact structured platform prerequisites, environment snapshot
   digest, input/output digests, secret names only, dev/release marker; dirty sources and
   dev overrides cannot be labeled release.
8. **Release pipeline**: GitHub Releases Linux x64 archive + `.sha256`; `.polyorch-version`
   exact `X.Y.Z`; `tools/polyorch` wrapper verifies checksum, atomically caches per
   version/platform with lock, works offline from cache, rejects downloads under frozen and
   dev overrides under locked/frozen; `.polyorch.local.toml` gitignored override mechanism;
   `polyorch` semver requirement and `schema` exact-match validation; v1 checksums are
   integrity only (not publisher authentication); release only from clean tagged commit;
   release binary statically links vendored QuickJS (no external script interpreter needed)
   and records CI-measured Linux compatibility baseline (glibc/libstdc++ minimums) with an
   old-glibc baseline smoke test (D62/S1/S4); no glibc bundling.
9. **Diagnostics/schema evolution (R5)**: implement `schemas/diagnostics.json` registry
   with fixed areas and immutable `POLYORCH_<AREA>_<SLUG>` codes; generated docs/object;
   CI gate (emitted codes registered, every registered code tested/explained, no ad-hoc
   strings); four independent integer schema versions in envelopes; additive-only same-
   major golden compatibility tests and unknown-field tolerance tests; explicit migrate
   command reserved; include PLATFORM-domain prerequisite diagnostics (D62/S4).
10. **Tests/fixtures**: integration fixture Cargo + CMake/C++ + embedded JS script + Pixi;
    JSON schema/event golden snapshots; operation parity tests TOML/leaf CLI/JS host for
    copy/link including path/symlink/hardlink/cross-device/permission/replace cases; JS
    runner isolation, limits, cancellation, log capture, no-shell-host negative tests;
    Linux platform prerequisite comparison/ELF derivation tests where implemented; negative
    tests for locked/frozen drift, non-hermetic under frozen, missing tool/interpreter,
    wrong platform/host, dirty provenance, env-secret redaction, invalid config/refs/cycles,
    version range/schema mismatch; fake internal seam contract tests; release wrapper smoke
    from clean download.

Acceptance for v0.1.0:
- From a clean checkout, fixture demonstrates explicit bindings/typed refs/canonical
  platforms, `graph/plan/doctor` single-JSON output, build/test via CMake + Cargo, built-in
  copy/link tasks, embedded JS script task using QuickJS host API (same op as leaf CLI),
  lock generated, `env install --locked` provisioning, `--frozen` pass and planted
  drift/non-hermetic/missing-tool failures, NDJSON event order and exit codes, dry-run
  no-execution/redaction, provenance records, diagnostic registry gate/golden schemas.
- Release archive runs on Linux x64 without Rust/Python installation for core commands;
  embedded QuickJS executes JS script tasks immediately/offline (no external interpreter
  provisioned); no external interpreter bundled in archive; release Linux compatibility
  prerequisites recorded and baseline smoke checked; checksum/cache/offline wrapper pin
  verified; dev override rejected under locked/frozen.
- Benchmark harness runs and records baseline graph/plan time/memory for 100/1,000/10,000
  synthetic targets (no fixed numeric SLO invented before data, R6).
- All negative tests fail for the intended reason; clippy/fmt/test green; docs updated.

## 6. Phase 2: Multi-Language, Providers, Protocol, Platform Expansion

Trigger: Phase 1 acceptance passed and v0.1.0 released; scope additions require this plan's
update (and explicit ruling if vcpkg/Conan/Docker are pulled into v1).

Entry gates before external protocol/parallel work:
- Protocol specification frozen per DESIGN §6 (explicit cancellation, no batch, reverse
  requests forbidden, size/timeout/crash/EOF/seq/backpressure/error-code/version rules) and
  fake external-process contract fixtures passing; Phase 1 internal seam plus fixtures
  already reviewed.

Phase 2 is split into ordered waves (D61/R6):

- **Phase 2a — core and trust first:** external JSON-RPC 2.0 stdio protocol per DESIGN §6
  (version negotiation, capability discovery, event stream, explicit `$/cancelRequest`,
  error/diagnostic mapping, timeouts/limits/crash handling/backpressure, contract fixtures,
  reference external sample); vcpkg and Conan DependencyProviders (native manifests/locks
  truth, no transcription, independent namespaces/conflict diagnostics); Docker/Podman
  ExecutionProvider (digest lock, mounts/UID/rootless/platform, separate image packaging
  target); managed tool store (`polyorch tool install <name>@<version>` for `pixi`, optional
  `uv` only; built-in pinned catalog version/platform -> official URL+SHA-256; explicit
  only, no implicit/locked/frozen tool download; mirror match digest; cache
  atomic/locked; `tool list|verify|remove`; lock records source/path/digest incl. host
  executable digest); parallel scheduler per DESIGN §7; GitHub Immutable Releases +
  Artifact Attestations (OIDC/Sigstore; wrapper optional verify/print command; Docker
  buildx attestations + digest); first demand-backed distribution channel (for example
  Homebrew tap with documented credential/owner/rollback; 2b adds more channels one at a
  time: Scoop/winget, Pixi/conda-forge, apt/deb, cargo/npm/PyPI wrappers only with clear
  role); conda provider via environment contract; optional Xrepo only on real demand.
- **Phase 2b — language breadth by real fixture order:** Python PEP 517/uv, Node/pnpm
  workspaces, dotnet/NuGet, Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild, Colcon/ROS 2
  (wrap, map underlay/overlay to environment layers); LuaRocks only when a real rockspec
  project exists. Each adapter needs a real/representative fixture + contract tests before
  entering mainline.
- **Phase 2c — platforms by CI evidence + structured prerequisites:** Linux arm64 →
  macOS (x64/arm64 per available runner) → Windows x64; only claim after CI runner
  verification; others explicit SKIP exit 3; `requires_host` remains enforced. Implement
  optional structured platform prerequisites (libc/glibc/libstdc++/kernel/distro/macOS/
  MSVC) host probe, ELF inspection where applicable, and pre-execution/import validation
  (D62/S4); no loongarch64/riscv64 claims without CI evidence.
- Cross-cutting: MCP server adapter first over the same JSON/events API; TUI thin
  prototype only after machine contract stability (views limited to existing features;
  no parallel/cache/Bundle views before features exist); IDE thin CLI/JSON adapter (no
  DAP); Web deferred (future serve loopback/read-only + token for writes); clients never
  own subprocesses/credentials; cross-repo CI dual-track templates; dev
  link/status/unlink workflow; diagnostic registry/schema evolution per DESIGN §7
  (D62/S2/S3).

Acceptance: each adapter/provider has contract tests and a real fixture; fake protocol
fixtures negative-tested (cancel still responds, batch/reverse rejected, oversize/timeout/
crash mapped); parallel scheduler does not change event schema/exit codes and passes
conflict/exclusive/fail-fast/keep-going/output-isolation tests; managed tool store passes
digest/mirror/cache/frozen tests; platform matrix verified only for platforms in CI;
platform prerequisite checks produce stable diagnostics before execution/import;
lock/frozen and provenance semantics hold across providers; no second package lock; no
silent environment fallback; no toolchain bundling/mode/automatic adapter discovery.

## 7. Phase 3: Ecosystem and Scale (Only on Measured Triggers + Ruling)

Each candidate requires evidence satisfying its trigger and a new explicit ruling:
- **Task result cache:** CI/local event telemetry shows ≥2 runs re-executing the same
  unchanged inputs significantly, with stable declared inputs/outputs; measure before
  implementing.
- **Affected analysis:** target graph large enough and PR CI demonstrably runs many
  unrelated targets (statistics from plan/events), not merely by target count assumption.
- **Remote execution/remote cache:** local `--jobs` and caching stable, tasks hermetic
  (explicit inputs/outputs/env/secrets) and single-machine parallelism saturated.
- **WASM light plugins:** external JSON-RPC protocol has real third-party adapters/
  providers and isolation/distribution/performance pain; no second plugin mechanism before.
- **Bundle/CAS and CacheBackend/BundleStore extension faces (D62/S2):** only on real
  cross-machine/offline environment-sharing or compliance demand; requires separate
  Bundle manifest/CAS/base-delta/dedup/GC design, trust/signature/attestation aligned with
  R3, platform prerequisites (D62/S4), licensing/redistribution rules, optional OCI
  transport; never in `polyorch.lock`; no managed toolchain bundling by default; CacheBackend/
  BundleStore are new future extension faces, not v1 faces.
- **Offline mirrors/SBOM/provenance expansion:** real enterprise offline/compliance/mirror
  distribution requirement; SBOM may start as incremental provenance/release attachment.
- **Starlark/Pkl/CUE:** only when ≥2 real repos duplicate the same non-expressible TOML
  macro and script/plugin solutions are clearly insufficient; current default stays
  TOML-only; embedded JS scripts cover task glue; Pkl/CUE remain unadopted.
- **Bazel/Buck2 evaluation:** only when measured graph/scheduler bottleneck proves core
  limits; evaluate selectively, never wholesale replacement.
- Migrate remaining embedded-CMake consumers to CLI-based workflow only after new core is
  proven, without compatibility shims in core.
- Performance: Phase 1/2 build benchmark harness for synthetic 100/1,000/10,000 targets
  measuring graph/plan time and memory; set SLOs only after baseline measurements; do not
  introduce daemon/cache/remote before evidence.

## 8. Risks and Mitigations

| Risk | Mitigation |
|---|---|
| Scope creep into build system/package manager | Enforce boundary in schema/contracts; reject build config transcription; phase-gate additions |
| External protocol complexity / plugin soup | Keep four faces orthogonal; capability-gated minimal methods; canonical fixtures; no plugin-to-plugin calls |
| Distribution/supply-chain gaps (bus factor 1, no tags today) | Release from clean tags; SHA-256 + version pin/wrapper in Phase 1; signing/channels Phase 2; documented release checklist |
| Script fragmentation / arbitrary code risk | Single embedded QuickJS JS stack (no duplicate script tech/SDK), workspace-confined host fs/no shell host binding, same-binary isolated runner + resource limits, explicit task graph, plan/dry-run, no implicit hooks, no inline shell in TOML, inputs/outputs, provenance, opt-in secrets |
| Embedded engine supply-chain/update risk | Pin vendored QuickJS version; C compiler only at build time; static link/self-contained release; license/SBOM/security update checks; serialization limits/fuzz tests; keep Starlark backlog only |
| Linux binary compatibility mismatch | Record measured glibc/libstdc++ baseline in release/artifact metadata; PEP 600 tuple/GLIBCXX symbol-version checks, static/musl rules, optional kernel/distro constraints, old-glibc baseline smoke; stable pre-execution/import diagnostics; no glibc bundling |
| Missing/stale provider executable (`pixi`, `uv`, `docker`) | Probe + explicit error with fix hint; record version/source; no implicit downloads; `--locked` may provision locked env, `--frozen` requires preinstalled hermetic state |
| Hidden environment drift (system fallback, PATH) | Explicit provider selection; non-hermetic marking allowed only normal/`--locked`, rejected in `--frozen`; injection-contract PATH (D51 lesson) |
| Frozen vs fresh CI confusion | Two-mode contract (`--locked` lock-immutable + locked provisioning; `--frozen` locked+offline+no writes+hermetic); tests for planted drift and non-hermetic lock |
| Task secret/path leakage | Confined copy rules, `pass_env`/`secrets` allowlists, fixed env precedence, redaction tests, release guard script digests and dirty-source block |
| Checksum overclaim / wrapper supply chain | Docs state SHA-256 integrity only; Phase 2 attestations/signing; wrapper cache lock/atomic checksum/offline behavior and dev-override rejection tested |
| Parallel oversubscription | v1 sequential core execution with native tool parallelism; Phase 2 opt-in `--jobs` with conflict tests |
| Historical docs drift/unsupported claims | Fix O2/O4/O5 status and keep next-gen docs authoritative for new line; governance gates |
| Single host/OS baseline | v1 Linux x64 only; expand only with verified CI runners; platform capability explicit |

## 9. Open Items (Not Yet Ruled / Deferred)

- Working branch name finalization (`next` placeholder) and concrete governance/CI
  workflow separation on old vs new branch; old-line maintenance window end date and
  consumer migration guide content (R1 resolved policy, details pending Phase 0).
- vcpkg/Conan/Docker/Podman and extra adapters/platforms remain Phase 2 in the ordered
  waves above unless user reopens scope; each adapter/platform needs its real fixture and
  CI evidence.
- Managed tool store exact catalog entries/update automation (which `pixi`/`uv` versions
  are listed per PolyOrch release) and concrete cache path conventions per OS; policy
  resolved in D61/R2, implementation in Phase 2.
- Release credentials/secrets for first `v0.1.0` GitHub release; exact `actions/attest`
  workflow file and attestation verification UX in wrapper (R3 policy resolved, Phase 2
  implementation details); GitHub Immutable Release availability check; future cosign/
  minisign trigger when non-GitHub mirror/offline need appears.
- Concrete diagnostic code registry contents/explanation docs and schema migration tool
  details (policy resolved D61/R5; Phase 1 registers initial codes/tests; benchmark
  target numbers pending baseline harness measurements).
- D62/S1 implementation details pending: exact pinned QuickJS version/upgrade policy,
  final JS host binding names/signatures/flags, `.d.ts` generation input, resource-limit
  defaults, `link` task exact field spellings and Windows permission diagnostics.
- D62/S4 implementation details pending: exact optional structured prerequisite schema
  field spellings/version parser, ELF scanner implementation (`readelf`/Rust parser),
  libstdc++ symbol-version probe method, `distro_constraint` simple predicate grammar,
  measured glibc/libstdc++ baselines for PolyOrch releases; musl/loongarch/riscv additions
  remain CI-gated.
- Phase 3 items remain evidence-gated and require a new ruling when their triggers fire
  (cache/affected/remote/WASM/offline mirrors/Bundle+CAS/SBOM/Starlark/Bazel evaluation).
- Historical current-product open items (T-H7 legacy knob removal, python face beta, Rust
  deferred register, O2/O5 whitepaper claim cleanup) remain on the current line; O4 has a
  closure record in `history-archive.md` and status is updated.

## 10. Definition of Done (Phase 1 / v0.1.0)

- [ ] `cargo fmt --check`, `cargo clippy`, `cargo test` green on Linux x64.
- [ ] JSON Schema files (config/lock/events/diagnostics) and golden CLI JSON snapshots
  committed; schema validation tests; config binding/platform/ref/cycle validation tests.
- [ ] Fixture workspace builds/tests through CMake, Cargo, built-in copy/link, embedded
  QuickJS JS script task, Pixi env with explicit bindings, canonical platforms, typed
  needs; operation registry parity across TOML/leaf CLI/JS host; runner isolation/limits/
  cancellation tests; no external Python/Node/Lua orchestration runtime required.
- [ ] Lockfile generation (no artifact content digests, JCS canonical digests),
  `env install --locked`, `--locked`/`--frozen` pass and negative tests (drift,
  non-hermetic, missing tool/env, dev override rejected).
- [ ] Task security tests: copy/link escape/symlink/hardlink/overwrite/permissions/
  cross-device failures, env precedence, `pass_env`/`secrets` redaction, no shell
  expansion, no arbitrary JS host shell/child-process binding; provenance includes script
  digest/QuickJS version/platform prerequisites; dirty-source release guard tested.
- [ ] Query single-JSON envelope and execution NDJSON event schema/order/final exitCode
  tests; diagnostics object/categories/registry gate; exit codes 0/1/2/3; dry-run
  no-execution/redaction; schema-version/additive-compat golden tests.
- [ ] Sequence: v1 executes nodes sequentially in deterministic topological order; native
  tools keep internal parallelism; `--jobs` >1 rejected until Phase 2. External protocol
  internal seam/fixtures tested; protocol exposed only in Phase 2 after freeze gate.
- [ ] Release archive + `.sha256` + exact `.polyorch-version` + wrapper cache/checksum/
  offline/dev-override tests; release notes/changelog tagged `v0.1.0`; MIT OR Apache-2.0
  files present; v1 integrity-only wording documented; release metadata records measured
  Linux compatibility baseline (glibc/libstdc++ minimums); old-glibc baseline smoke passes.
- [ ] Branch topology applied (new branch keeps history/governance, removes old product
  tree, old line maintenance-only, cutover/migration policy documented); benchmark
  harness baseline recorded for 100/1k/10k synthetic targets.
- [ ] No external interpreter/tool bundled (embedded pinned QuickJS is statically linked
  and documented); no old CMake compatibility layer in new crates.
- [ ] Governance gates (`bash scripts/check.sh --strict`) remain green after doc updates.

## 11. Evidence Notes (C2)

External facts referenced by this plan (CI tools, lock semantics, protocol precedents,
checksum/attestation limits, task practices, embedded QuickJS/script-engine precedents,
cache/Bundle/client patterns, Linux binary compatibility and structured prerequisites,
dependency authority, toolchain/lockfile patterns, managed-tool/release-channel patterns,
diagnostics/schema evolution, parallel/output practices) are cited with primary-source
URLs and the 2026-12-18 / 2026-12-21 check dates in [DESIGN.md](./DESIGN.md) §11 and the
whitepaper adjudication record. Unimplemented ecosystem-specific adapter behavior remains
TBD until each phase verifies primary sources (C2).
