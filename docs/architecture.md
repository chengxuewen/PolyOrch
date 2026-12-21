# PolyOrch Architecture Design

| Field | Value |
|---|---|
| Status | Target architecture baseline for the next-generation replacement (D56-D62); **not implemented yet** |
| Date | 2026-12-21 |
| Decision basis | [`../.agents/memorys/decisions.md`](../.agents/memorys/decisions.md) D56-D62; [next-generation whitepaper](./plans/next-gen-orchestrator/WHITEPAPER.md) |
| Detailed contracts | [DESIGN.md](./plans/next-gen-orchestrator/DESIGN.md), [PLAN.md](./plans/next-gen-orchestrator/PLAN.md), [ARCHITECTURE.md](./plans/next-gen-orchestrator/ARCHITECTURE.md) |

> **Authority and current line.** Authority is federated (C2): `docs/derived/` describes the
> working product surface, `docs/architecture.md` and `docs/modules/` describe the design
> baseline, and `docs/plans/` holds tracked implementation plans. `docs/whitepaper.md` is
> the frozen v1.0 record, not the working authority. The source tree on this branch still
> contains the old CMake helper surface (D16), which is maintenance-only under the D61/R1
> branch policy; the replacement implementation starts on a new long-lived branch (working
> name `next`). Old-line details remain in git history and `.agents/memorys/decisions.md`.

## Design Invariants

These invariants outrank every diagram below and carry forward the six principles proven
by earlier generations:

1. **Pin everything that affects build results in the repository.** No build-affecting
   configuration may live in user global state; tools, environments, native locks, and
   script inputs are recorded and checked.
2. **Discovery, derivation, and forwarding only; never transcription.** Native manifests
   remain the single source of truth for native configuration. PolyOrch records
   orchestration facts and references native locks/digests; it does not copy compiler
   flags, dependency versions, link options, or build semantics into `polyorch.toml`.
3. **Native build tools and manifests remain the single authority for their projects.**
   CMake, Cargo, dotnet, Gradle, Flutter, Colcon, package managers, and container engines
   own compilation, linking, packaging, dependency resolution, and internal build graphs.
4. **Zero intrusion into bridged project directories.** PolyOrch writes no generated file
   into a native project directory; artifacts and state live in declared output/provenance
   locations.
5. **Optional absence degrades with an explicit message; suspicious toolchain origins fail
   hard; capability gaps produce explicit SKIP or failure, never silent green.**
6. **PolyOrch does not reimplement build engines, package managers, or container engines.**
   It does not create a second dependency lock, archive format, compiler, or container
   runtime.

Additional approved principles (D56-D62): static parseable configuration first;
machine-readable output first; four orthogonal extension faces; one Rust implementation per
built-in operation exposed uniformly to TOML/CLI/JS; explicit typed cross-target edges;
embedded self-contained script runtime; host-first tool discovery with a narrow explicit
managed store; measured triggers before cache/remote/Bundle infrastructure; thin clients
over a stable JSON/event contract.

## System Overview

```mermaid
flowchart TB
  subgraph Clients["Thin clients"]
    CLI["v1: polyorch CLI<br/>single-JSON queries / NDJSON execution events"]
    MCP["Phase 2: MCP server (before IDE plugin)"]
    TUI["Phase 2: TUI thin client"]
    FUT["Later: loopback read-only serve / IDE adapter"]
  end

  subgraph Core["PolyOrch core (single Rust binary)"]
    CFG["Static polyorch.toml + schema<br/>explicit bindings + typed needs"]
    GRAPH["Target / artifact graph<br/>planner + platform matrix"]
    LOCK["Lock / frozen + platform prerequisites<br/>glibc / libstdc++ / libc / kernel / distro"]
    OPS["Operation registry: single Rust impl<br/>fs.copy / fs.link"]
    SCHED["Scheduler: v1 sequential deterministic<br/>Phase 2 --jobs N"]
    SCRIPT["Embedded QuickJS runtime<br/>runtime=js; same-binary isolated runner"]
    EVT["Events / diagnostics / exit codes<br/>schema versions + diagnostic registry"]
    PROV["Provenance: script digest/engine version<br/>env snapshot + input/output digests"]
  end

  subgraph Faces["Four orthogonal extension faces"]
    ADAPT["BuildAdapter<br/>v1 CMake / Cargo / process"]
    ENV["Toolchain / EnvironmentProvider<br/>Pixi v1 + explicit system"]
    DEP["DependencyProvider<br/>Phase 2 vcpkg / Conan"]
    EXEC["ExecutionProvider<br/>v1 host; Phase 2 Docker/Podman"]
  end

  subgraph Native["Native tools and manifests (build authority)"]
    TOOLS["CMake / Cargo / ecosystem tools<br/>build / test / install / pack"]
    MANI["CMakeLists / Cargo.toml / pyproject / ...<br/>internal dependencies + native locks"]
  end

  subgraph Output["Artifacts and governance outputs"]
    ART["Artifacts + structured prerequisites<br/>content digests in provenance/artifacts"]
    LFILE["polyorch.lock<br/>resolution/plan only; no output digests"]
  end

  CLI --> CFG
  MCP --> CFG
  TUI -.-> CFG
  FUT -.-> CFG
  CFG --> GRAPH --> SCHED
  CFG --> LOCK
  SCHED --> OPS
  SCHED --> SCRIPT
  SCHED --> ADAPT
  ADAPT --> TOOLS
  MANI --> ADAPT
  ENV --> TOOLS
  DEP --> TOOLS
  EXEC --> TOOLS
  SCRIPT -->|"polyorch.fs.* host bindings<br/>(workspace-confined only)"| OPS
  CLI -->|"leaf: polyorch fs copy / fs link"| OPS
  SCHED --> EVT
  SCHED --> PROV
  OPS --> ART
  SCRIPT --> PROV
  ADAPT --> ART
  PROV --> ART
  LOCK --> LFILE
```

## 1. Product Position and Implementation Form

PolyOrch is a Rust workspace build orchestrator and control plane. Its primary configuration
is `polyorch.toml`; its executable is `polyorch`; its core is a single Rust binary. It does
not compile or package code itself: native tools stay responsible for their work while
PolyOrch owns connection, ordering, environment resolution, bounded execution, lock/frozen
behavior, diagnostics, and provenance.

The replacement is a **direct replacement without a compatibility layer** on a new
long-lived branch (working name `next`); the old CMake helper surface stays on the old line
maintenance-only until the v0.1.0 cutover and archival (D56-D61). The implementation
status is tracked in [`.agents/memorys/status.md`](../.agents/memorys/status.md) and
[D62](../.agents/memorys/decisions.md).

**v1 scope:** Linux x64 + Pixi, built-in Cargo/CMake/process adapters, built-in
`copy`/`link` operations, embedded QuickJS JS scripts, explicit typed target graph,
locked/frozen lock modes, sequential deterministic scheduling, full CLI/JSON/event/
diagnostics/exit-code contract, host PATH tool discovery, release archive with checksum and
wrapper, and minimal provenance/platform-baseline metadata. Everything else follows the
phased boundaries in [PLAN.md](./plans/next-gen-orchestrator/PLAN.md).

## 2. Configuration and Dependency-Graph Authority

`polyorch.toml` is static, parseable TOML validated against a versioned JSON schema. It
declares orchestration and connection facts only: workspace metadata, target-to-native-
manifest mapping, primary adapter, typed `needs` edges, platform filters, named
`env`/`deps`/`exec` bindings (directly or via `[defaults]`), matrix expansion, and task
wiring. Unknown keys, absolute paths, build flags/dependency versions/commands in
non-task tables, duplicate ids, unknown references, and cycles fail validation with stable
diagnostics.

- **Native manifests own project-internal dependencies and native locks.** Adapters may
  probe native facts through `probe`/`graph` (for example CMake File API, `cargo metadata`);
  PolyOrch does not reparse or replace native build graphs.
- **Cross-target edges are explicit typed `needs`:** `target:<id>`,
  `target:<id>#<verb>`, `task:<id>`, and `artifact:<target>/<artifact-id>`. Adapters do not
  auto-infer cross-target edges into the core graph (D62/S6).
- **No v1 config language extensions:** no `[workspace] members`, singular `[target.*]`,
  untyped mixed `deps` lists, target-level `outputs`, TOML condition/variable
  interpolation, or implicit filename/platform-to-provider matching. Deterministic matrix/
  template expansion is allowed; configuration remains data, not a program.
- No compiler flags, dependency versions, link options, test/build semantics, or package
  resolution rules belong in `polyorch.toml` (invariant 2).

## 3. Built-in Operations and Embedded Script Runtime

PolyOrch owns built-in deterministic filesystem operations, not general-purpose build
logic:

- **`copy`:** workspace-confined paths; no absolute/`..` escape; symlinks not followed by
  default; out-of-workspace links rejected; atomic `replace`; executable bits preserved,
  setuid/setgid stripped; outputs constrained to declared paths.
- **`link`:** filesystem `symlink`/`hardlink` staging (distinct from compiler/linker work);
  workspace-confined source/destination/target; hardlinks same-filesystem only; explicit
  platform/permission diagnostics; never silently downgraded to copy.
- **Packaging/archive formats and compiler/linker steps are not built-in operations.**
  Adapter `pack`/`install` or `exec` command tasks invoke native tools/packagers; JS scripts
  generate layouts/manifests or call workspace-confined host fs operations. No tar/zip/
  wheel/container implementation is duplicated in core.

**Single operation registry (D62/S1):** every built-in atomic operation has one Rust
implementation, schema, validation, and diagnostics, exposed uniformly as (a) TOML task
(`kind = "copy" | "link"`), (b) leaf CLI command (`polyorch fs copy` / `polyorch fs link`),
and (c) embedded JS host binding (`polyorch.fs.copy` / `polyorch.fs.link`, generated
`.d.ts`). No PolyOrch-maintained Python/JS wrapper library duplicates the implementation;
the same parity cases exercise all entry points.

**Script stack (D62/S1, supersedes the script-runtime parts of D58):** the single v1
orchestration script stack is **embedded QuickJS**, vendored and statically linked into
the `polyorch` binary (build-time C compiler; end-user release binary self-contained and
offline-capable for scripts). Script tasks use JS/ES modules (`.js`/`.mjs`, explicit
`runtime = "js"`) and run in a **self-spawned same-binary isolated runner subprocess**:
parent passes task inputs/workspace/limits, captures stdout/stderr/logs/exit, maps nonzero
exit to failure, and kills the process tree on cancellation. Time/instruction/memory limits
are enforced. The v1 JS host surface is workspace-confined fs/task context only and exposes
**no arbitrary shell or child-process binding**; host scripts are not claimed as an
OS-level sandbox (Docker/Podman ExecutionProvider is Phase 2). No external Python/Lua/Node
runtime is bundled or required for orchestration scripts; Boa is rejected as experimental;
Starlark remains backlog-only for future config macros. Script tasks record script path/
digest, engine/PolyOrch version, environment snapshot, inputs/outputs, and secret names
only in provenance.

All `exec` tasks follow D60/A4 security rules: no implicit shell/`$` expansion; workspace-
confined cwd; default clean provider environment plus literal `env`; host variables only
via explicit `pass_env`; secrets only via explicit `secrets` (values redacted everywhere);
fixed precedence `task.env` > `secrets`/`pass_env` > provider env > platform defaults; no
implicit global hooks; dirty/dev overrides never labeled release.

## 4. Four Orthogonal Extension Faces

| Face | Responsibility | v1 | Later (ordered) |
|---|---|---|---|
| **BuildAdapter** | Discover native targets/tasks/artifacts and invoke native build/test/pack/clean verbs; coupled ecosystems own their internal dependency resolution and native locks | CMake, Cargo, process (Rust traits) | Phase 2b by real fixture order: Python PEP 517/uv -> Node/pnpm -> dotnet/NuGet -> Gradle/Android -> Flutter/Dart -> SwiftPM/xcodebuild -> Colcon/ROS 2; LuaRocks only with a real rockspec; Xrepo only on real demand |
| **Toolchain/EnvironmentProvider** | Resolve build tools, toolchains, project interpreters, environment packages; return exact paths/versions and explicit environment deltas | Pixi + explicit `system` fallback (`non-hermetic`) | conda/SDK providers; Phase 2 narrow managed store `pixi`/optional `uv` (explicit install only) |
| **DependencyProvider** | Supply orthogonal external dependencies without transcribing manifests into `polyorch.toml` | none | Phase 2a vcpkg/Conan (native manifests/locks authoritative); optional Xrepo on real demand |
| **ExecutionProvider** | Control where commands run (host, container) | host | Phase 2a Docker/Podman (digest-pinned image, mounts/UID/rootless/platform); image packaging is a separate artifact task |

First-party implementations are compiled Rust traits inside the core. Third-party
extensions use external processes speaking JSON-RPC 2.0 over stdio (newline-delimited
messages; explicit cancellation; no batch; no reverse requests; protocol freeze gate) in
Phase 2 after contract fixtures pass. No dynamic-library ABI in v1. CacheBackend and
BundleStore are **not** v1 extension faces; Bundle/CAS is a Phase 3 trigger-gated candidate
(D62/S2). Xmake/Xrepo remain reference corpus and package-management source only; Lua/Xmake
are not embedded into the core.

## 5. Environment, Platforms, and Linux Compatibility

**Toolchain resolution (D62/S5):** explicit `[env.*]` EnvironmentProvider bindings plus
explicit target/task fields or `[defaults]`; v1 discovers host PATH and records path/version,
with explicit `system` fallback marked `non-hermetic`. Phase 2 managed store is narrow:
`pixi` and optional `uv` only, explicit `polyorch tool install <name>@<version>` with a
built-in pinned version/platform -> official URL + SHA-256 catalog, atomic locked cache,
`list|verify|remove`, never implicit/locked/frozen downloads. Lock records
`source(managed|host)/path/digest` including host executable digest; `--frozen` verifies and
never installs. No `mode = auto|managed|system|path`, no implicit adapter-default
discovery, no core delegation to rustup/mise/proto, no managed compilers/container engines/
plugin binaries, and no toolchain bundling.

**Canonical platforms (D62/S4):** short `os-arch` IDs (`linux-x64`, `linux-arm64`,
`macos-x64`, `macos-arm64`, `windows-x64`, `android-arm64`, `ios-arm64`) map at adapter/
provider boundaries to Rust triples, Pixi/Conda subdirs, and CMake names. v1 validates only
`linux-x64`; Phase 2c adds Linux arm64 -> macOS -> Windows only with CI runner evidence;
unsupported combinations report explicit SKIP (exit 3). No arch-first rename and no
loongarch64/riscv64 support claims without CI evidence.

**Structured prerequisites (optional, additive; beside the ID, never inside it):**
`libc: "glibc" | "musl" | "static"`, `glibc_min`, `libstdcxx_min` (symbol version such as
`GLIBCXX_3.4.19`), optional `linux_kernel_min`, optional `distro_constraint` (default
None; matched against host os-release), later `macos_min_version`/`msvc_runtime_min`.
Distribution names never enter platform IDs and distro package names are diagnostic hints
only.

**Linux binary compatibility checks (Phase 2c/3 before execution/import):**

1. Match canonical platform and libc/ABI rule; static artifacts skip libc checks.
2. Dynamic glibc artifacts require host glibc and compare `(host major, minor) >= required`
   (PEP 600 semantics).
3. C++ dynamic artifacts check host `libstdc++.so.6` for the highest required
   `GLIBCXX_*`/`CXXABI_*` symbol version rather than guessing from a compiler version.
4. Dynamic musl requires musl loader; optional kernel/distro constraints use host probe and
   `/etc/os-release`; distro constraints default to None.
5. Prerequisites may be declared explicitly or derived from ELF inspection (`PT_INTERP`,
   `DT_NEEDED`, `.gnu.version_r`); explicit declarations may raise but not lower detected
   requirements; failures produce a stable PLATFORM-domain diagnostic before launch/import.
6. PolyOrch release/artifact CI records its measured glibc/libstdc++ baseline and runs an
   old-glibc baseline smoke test; never bundles glibc. musl or new architecture support
   requires additive schema/CI decisions.

## 6. Lock, Frozen Modes, and Provenance

`polyorch.lock` is deterministic canonical JSON recording resolution/plan only: schema
version, PolyOrch version, workspace/target-graph digests, platform matrix, adapter/provider
versions and lock hashes, tool source/path/digest, environment snapshots (including embedded
QuickJS engine version reference), native lock paths/digests, and artifact plan ids/kinds/
selectors. It **never contains build-output content digests**; those live in provenance/
`polyorch artifacts --json` (and future Bundle manifests). Canonical hashing uses RFC 8785
JCS semantics and comparison is reformat-invariant.

- **default:** resolves/probes, may settle lock and materialize environments through
  providers.
- **`--locked`:** asserts lock matches inputs/resolution; never modifies lock; may
  materialize locked missing environments/downloads; records explicit `system` fallback as
  `non-hermetic`. No implicit tool-binary downloads.
- **`--frozen`:** locked behavior plus no network/downloads/installation/environment writes
  and hermetic-only state; locked tools/environments must already exist at locked paths;
  dev overrides rejected; embedded QuickJS requires no interpreter download.

Provenance records PolyOrch/QuickJS versions, schema/protocol versions, source commit/dirty
state, `dev|release` marker, target/adapter, command/cwd, toolchain/interpreter, structured
platform prerequisites, environment snapshot digest, script path/digest, input/output
digests, gate/test results, and secret names only. Dirty sources and local dev overrides
never produce release markers. Artifact prerequisite metadata lives in provenance/artifacts
(not lock); future Bundle import reuses the same prerequisite model.

**No v1 task-result cache, CAS, Bundle export/import, CacheBackend, or BundleStore
(D62/S2):** all are Phase 3 candidates requiring measured triggers and a new ruling with
separate manifest/CAS/GC/trust/attestation/prerequisite/licensing design; OCI/HTTP stores
are optional future transports only. `why`/`explain` cover graph/dependencies/planning/
blocking, not cache-miss explanation before cache exists.

## 7. Machine Interface, Diagnostics, and Schema Evolution

- **CLI query commands** (`graph`, `list`, `describe`, `plan`, `doctor`, `env show`,
  `artifacts`, `explain`, `schema`) and execution commands (`build`, `test`, `pack`, `run`,
  `env install --locked`, leaf `fs copy`/`fs link`) expose single-JSON query envelopes and
  NDJSON execution events with monotonic `seq`, `taskId`, event type, final
  `runFinished.exitCode`.
- **Exit codes:** `0` success; `1` build/test/task failure; `2` usage/config/schema/lock/
  frozen/tool/platform validation failure; `3` explicit capability SKIP.
- **Diagnostic codes:** immutable ASCII strings `POLYORCH_<AREA>_<SLUG>` with fixed AREA set
  (CONFIG, LOCK, FROZEN, TOOL, PLATFORM, ADAPTER, PROVIDER, TASK, PROVENANCE, RELEASE,
  USAGE, INTERNAL), single registry `schemas/diagnostics.json`, generated docs/objects, and
  a CI gate enforcing registry coverage/tests; messages are human-editable, codes are
  immutable, secret values never appear, deprecated codes keep replacement metadata.
- **Schema versions:** four independent integer versions for `polyorch.toml` `schema`,
  `polyorch.lock` `schemaVersion`, and query/event/diagnostic `schemaVersion` envelopes;
  same-major evolution is additive only (unknown fields/events/enum values tolerated);
  breaking changes require major/version bumps plus migration notes and explicit
  `polyorch migrate` (never automatic lock/config edits; event dual-emit window when
  needed).
- **Client order (D62/S3):** v1 has CLI/JSON/events only; TUI is a Phase 2 thin client
  after contract stability (only existing capabilities); MCP server adapter precedes a
  dedicated IDE plugin; IDE integration is a thin CLI/JSON adapter (no DAP); Web is
  deferred (future loopback/read-only serve with token/auth for writes). Clients never own
  core subprocesses or credentials; no LSP/debugger/full Docker-management UI is built.
- **Scheduling:** v1 deterministic topological order, one action/task node at a time
  (native tools keep internal parallelism), topological+lexicographic ordering. Phase 2
  adds opt-in `--jobs N` with bounded deterministic queueing, output-overlap/nesting
  conflict serialization, `exclusive`, fail-fast/`--keep-going`, per-task isolated logs,
  process-tree cancellation, `supports_job_hint`, unchanged event/exit schema.

## 8. Security and Trust Boundaries

- No implicit code execution during resolution/installation under `--frozen`; tasks and
  adapters are code-execution boundaries shown by `plan`/`--dry-run`.
- Embedded JS scripts run in an isolated same-binary runner subprocess with resource limits
  and workspace-confined host bindings; no arbitrary shell/child-process binding in v1;
  host scripts are not OS-level sandboxes; container execution is Phase 2.
- Host env variables and secrets are opt-in allowlists (`pass_env`/`secrets`), redacted
  everywhere; copy/link rules keep workspace confinement with safe symlink/hardlink and
  overwrite handling; platform prerequisite failures are diagnostic, not security
  authentication.
- PATH/environment injection is explicit and recorded; no silent ambient fallback; tool
  provider binaries (`pixi`, `uv`, `cmake`, `cargo`, `docker`, `podman`) are discovered/
  pinned or reported missing, never bundled (embedded QuickJS is part of the PolyOrch
  binary).
- Release trust: v1 GitHub Releases archives + SHA-256 checksums are integrity-only (not
  publisher authentication); `.polyorch-version` exact version; wrapper atomic cache,
  offline operation from cache, checksum verification, no frozen downloads, dev overrides
  rejected under locked/frozen. Phase 2 adds GitHub Immutable Releases + Artifact
  Attestations (OIDC/Sigstore, SLSA Build L2, optional offline verification) and channels
  one at a time on real demand (Docker digest image, Homebrew own tap, Scoop/winget,
  Pixi/conda-forge, apt/deb, cargo/npm/PyPI wrappers only with documented owner/credential
  controls and rollback). cosign/minisign self-managed keys, SBOM, and offline mirrors are
  trigger-based later items.

## 9. Delivery Phases and Boundary

- **Phase 0:** apply branch topology (`next` long-lived branch; keep history/governance,
  remove old product tree on new branch; old line maintenance-only), dual license, Rust
  workspace skeleton (including vendored QuickJS C build lane), freeze draft schemas/
  diagnostic registry, CLI contract tests, benchmark harness skeleton, branch/cutover/
  migration policy.
- **Phase 1 (v0.1.0, Linux x64 + Pixi):** built-in Cargo/CMake/process adapters; Pixi env;
  `copy`/`link` operations with single operation registry (TOML/leaf CLI/JS host); embedded
  QuickJS isolated runner; explicit typed graph; lock/locked/frozen; task security;
  diagnostics/schema versions; deterministic sequential scheduler; host PATH discovery;
  release archive + checksum + wrapper + measured Linux compatibility baseline; minimal
  provenance; representative fixture.
- **Phase 2:** 2a external JSON-RPC 2.0 protocol freeze/contract fixtures, vcpkg/Conan,
  Docker/Podman, narrow managed store, parallel `--jobs N`, attestations + first demanded
  channel; 2b adapters by real fixture order; 2c platforms by CI evidence + structured
  prerequisite probe/validation; cross-cutting MCP first, TUI thin prototype after contract
  stability, IDE adapter, Web deferred.
- **Phase 3 (measured triggers + new ruling):** task cache, affected analysis, remote
  execution/remote cache, WASM plugins, offline mirrors/SBOM/provenance expansion,
  Bundle/CAS + future CacheBackend/BundleStore, Starlark/Pkl/CUE evaluation, selective
  Bazel/Buck2 evaluation; benchmark 100/1,000/10,000 synthetic targets before setting
  performance targets; no daemon/cache/remote before evidence.

## Superseded From The Whitepaper

- **Delivery form:** the frozen v1.0 record's Lua/Xmake-addon model was replaced by D16's
  CMake helper surface; D56-D62 now define the next-generation Rust CLI/TOML target as a
  direct replacement on branch `next` (no compatibility layer). The old CMake helper
  surface remains on the old line maintenance-only.
- **Engine role:** Xmake is no longer a PolyOrch engine; it remains reference corpus and a
  package-management design source only. PolyOrch does not generate Xmake projects or
  replace native build engines.
- **Script runtime:** D58's environment-provided external interpreter policy is superseded
  in part by D62/S1: v1 orchestration scripts use embedded QuickJS JS with a single
  operation registry and isolated runner; external Python/Node/Lua orchestration runtimes
  are not core; Starlark remains backlog.
- **Caching/Bundle/TUI:** task cache, CAS, Bundle export/import, CacheBackend/BundleStore,
  TUI/Web/IDE clients are not v1 scope (D62/S2/S3); they follow measured Phase 2/3 boundaries
  in [PLAN.md](./plans/next-gen-orchestrator/PLAN.md).

## Related Documents

- [`./plans/next-gen-orchestrator/DESIGN.md`](./plans/next-gen-orchestrator/DESIGN.md) — detailed schemas, contracts, protocol, CLI, tests, release design, C2 evidence notes
- [`./plans/next-gen-orchestrator/PLAN.md`](./plans/next-gen-orchestrator/PLAN.md) — phases, acceptance, risks, open items
- [`./plans/next-gen-orchestrator/WHITEPAPER.md`](./plans/next-gen-orchestrator/WHITEPAPER.md) — history, rationale, D56-D62 adjudications
- [`./README.md`](./README.md) — documentation hub and reading paths
- [`./derived/adapters.md`](./derived/adapters.md), [`./derived/cli.md`](./derived/cli.md), [`./derived/environment.md`](./derived/environment.md), [`./derived/outline.md`](./derived/outline.md)
- [`./modules/00-overview.md`](./modules/00-overview.md) — module reference
- [`../.agents/memorys/decisions.md`](../.agents/memorys/decisions.md) — full decision ledger

## External Source Notes (C2)

External facts summarized here are checked against primary sources; full citations and
implementation-phase references are in
[`plans/next-gen-orchestrator/DESIGN.md`](./plans/next-gen-orchestrator/DESIGN.md) §11:

- RFC 8785 JSON Canonicalization Scheme — https://www.rfc-editor.org/rfc/rfc8785.html
- JSON-RPC 2.0 specification — https://www.jsonrpc.org/specification
- PEP 600 manylinux glibc compatibility tags — https://peps.python.org/pep-0600/
- QuickJS (embeddable C ECMAScript engine, ES2025 near-complete) — https://bellard.org/quickjs/
- Boa (self-described experimental Rust JS engine) — https://github.com/boa-dev/boa
- GitHub Artifact Attestations / Immutable Releases — https://docs.github.com/en/actions/concepts/security/artifact-attestations, https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases
- Pixi multi-platform / system requirements — https://pixi.prefix.dev/latest/workspace/multi_platform_configuration, https://pixi.prefix.dev/latest/workspace/system_requirements
