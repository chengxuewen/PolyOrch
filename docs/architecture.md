# PolyOrch Architecture Design

| Field | Value |
|---|---|
| Status | Target architecture baseline for the next-generation replacement (D56-D65); Phase 0a foundation in progress on `next`; product phases begin after G0b freeze |
| Date | 2026-12-21 |
| Decision basis | [`../.agents/memorys/decisions.md`](../.agents/memorys/decisions.md) D56-D65; [next-generation whitepaper](./plans/next-gen-orchestrator/WHITEPAPER.md) |
| Detailed contracts | [DESIGN.md](./plans/next-gen-orchestrator/DESIGN.md), [PLAN.md](./plans/next-gen-orchestrator/PLAN.md), [ARCHITECTURE.md](./plans/next-gen-orchestrator/ARCHITECTURE.md) |

> **Authority and current line.** Authority is federated (C2): `docs/derived/` describes the
> working product surface, `docs/architecture.md` and `docs/modules/` describe the design
> baseline, and `docs/plans/` holds tracked implementation plans. `docs/whitepaper.md` is
> the frozen v1.0 record, not the working authority. Branch `next` carries the Rust
> workspace skeleton and Phase 0a contracts; the old CMake helper surface (D16) lives on
> the old line, maintenance-only under the D61/R1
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

Additional approved principles (D56-D65): static parseable configuration first;
machine-readable output first; four orthogonal extension faces with one explicit external
JSON-RPC protocol; one Rust implementation per built-in operation exposed uniformly to
TOML/CLI/JS; explicit typed cross-target edges and artifact handoff; embedded self-contained
QuickJS script runtime; host-first tool discovery with a narrow explicit managed store;
measured triggers before cache/remote/Bundle infrastructure; thin clients over a stable
JSON/event contract; honest guarantee tiers for lock/frozen/probe purity; portable lock
plus host-local observations; explicit plugin trust/pinning; staged freeze/delivery gates.

## System Overview

```mermaid
flowchart TB
  subgraph Clients["Thin clients"]
    CLI["v1: polyorch CLI<br/>single-JSON queries / NDJSON execution events"]
    MCP["Phase 2a-2: MCP server (before clients)"]
    TUI["Phase 2b: TUI thin frontend (full-screen Workspace Outline; --plain fallback)"]
    IDE["Phase 2c: IDE thin CLI/JSON adapter"]
  end

  subgraph Core["PolyOrch core (single Rust binary)"]
    CFG["Static polyorch.toml schema v1<br/>platform_sets, single-provider bindings, plugins table"]
    GRAPH["Target / artifact graph<br/>planner + platform slices + dependents query"]
    LOCK["Portable per-platform lock<br/>local-state/provenance host observations"]
    OPS["Operation registry + fd-relative fs layer<br/>fs.copy / fs.link + host fs primitives"]
    SCHED["v1 sequential deterministic<br/>Phase 2 jobserver/bounded --jobs N<br/>workspace single-writer lock"]
    SCRIPT["Official QuickJS 2026-06-04 embedded<br/>isolated runner, limits, deterministic profile"]
    EVT["Query/events/diagnostics/exit matrix<br/>four versioned contracts + registry"]
    PROV["Core-computed provenance/artifacts<br/>canonical tree SHA-256 + release guard"]
  end

  subgraph Faces["Four orthogonal extension faces"]
    ADAPT["BuildAdapter<br/>v1 CMake / Cargo / process"]
    ENV["Toolchain / EnvironmentProvider<br/>Pixi v1 + explicit system"]
    DEP["DependencyProvider<br/>Phase 2a-2 vcpkg / Conan"]
    EXEC["ExecutionProvider<br/>v1 host; Phase 2a-2 Docker/Podman"]
    PLUG["External plugins: [plugins.<id>]<br/>JSON-RPC 2.0 stdio, four-face contracts"]
  end

  subgraph Native["Native tools and manifests (build authority)"]
    TOOLS["CMake / Cargo / ecosystem tools<br/>build / test / install / pack"]
    MANI["CMakeLists / Cargo.toml / pyproject / ...<br/>internal dependencies + native locks"]
  end

  subgraph Output["Artifacts and governance outputs"]
    ART["Artifacts + structured prerequisites<br/>canonical tree digests in provenance/artifacts"]
    LFILE["polyorch.lock<br/>portable per-platform resolution only"]
    STATE[".polyorch/runs/<run-id>/<br/>private logs/events/provenance; local-state.json"]
  end

  CLI --> CFG
  MCP --> CFG
  TUI -.-> CFG
  IDE -.-> CFG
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
  SCRIPT -->|"polyorch.fs.* workspace/declared-output only"| OPS
  CLI -->|"leaf: polyorch fs copy / fs link"| OPS
  SCHED --> EVT
  SCHED --> PROV
  OPS --> ART
  SCRIPT --> PROV
  ADAPT --> ART
  PROV --> STATE
  LOCK --> LFILE
  PLUG -.-> Faces
```

## 1. Product Position and Implementation Form

PolyOrch is a Rust workspace build orchestrator and control plane. Its primary configuration
is `polyorch.toml`; its executable is `polyorch`; its core is a single Rust binary. It does
not compile or package code itself: native tools stay responsible for their work while
PolyOrch owns connection, ordering, environment resolution, bounded execution, lock/frozen
behavior, diagnostics, and provenance.

The replacement is a **direct replacement without a compatibility layer** on a new
long-lived branch `next` (LR1); the old CMake helper surface stays on the old line
maintenance-only until the v0.1.0 cutover and archival (D56-D61). Delivery is staged
(D64 #13): Phase 0a decisions/basis -> Phase 0b schema-freeze gate; Phase 1a core vertical
slice -> Phase 1b release/adoption; Phase 2a-1 external protocol/fixtures -> Phase 2a-2
providers/store/parallel/attestations/exporters; 2b adapters; 2c platforms; Phase 3
measured-trigger candidates.

**v1 scope:** Linux x64 + Pixi, built-in Cargo/CMake/process adapters, built-in
`copy`/`link` operations and JS host API, embedded official Bellard QuickJS `2026-06-04`
JS scripts, explicit typed target graph/artifact handoff, portable per-platform lock,
locked/frozen modes with honest guarantee tiers, sequential deterministic scheduling +
workspace single-writer lock, full CLI/query/event/diagnostics/exit contract, `init`/
`doctor`/`dependents`/`clean` commands, host PATH tool discovery, release archive with
checksum/wrapper/third-party notices, measured Linux compatibility baseline and
unconditional old-glibc smoke, canonical provenance/artifacts and release guard. Everything
else follows [PLAN.md](./plans/next-gen-orchestrator/PLAN.md).

## 2. Configuration and Dependency-Graph Authority

`polyorch.toml` is static, parseable TOML validated against a versioned closed JSON schema
(`schema` integer exact-match). Top-level tables: `[workspace]`, `[defaults]`,
`[targets.<id>]`, `[env.<id>]`, `[deps.<id>]`, `[exec.<id>]`, `[platform_sets.<id>]`,
`[tasks.<id>]`, `[plugins.<id>]`. Unknown keys, absolute paths, build flags/dependency
versions/commands outside allowed task/process descriptors, duplicate ids, unknown refs,
cycles, ambiguous bare ids, and free-form metadata fail validation.

- **Native manifests own project-internal dependencies and native locks.** Adapters probe
  native facts through read-only `probe`/explicit configure (CMake File API, `cargo
  metadata --locked --offline` etc.); PolyOrch does not reparse or replace native build
  graphs.
- **Cross-target edges are explicit typed `needs`:** `target:<id>` (default verb build),
  `target:<id>#<verb>` (adapter-declared build/test/pack/clean/run), `task:<id>`, and
  `artifact:<target>/<artifact-id>` (canonical artifact ref grammar). Adapters never
  auto-infer cross-target edges; artifact locators are passed to consumers via explicit
  typed binding and/or provider contribution, never by implicit path guessing or `$VAR`
  interpolation.
- **No v1 config language extensions:** no `[workspace] members`, singular `[target.*]`,
  untyped mixed `deps` lists, target-level `outputs`, free-form `metadata`, provider
  fallback lists, or TOML condition/variable interpolation. `[platform_sets.<id>]`
  is a named canonical-platform list only; targets/tasks reference it via `platform_set`.
  Bindings use one explicit `provider` each; multiple named bindings are selectable per
  target/task, never stacked/silently fallen back.
- Task schema is closed per kind: `native` (`target`+`verb`), `group` (`needs` only),
  `copy` (`from`/`to`/`exclude`/`replace`; `to` is output), `link` (`mode`/`from`/`to`/
  `replace`; `to` is output), `exec` (command array XOR JS script + `runtime = "js"` +
  literal `args`), with optional `timeout`/`exclusive`/`limits`, declared inputs/outputs,
  clean env + `pass_env`/`secrets` allowlists.
- Typed adapter selectors are validated native names only (CMake `preset`/`native_target`;
  Cargo `package`/`profile`/`features`); raw compiler flags/link options/dependency
  versions are rejected. No compiler flags, dependency versions, link options, test/build
  semantics, or package resolution rules belong in `polyorch.toml` (invariant 2).

## 3. Built-in Operations and Embedded Script Runtime

PolyOrch owns built-in deterministic filesystem operations, not general-purpose build
logic:

- **`copy`:** workspace-relative paths enforced by fd-relative confinement (Linux `openat2`
  `RESOLVE_BENEATH|RESOLVE_NO_SYMLINKS|RESOLVE_NO_MAGICLINKS` with component-wise
  dirfd/`O_NOFOLLOW` fallback), not pre-check/open race; reject special files/FIFO/device/
  socket/multi-link sources; symlinks not followed by default, only preserved when target
  stays in workspace; executable bit preserved, setuid/setgid/sticky stripped; owner/xattr/
  ACL not copied; defined glob dialect (`*`,`**`,`?`,`[chars]`, `/` separated, case-
  sensitive Linux v1, deterministic sorted, no brace/extglob); no directory merge, non-empty
  directory destination fails; `replace = true` atomically replaces only file/symlink/empty
  dir via same-parent temp+rename.
- **`link`:** filesystem `symlink`/`hardlink` staging (distinct from compiler/linker work);
  workspace-confined source/destination/target; symlink target normalized inside workspace;
  hardlinks same-filesystem regular files only; explicit platform/permission/cross-device
  diagnostics; never silently downgraded to copy; atomic replace rules as copy.
- **Packaging/archive formats and compiler/linker steps are not built-in operations.**
  Adapter `pack`/`install` or `exec` command tasks invoke native tools/packagers; JS scripts
  generate layouts/manifests via workspace-confined host fs operations. No tar/zip/wheel/
  container implementation in core.
- **Single operation registry + JS host API:** every built-in atomic operation has one Rust
  implementation/schema/diagnostics, exposed uniformly as TOML task, leaf CLI
  (`polyorch fs copy`/`fs link`), and embedded JS host binding (`polyorch.fs.*`, generated
  `.d.ts`); host fs primitives (`readFile`/`writeFile`/`mkdir`/`readDir`/`stat`/`remove`/
  `rename`) share the same fd-relative layer: workspace read, writes ONLY under declared
  task outputs, atomic temp+rename. All entry points share validation/diagnostics/parity
  tests.
- **Script stack:** single v1 orchestration stack is pinned official Bellard QuickJS
  `2026-06-04` snapshot, vendored with digest/LICENSE/patches and statically linked into
  the `polyorch` binary. Script tasks use JS/ES modules (`.js`/`.mjs`, explicit
  `runtime = "js"`) in a self-spawned same-binary isolated runner subprocess with captured
  logs/exit, cancellation/process-tree cleanup, and default limits (time 60 s / memory
  256 MiB / C stack 1 MiB / interrupt ticks documented / log-event buffer 16 MiB,
  overridable via task `timeout`/`limits`). Modules resolve only relative workspace files
  (no bare/node_modules/absolute/`..`/escaping symlinks); `std`/`os` modules and bytecode
  (`JS_ReadObject`/qjsc) are disabled; no arbitrary shell/child-process/network host
  binding. Deterministic profile fixes UTC timezone/locale and clock/seeded PRNG
  (configurable values recorded in provenance). Task context is read-only (id/kind/cwd/
  platform/inputs/outputs/args/authorized env+secret names/values only via allowlist);
  logs redacted before persistence/emission; failure via throw/rejection/`polyorch.fail`
  maps to exit 1 + stable diagnostic; `.d.ts` generated from interface schema and checked.
  The runner is resource/fault containment, NOT an OS security sandbox (host scripts are
  trusted repo code; no external Python/Lua/Node runtime; Boa rejected; Starlark
  backlog-only). QuickJS update/CVE watch/fuzz/ASan policy and third-party notices are owned
  release obligations (D64 #6/#7/#8).
- All `exec` tasks follow D60/A4 + D64 #10 security rules: no implicit shell/`$` expansion;
  workspace-confined cwd; default clean provider environment plus literal `env`; host
  variables only via explicit `pass_env` (missing variable fails hard); secrets only via
  explicit `secrets` (missing fails); precedence `task.env` > `secrets` > `pass_env` >
  provider env > platform defaults; streaming literal redaction of declared secret values
  in textual logs/events/diagnostics/errors before write/emission with bounded overlap
  buffer `<redacted:NAME>`; honest boundary: encoded/transformed/binary output or secrets
  written into task artifacts are NOT guaranteed removed (rotate on suspected leak); secret
  names may be recorded, values never in lock/config/provenance/events. No implicit global
  hooks; dirty/dev overrides never labeled release.
- **Archive extraction / tool store / wrapper safety:** checksum-verified archives extract
  into fresh private 0700 temp dir under cache root; allowlist regular files/directories
  only (reject absolute/`..`/drive prefix/symlink/hardlink/device/FIFO/socket/special mode/
  size-or-ratio bomb); sanitized permissions; atomic move into private 0700 cache; file
  lock with stale recovery; reverify cached executable digest before use; wrapper parses
  locked/frozen/dev-override flags before download and extracts securely.
- **Release guard:** exact git check `git status --porcelain=v2 -z --untracked-files=all
  --ignore-submodules=none` at start and after build (after-build ignores declared
  outputs/.polyorch/gitignored; tracked config/lock/scripts are tracked at HEAD). Normal
  runs are not blocked by dirty/untracked/submodule/dev-override states: they emit
  warnings, record provenance origin `dev`, and only a clean exact-tagged commit with
  matching lock yields `release`; missing git => unverified. Local provenance is unsigned
  audit metadata (Phase 2a-2 attestations handle publisher authenticity).

## 4. Four Orthogonal Extension Faces

| Face | Responsibility | v1 | Later (ordered) |
|---|---|---|---|
| **BuildAdapter** | Discover native targets/tasks/artifacts and invoke native build/test/pack/clean/run verbs; capability card exposes readonly vs configure probe, job hint, cancel/events, output/contribution declarations | CMake, Cargo, process (Rust traits + contract cards) | Phase 2b by real fixture order: Python PEP 517/uv -> Node/pnpm -> dotnet/NuGet -> Gradle/Android -> Flutter/Dart -> SwiftPM/xcodebuild -> Colcon/ROS 2; LuaRocks only real rockspec; Xrepo only real demand |
| **Toolchain/EnvironmentProvider** | Resolve tools/toolchains/interpreters/environment packages; typed binding fields; explicit env delta | Pixi (`manifest`/`lockfile`/`environment`) + explicit `system` (`locked: false`, non-hermetic) | conda/SDK providers Phase 2a-2; narrow managed store `pixi`/optional `uv`/pinned `vcpkg` bundle (explicit install, deps managed auto-ensure) |
| **DependencyProvider** | Typed contribution protocol (env deltas/toolchain files/prefixes/lock identity) consumed by adapters; native locks authoritative | none | Phase 2a-2 vcpkg/Conan; Xrepo only on recorded real demand in Phase 2b |
| **ExecutionProvider** | Control where commands run (host/container); workspace mount/UID/network/platform; built-in copy/link stay host-side | host | Phase 2a-2 Docker/Podman (digest image, mounts/UID/rootless/platform); image packaging separate task |

- **Built-in adapter contracts (D64 #5):** CMake enforces out-of-tree build root under
  declared output/state and rejects source-tree `binaryDir`; File API configure is explicit;
  native preset/target selector; artifacts locators + pack install staging. Cargo validates
  package/profile/features native names; maps `--locked`/`--frozen` to `--locked`/
  `--locked --offline`; uses stable `--message-format=json` for diagnostics/artifacts;
  test outcome by exit/log (no nightly JSON dependency). Process manifest reuses task
  schema. Pixi binding typed fields; locked calls `materializeLocked` (`pixi install
  --locked`), frozen only `verifyLocked`/already-present (never Pixi `--frozen` as
  freshness-check substitute); provider contributions merge with conflict diagnostics.
- **Plugin trust/pinning (D64 #12):** external plugins configured only via
  `[plugins.<id>]` (`kind`, explicit `command` array no shell/no implicit PATH/no
  download, optional `env`/`pass_env`/`secrets` allowlist); lock/provenance record logical
  identity (id/kind/self-reported name+version/protocol/command digest) and local
  executable digest verification per portable-lock rules; plugins are code execution
  boundaries equal to project scripts (no host sandbox in v1); plugin-reported events/
  artifacts/metadata are untrusted, core revalidates/recomputes digests and owns
  authoritative events/diagnostics/exit code; plugin binaries are NOT in managed store and
  release guard covers their executables.
- First-party implementations are compiled Rust traits inside the core. Third-party
  extensions use JSON-RPC 2.0 over stdio with the normative four-face protocol (D64 #12):
  newline-delimited UTF-8, stdout protocol-only, stderr logs, batch rejected, reverse
  requests forbidden, initialize/initialized/shutdown/exit + protocol version/capability
  negotiation, methods `adapter/*`/`env/*`/`dep/*`/`exec/*`, `$/event` notifications
  correlated by requestId and stored as internal plugin-reported records with per-client
  `seq` (core event sink emits authoritative NDJSON/global `seq` when plugin task
  dispatch lands), `$/cancelRequest` (must still respond once; races/late ignored; kill
  child tree), fixed error code table + `error.data` diagnostic/pluginCode mapping,
  default bounded 16 MiB line/event-buffer/stderr/timeout/backpressure/crash/EOF rules.
  External exposure is Phase 2a-1 gated by four-face fake fixtures and negative tests.
- CacheBackend/BundleStore are not v1/Phase2 extension faces; Bundle/CAS is Phase 3
  trigger-gated (D62/S2). Xmake/Xrepo remain reference corpus/package source only.

## 5. Environment, Platforms, and Linux Compatibility

**Toolchain resolution (D64 #2/#5):** explicit single-provider `[env.*]` binding with
typed fields, or explicit `system` fallback marked non-hermetic; host PATH discovery
records path/version; managed store Phase 2a-2 narrow `pixi`/optional `uv` only, explicit
`polyorch tool install <name>@<version>`, pinned catalog official URL+SHA-256, atomic
locked cache, `list|verify|remove`, never implicit/locked/frozen downloads, frozen
verify-only. Host tool path/digest in local state/provenance; portable lock logical
identity; no mode selector/implicit adapter-default discovery/rustup-mise-proto
delegation/managed compilers/container engines/plugin binaries/toolchain Bundle. QuickJS
scripts never use provider-resolved interpreters.

**Canonical platforms (D62/S4):** short `os-arch` IDs (`linux-x64`, `linux-arm64`,
`macos-x64`, `macos-arm64`, `windows-x64`, `android-arm64`, `ios-arm64`) map at adapter/
provider boundaries to Rust triples, Pixi/Conda subdirs, CMake names. v1 validates only
`linux-x64`; Phase 2c adds Linux arm64 -> macOS -> Windows only with named CI runner
ownership/evidence; unsupported valid platform capability SKIP exit 3; unknown platform
id error exit 2; prerequisite unmet exit 2. No arch-first rename and no loongarch64/riscv64
claims without CI evidence.

**Structured prerequisites (optional additive beside ID):** `libc: "glibc"|"musl"|"static"`,
`glibc_min`, `libstdcxx` symbol-version floor(s) covering `GLIBCXX_*`/`CXXABI_*` families,
optional `linux_kernel_min`, optional `distro_constraint` (default None; os-release),
later `macos_min_version`/`msvc_runtime_min`; distribution names never in platform IDs,
package names diagnostic hints only.

**Linux binary compatibility checks (Phase 2c/3 before execution/import):** canonical
platform + libc rule; static skip libc checks (but still C++ runtime if dynamic); dynamic
glibc compare `(host major,minor) >= required` (PEP 600); C++ check host `libstdc++.so.6`
for required GLIBCXX/CXXABI symbol versions; musl loader; optional kernel/distro probe;
ELF inspection (`PT_INTERP`, `DT_NEEDED`, `.gnu.version_r`, e_machine/class) or explicit
declaration may raise not lower; pre-run/pre-import stable PLATFORM diagnostics; release
CI records measured glibc/libstdc++ baseline and runs unconditional pinned old-glibc
smoke; never bundles glibc. musl/new architecture additions require later additive schema/
CI decisions.

## 6. Lock, Frozen Modes, and Provenance

`polyorch.lock` is deterministic canonical JSON (JCS parsed identity, reformat-invariant)
recording portable per-platform resolution/plan only: `schemaVersion`, informational
`generatedBy` (CLI/adapter versions excluded from identity), explicit input digests
(config/task scripts/native manifest-lock identities), platform-keyed target-graph digest,
adapter contract ids, provider lock/snapshot identities, logical tool identities
(name/version/source; managed digest catalog-pinned), environment snapshot/`locked`,
concrete QuickJS version `2026-06-04`+snapshot digest, artifact plan ids/kinds. It NEVER
contains output content digests or host paths/host executable digests (those in
`.polyorch/local-state.json`/provenance). Host A lock validates on host B; CLI/adapter
patch upgrades do not churn identity; QuickJS/version/resolution changes bump/fail; all
resolved declared platform slices stored from day one; unsupported valid slice SKIP 3.

- **default:** read-only probes (explicit configure when needed), may write lock atomically
  and materialize environments through providers.
- **`--locked`:** asserts lock matches inputs/resolution; NEVER modifies lock; may
  materialize locked missing environments through provider `materializeLocked` (Pixi
  `pixi install --locked`) and download locked packages; no implicit tool downloads;
  provider/tool selection cannot change (system allowed only if already selected; recorded
  non-hermetic).
- **`--frozen`:** locked + PolyOrch performs NO network/download/install/environment/lock
  writes; tools/environments must exist and verify (`verifyLocked`; managed digest/host
  version+local digest); non-hermetic/system rejected; dev overrides rejected; QuickJS
  embedded needs no download. Allowed writes: task outputs, logs/events, provenance/local
  state under `.polyorch/`. No OS-level network/filesystem isolation claim on host; native
  tools may still access host/network unless project enforces offline; adapters pass
  offline flags (Cargo `--locked --offline`), preflight what they can, never translate
  PolyOrch `--frozen` to Pixi's weaker `--frozen`.
- **`hermetic/sandboxed`** is reserved for future container/sandbox execution; host v1
  never labels `hermetic: true`.
- **Probe purity:** `plan`/`--dry-run` only read-only probes; CMake File API requires
  configure, `cargo metadata` under locked/frozen flags; if full graph needs configure,
  stable diagnostic + explicit configure entry; never hidden execution of project code.
- **Provenance/artifacts (D64 #10):** separate schema/version; core writes private per-run
  dir `.polyorch/runs/<run-id>/` (0700, files 0600) atomically. Canonical tree SHA-256:
  sorted workspace-relative paths, type file/dir/symlink, executable bit only, file content
  digest, symlink target bytes; no timestamps/owner/xattr/ACL; special/multi-link rejected.
  Core computes input/output digests and recomputes adapter/plugin-reported metadata.
  Records PolyOrch/QuickJS versions, schema/protocol versions, commit/dirty/
  dev|release|unverified, target/adapter/plugin, command/cwd, toolchain, platform
  prerequisites, env snapshot digest, script path/digest, gate/test results, secret names
  only, classification. Lock still stores no output digests. Local provenance is not
  signed/tamper-proof; Phase 2a-2 attestations handle authenticity. No v1 task cache/CAS/
  Bundle/CacheBackend/BundleStore; Phase 3 trigger-gated (D62/S2). `explain`/`dependents`
  cover graph/dependency/planning/blocking/reverse graph, not cache-miss.

## 7. Machine Interface, Diagnostics, Schema Evolution, Scheduler

- **Four versioned contracts (D64 #11):** config `schema` (integer exact; strict unknown
  keys; additive optional fields only with raised `polyorch` requirement; old CLI fails
  clearly; breaking bump + explicit migrate); lock `schemaVersion` (additive non-semantic
  only; resolution-affecting bumps); machine interface query envelope + NDJSON events +
  diagnostic object `schemaVersion` (readers ignore unknown fields/events/enum values;
  additive only; breaking bump + dual-emit); provenance/artifact `schemaVersion` (same
  tolerance). Schema files: `polyorch.schema.json`, `polyorch-lock.schema.json`,
  `query.schema.json`, `events.schema.json`, `diagnostics.json` registry +
  `diagnostics.schema.json`, `provenance.schema.json`; `polyorch schema --json` exports
  all + version table.
- **CLI grammar:** workspace discovery upward `polyorch.toml`; `--manifest <path>` config
  path; `--platform <id>` single slice; `--locked`/`--frozen` mutually exclusive (frozen
  implies locked); unified selectors `target:<id>`, `target:<id>#<verb>`, `task:<id>`,
  `artifact:<target>/<artifact-id>`; bare id only if unique; commands query
  `graph/list/describe/plan/doctor/env show/artifacts/explain/dependents/schema`, execution
  `build/test/pack/run/clean/env install/init/fs copy/fs link`; `build/test/pack/clean`
  target selectors, `run` target(adapter run) or task(execute standalone), `pack`/`run`
  require selector; `--verbose`/log level; `--jobs <auto|N>` total CPU budget,
  `--workers <auto|N>` outer active wrapper cap, `--keep-going`;
  `--event-schema-version` phase-marked. Leaf fs complete args/JSON/single envelope/write
  lock/exits.
- **Outputs:** query `--json` always one `{schemaVersion, command, data, diagnostics}`
  including failures (`data:null` + diagnostics + exit code); execution `--json` always
  NDJSON ending `runFinished` (pre-run validation failure emits terminal `runFinished`
  with diagnostics/exitCode, no task events). Event payloads/status enums fixed in
  `events.schema.json` (`runStarted`, `taskStarted`, `taskLog`, `taskDiagnostic`,
  `taskArtifact`, `taskFinished`, `runFinished`); logs redacted/bounded, `taskLog` may
  coalesce under stdout backpressure while lifecycle/diagnostic events never drop; full
  event history written to run dir.
- **Diagnostics:** object `{code, severity: error|warning|note|help, message, help?,
  target?, task?, related?, detail?}`; registry `schemas/diagnostics.json`
  `{code, severity, area, summary, explanation, help?, replacement?}`; immutable ASCII
  `POLYORCH_<AREA>_<SLUG>` fixed AREA set (CONFIG, LOCK, FROZEN, TOOL, PLATFORM, ADAPTER,
  PROVIDER, TASK, PROVENANCE, RELEASE, USAGE, INTERNAL); message/help editable, code never
  renamed/reused, deprecated keeps replacement; registry/CI coverage gate; no ad-hoc
  codes; secrets never.
- **Exit/status matrix:** `0` success (partial SKIP after executed task = 0 +
  `success_with_skips`); `1` task/build/test failure, timeout, cancel, internal panic
  mapped with INTERNAL diagnostic (Phase 2 `--keep-going` any failure); `2` usage/config/schema/
  lock/frozen/tool-missing/platform prerequisite unmet/invalid plugin; `3` only valid
  canonical platform/target unsupported capability with NO task executed; unknown
  platform = 2; `runFinished.exitCode` matches process exit; failure/validation priority
  over skip.
- **Scheduler/lifecycle:** deterministic topological+lexicographic plan; task
  `timeout`/`exclusive`; cancel TERM grace→KILL, stop dispatch, diagnostics, drain, final
  runFinished; Linux process group + subreaper + /proc descendant sweep, optional
  delegated cgroup v2 kill; host best-effort documented. Parallel model (D101):
  `--jobs <auto|N>` is the whole-run CPU job budget (default `auto` = `max(1,
  floor(effective_cpus*2/3))`), `--workers <auto|N>` caps active outer wrappers
  (`workers <= jobs`). Outer workers never consume leaf jobserver tokens; GNU Make 4.4 /
  Ninja 1.13 clients each use one implicit slot, so FIFO tokens are `jobs - workers`
  when `jobs > workers`; equal-budget concurrent targets use fixed per-target 1 and
  single-node sequential runs use fixed `jobs`. CMake/Cargo jobserver-eligible actions
  receive FIFO `MAKEFLAGS` without explicit per-tool levels; non-cooperative/unknown
  targets stay exclusive/fixed; fail-closed `POLYORCH_PLATFORM_JOBSERVER_UNAVAILABLE` when
  required FIFO creation fails. Lightweight memory admission guard checks Linux
  `MemAvailable` against `max(512 MiB, total/3)` before new outer work; other platforms
  report `memoryGuard=unavailable`. `[parallel]` is typed config excluded from resolution
  lock digest; `plan` carries policy/source only while runtime events/provenance/TUI carry
  resolved host observations. No floor(N/active) snapshot; declared outputs/resource key
  overlap serialization, unknown outputs => exclusive; fail-fast/keep-going; per-task
  logs. Cross-task event order not promised deterministic.
- **Workspace concurrency/state:** mutating commands acquire workspace write lock; second
  concurrent mutating invocation fails fast exit 2 with holder diagnostic; read-only
  queries lock-free; lock released on exit; per-run private dir `.polyorch/runs/<run-id>/`
  (0700 logs 0600) retention documented; leaf fs shares lock.
- **Clients (D62/S3, D64 #13):** v1 CLI/JSON/events only; MCP server adapter first in
  Phase 2a-2 after contract stability; TUI thin frontend in Phase 2b (D78 executable
  line/streaming mode; D80 full-screen interactive UI over `ratatui 0.29`/
  `crossterm 0.28.1` with alternate screen/raw mode, panes/navigation/help/resize,
  single signal owner, terminal restore, bounded event channel/logs, and
  `--plain`/disabled line fallback; D81 adds mouse/SGR capture with keyboard fallback,
  responsive layout thresholds, scrollbar drag/track click, unified Workspace Outline
  Targets+Tasks with Needs/Used by references, log wrap/follow cache, details scroll,
  controlled SIGSTOP suspend, and Action Palette; D82 adds read-only Environments/
  Dependencies/Execution outline nodes, resolved binding/tool details, and `--env`
  selected-binding display; no duplicate engine/credentials); IDE thin CLI/JSON
  adapter in Phase 2c (after MCP and TUI); Web deferred (loopback read-only + token for
  writes); clients never own subprocesses/credentials; no DAP/LSP/debugger/full Docker UI.

## 8. Security and Trust Boundaries

- No implicit code execution during resolution/installation under `--frozen`; tasks,
  adapters, and external plugins are code-execution boundaries shown by `plan`/`--dry-run`
  (which use only read-only probes; configure explicit).
- Embedded JS scripts run in isolated same-binary QuickJS runner subprocess with resource
  limits/cancellation/workspace-only modules and declared-output writes; no shell/child-
  process/network binding/std/os/bytecode; deterministic default profile; secrets via
  allowlist with honest best-effort streaming literal redaction; runner not an OS sandbox;
  update/CVE/fuzz/ASan/license notices owned (D64 #6/#7/#10).
- Filesystem safety: fd-relative confinement (openat2/dirfd fallback), reject special/
  multi-link files, defined symlink/glob/metadata rules, non-empty directory replace fails,
  secure allowlist archive extraction/private cache/reverify, workspace write lock/private
  run dirs; secrets never in lock/config/provenance/events; secret leakage via artifacts/
  encoding documented.
- Host env/PATH injection explicit and recorded; no silent ambient fallback; provider
  selection explicit (no locked/frozen system substitution); cross-target edges explicit
  typed refs; provider contributions conflict-diagnosed; artifact handoff explicit.
- External plugins: `[plugins.<id>]` explicit command/clean env/pass_env/secrets allowlist;
  no implicit PATH/download; lock/provenance logical identity + local executable digest
  verification; trust equal to project code (no host sandbox; network/files not restricted
  in v1); core revalidates metadata/recomputes digests/owns authoritative events,
  diagnostics, exit; registry codes only; four-face fixtures gate exposure.
- Official release archives bundle the pinned `pixi` executable beside `polyorch`
  (sibling resolution wins over host PATH; BSD-3-Clause notice/checksum/attestation
  tracked); `uv`, `cmake`, `cargo`, `docker`, and `podman` are never bundled; project
  tools provision on demand from committed pixi manifests/locks into pixi's cache/
  `.pixi/envs`; host-first discovery recorded; managed store narrow Phase 2a-2
  (pixi/optional uv only, pinned catalog, atomic locked cache, verify-only frozen);
  plugin binaries not managed. Platform prerequisite checks (glibc tuple, GLIBCXX/CXXABI families, static/
  musl, kernel/distro, ELF class/machine) are diagnostics, not security authentication.
- Release trust: v1 GitHub Releases archives + SHA-256 integrity-only (not publisher
  authentication); `.polyorch-version` exact version; wrapper pre-CLI parsing, atomic
  cache, secure extraction, checksum reverify, offline from cache, no frozen downloads,
  dev overrides rejected locked/frozen; release only from clean tagged commit; old-glibc
  smoke unconditional pinned image; QuickJS third-party notices shipped/checked. Phase
  2a-2 adds GitHub Immutable Releases + Artifact Attestations (OIDC/Sigstore, SLSA Build
  L2, optional offline verify) and channels one at a time on demand; cosign/minisign only
  non-GitHub/offline need; SBOM/offline mirrors Phase 3 triggers.

## 9. Delivery Phases and Boundary

- **Phase 0a:** branch topology/dual license/Rust workspace skeleton + single contributor
  `bootstrap.sh`/`rust-toolchain.toml`/`Cargo.lock` per D65 + vendored QuickJS
  2026-06-04 build lane; resolve D64 field/spelling/default/registry/protocol table
  decisions; v1-valid fixture/examples/schema drafts; docs contradiction cleanup;
  benchmark protocol skeleton; CI skeleton.
- **Phase 0b (freeze gate):** freeze all schemas/registry/CLI/event/query/provenance/
  protocol skeleton only after schema lint/golden/unknown tolerance/example validation/
  four-face fake fixture skeletons pass; afterwards additive/version rules only.
- **Phase 1a:** core config/graph/typed needs/artifact handoff/platform_sets; CMake/Cargo/
  process adapters + capability cards; Pixi/system provider; portable lock/locked/frozen/
  probe purity; copy/link + single registry + JS host API/QuickJS/limits/determinism/
  `.d.ts`; CLI/query/events/diagnostics/exit incl init/doctor/verbose/dependents/leaf fs;
  provenance/artifact digest/streaming redaction/release guard; scheduler timeout/cancel/
  workspace lock/run dirs/log backpressure; cache-key descriptor; fixture/tests.
- **Phase 1b (v0.1.0 completion):** release pipeline/wrapper/checksums/notices;
  unconditional old-glibc pinned-image smoke; benchmark baseline 100/1k/10k with fixed
  protocol (hardware/cold-warm/repeats/statistics/artifact; thresholds later ruling);
  tutorials/examples v1-valid; fresh-CI pinned setup-pixi docs; contributor onboarding/
  bootstrap docs (flags/help/exit codes, clean-container compiler matrix, mirror
  persistence, optional Dev Container); migration guide/old-line cutover policy;
  docs/governance cleanup.
- **Phase 2a-1:** normative four-face JSON-RPC protocol/fix/negative fixtures; plugin
  config/pinning/trust; close protocol open item.
- **Phase 2a-2:** vcpkg/Conan; Docker/Podman; narrow managed store pixi/optional uv;
  parallel `--jobs` jobserver/bounded adapter/exclusive/resource locks; GitHub Immutable
  Releases + Artifact Attestations; conda provider; additive SARIF/JUnit exporters; MCP
  server adapter after contract stability; demand-backed channels are Phase 2b.
- **Phase 2b:** adapters by real fixture order Python -> Node -> dotnet -> Gradle ->
  Flutter -> SwiftPM -> Colcon (LuaRocks real rockspec; Xrepo only on recorded real
  demand, single ownership in 2b); TUI thin frontend after MCP/contract stability (D78
  line/streaming; D80 full-screen UI; D81 Workspace Outline/mouse/Action Palette with
  `--plain` fallback).
- **Phase 2c:** platforms Linux arm64 -> macOS -> Windows with named CI runner ownership +
  structured prerequisite probe/ELF validation; IDE thin CLI/JSON adapter after
  TUI/MCP; Web deferred.
- **Phase 3 (measured triggers + ruling):** opt-in exported events/provenance metrics
  (no silent telemetry) with documented formulas; task cache, affected analysis, remote
  execution/cache, WASM plugins, offline mirrors/SBOM/provenance expansion, Bundle/CAS +
  future CacheBackend/BundleStore, Starlark/Pkl/CUE evaluation, selective Bazel/Buck2
  evaluation; benchmark baseline protocol fixed, numeric SLO/threshold after measurement
  + ruling; no daemon/cache/remote before evidence.

## Superseded From The Whitepaper

- **Delivery form:** the frozen v1.0 record's Lua/Xmake-addon model was replaced by D16's
  CMake helper surface; D56-D65 define the next-generation Rust CLI/TOML target as a
  direct replacement on branch `next` (no compatibility layer). Old CMake helper surface
  remains on old line maintenance-only.
- **Contributor onboarding:** D65 makes the new-line repo-root `bootstrap.sh` the sole
  contributor entry for v1 Linux x64 (A+ system compiler probe/consent auto-install,
  `-h`/`--help`, `--install-compiler`, `--no-install-compiler`, invocation-scoped
  `--mirror cn`, existing `CC`/virtual-env reuse, `rust-toolchain.toml`/`Cargo.lock`;
  no built-in Zig/Pixi/Nix; old governance `bootstrap.sh` not carried). Released-binary
  users need no Rust/C compiler/bootstrap; `polyorch init`/`doctor` remain product
  commands and repo bootstrap does not alter `--frozen`/D62-S5 runtime rules.
- **Engine role:** Xmake is no longer a PolyOrch engine; reference corpus/package source
  only. PolyOrch does not generate Xmake projects or replace native build engines.
- **Script runtime:** D58's environment-provided external interpreter policy is superseded
  by D62/S1+D64 #6/#7: v1 orchestration scripts use pinned official Bellard QuickJS
  2026-06-04 snapshot with an isolated runner, single operation registry + JS host API;
  external Python/Node/Lua orchestration runtimes are not core; Starlark backlog-only.
- **Caching/Bundle/clients:** task cache, CAS, Bundle export/import, CacheBackend/
  BundleStore and Web are not v1 scope (D62/S2/S3, D64 #13); the TUI is a Phase 2 thin
  frontend (D78 line/streaming, D80 full-screen UI, D81 Workspace Outline/mouse/palette
  with `--plain` fallback) and
  the IDE thin adapter is Phase 2c local scope; follow measured boundaries in
  [PLAN.md](./plans/next-gen-orchestrator/PLAN.md).

## Related Documents

- [`./plans/next-gen-orchestrator/DESIGN.md`](./plans/next-gen-orchestrator/DESIGN.md) — detailed schemas, contracts, protocol, CLI, tests, release design, C2 evidence notes
- [`./plans/next-gen-orchestrator/PLAN.md`](./plans/next-gen-orchestrator/PLAN.md) — phases 0a/0b/1a/1b/2a-1/2a-2/2b/2c/3, acceptance, risks, open items
- [`./plans/next-gen-orchestrator/WHITEPAPER.md`](./plans/next-gen-orchestrator/WHITEPAPER.md) — history, rationale, D56-D65 adjudications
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
- QuickJS (official Bellard engine; 2026-06-04 release; MIT) — https://bellard.org/quickjs/
- QuickJS-ng security policy/advisories (cross-check source) — https://github.com/quickjs-ng/quickjs/blob/master/SECURITY.md
- GitHub Artifact Attestations / Immutable Releases — https://docs.github.com/en/actions/concepts/security/artifact-attestations, https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases
- Pixi multi-platform / system requirements — https://pixi.prefix.dev/latest/workspace/multi_platform_configuration, https://pixi.prefix.dev/latest/workspace/system_requirements
- LSP base protocol/cancellation — https://microsoft.github.io/language-server-protocol/specifications/specification-current
- MCP stdio/versioning — https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio
- BSP specification — https://build-server-protocol.github.io/docs/specification
- openat2 / cap-std / Python tarfile filters — https://man7.org/linux/man-pages/man2/openat2.2.html, https://docs.rs/cap-std/latest/cap_std/fs/index.html, https://docs.python.org/3/library/tarfile.html
- GNU Make jobserver / Ninja jobserver / Linux cgroup v2 — https://www.gnu.org/software/make/manual/html_node/Job-Slots.html, https://ninja-build.org/manual.html, https://docs.kernel.org/admin-guide/cgroup-v2.html
- SLSA Provenance v1 / in-toto / Nix NAR — https://slsa.dev/spec/v1.0/provenance, https://github.com/in-toto/attestation/blob/v1.0/spec/v1.0/statement.md, https://nix.dev/manual/nix/latest/protocols/nix-archive
- Contributor bootstrap (D65) — vcpkg bootstrap script under https://github.com/microsoft/vcpkg/tree/master/scripts, uv CONTRIBUTING https://raw.githubusercontent.com/astral-sh/uv/main/CONTRIBUTING.md, cc-rs https://docs.rs/cc/latest/cc/, Rust/rustup docs https://doc.rust-lang.org/book/ch01-01-installation.html + https://rust-lang.github.io/rustup/overrides.html, mirrors https://mirrors.tuna.tsinghua.edu.cn/help/rustup/ + https://rsproxy.cn/, Dev Containers https://code.visualstudio.com/docs/devcontainers/containers (all checked 2026-12-21)
