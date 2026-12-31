# PolyOrch Decisions

> Active append ledger. Historical entries (D1-D51) are preserved verbatim in
> `.agents/memorys/decisions/D0001-D0051.md`; see the generated index at
> `.agents/memorys/decisions/INDEX.md`. Append new `## D<n>:` entries below.

## D52: agent-governance port executed (P1 foundation + P2/P3 governance core, 2026-12-18, plan-driven)

Adopted the OpenDIADS-style `.agents/` single source and modular generator (`scripts/agents/`),
generated hubs/`CONSTRAINTS.md`/`SKILL.md`/`.mcp.json`/opencode `mcp{}`, canonical MCP registry
with codegraph + playwright + serena and a `.agents/pixi.toml` governance env, the tri-state gate
registry (`scripts/check.sh` + `scripts/lib/gate-protocol.sh` + `run-gate.sh`) with generic gates
(i18n, skills, MCP lock, numbering, context budget, memory digest, docs links, promises, scripts
lint, generated-tracked, manifest, commit-shape, selftests), memory split (status digest <8 KB,
history archive, backlog, decision chunks D1-D51 + INDEX), 45 adapted skills with single-owner
TRIGGERS, 6 roles + 3 teams, hooks + CI mirror, and C7-C9 conventions. OpenCode aligned with
OpenDIADS fields while retaining the working singular `plugin` key; provider restriction uses
`policies`; removed `oh-my-openagent` and `superpowers` plugins. Evidence: `bash scripts/check.sh`
green 15/15; `python3 scripts/agents/test_agents.py` green 14/14; `bash scripts/check.sh --strict`
green; product test baseline recorded before port (pass=84 fail=15 skip=50, environment-class).


## D53: user-directed front door polyorch.sh (2026-12-18)

The user directed a front door matching the OpenDIADS static-first pattern, overriding the port
plan's initial rejection of the `entry` gate. Added `polyorch.sh` with static commands `-h`,
`version` (CMakeLists.txt project version), `init` (hooks install + agents sync), `agents`/`mcp`
(delegating to the existing CLIs), `check`/`ci` (`scripts/check.sh`), `gate` (`scripts/gate.sh`),
and forwarded task execution via `POLYORCH_TOOLCHAIN=auto|pixi|native` into `.agents/pixi.toml`
(no task table). Added adapted `scripts/check-entry.sh` and the `entry` required gate leg. Fixed
`.agents/pixi.toml` task paths (`../scripts/...`) because pixi runs tasks with the manifest
directory (`.agents/`) as cwd; this also repaired the serena task. Evidence:
`bash scripts/check.sh --strict` green 20/20 required; `python3 scripts/agents/test_agents.py`
green 15/15.


## D54: governance audit repairs (2026-12-18)

A full post-port audit found donor-specific drift and gate gaps; repaired them in one pass:
adapted the remaining skill bodies and common rules to PolyOrch's real CMake/CMake-case/governance
commands and paths; fixed LSP launch (`.opencode/lsp-launch.sh` resolves node from the governance
pixi env; `init-lsp-wrap.mjs` installs npm/pip LSPs project-locally; `clang-tools`,
`rust-analyzer`, `pip`, `cmake-language-server` live in `.agents/pixi.toml`); added
`bootstrap.sh` and wired `polyorch.sh init`; CI now resolves `POLYORCH_COMMIT_RANGE` and runs
the gate under the pinned env; added `gate-ruling-evidence.sh` (D52+ evidence floor),
`check-agents-links.py`, generic `mcp_probe.py` handshakes with the optional `mcp-probe` leg;
strengthened `gate-mcp.py` (dynamic servers), `check-manifest.py`, and
`check-generated-tracked.py`; ignored `.serena/` and `.agents/.lsp-prefix/`; repaired stale
documentation paths and counts. Evidence: `bash scripts/check.sh --strict`, `scripts/check-entry.sh`,
and `python3 scripts/agents/test_agents.py` green (current counts live in status.md).


## D55: repo-audit adjudications executed (2026-12-18, user-adjudicated one by one)

After the full repo-audit, five adjudications were ruled one by one and applied together:
1. **Skills ownership (B):** retire `ecosystem-scan`; `repo-audit` owns local audit plus external
   ecosystem scan; trigger ownership consolidated in `.agents/skills/TRIGGERS.md`; `doc-audit`
   and `skill-router` references updated.
2. **OpenSpec skills (A):** remove the six `openspec-*` skills (no CLI installed; stale
   CLI-generated copies with donor paths); no OpenSpec CLI adopted.
3. **Stray tracked files + gate blind spot (B):** delete tracked `keyword` and the
   `tests/build --package .../` scratch directory; C4 scans every text file (extensionless and
   `.cmake` included) and translates one unmarked comment in `cmake/PolyOrchRustHelpers.cmake`;
   add `scripts/check-tree-hygiene.py` and the `tree-hygiene` leg (root/tests allowlists,
   whitespace-free tracked paths).
4. **Inventory drift (B):** sync `AGENTS.md` STRUCTURE/metadata/commands and remove volatile
   fields; sync `.agents/rules/README.md`; add `scripts/agents/check-inventory.py` and the
   `inventory` leg; add C10; AGENTS COMMANDS points to `.agents/memorys/conventions.md`.
5. **External P2 candidates (A):** defer skill behavior evals, OpenCode completion-gate plugin,
   deterministic anti-slop gate, and MCP offensive review skill to `.agents/memorys/backlog.md`
   with re-evaluation triggers.

Evidence: `bash scripts/check.sh --strict`, `python3 scripts/agents/test_agents.py`, and the
negative self-tests in `scripts/gate-i18n.sh`, `scripts/check-tree-hygiene.py`, and
`scripts/agents/check-inventory.py`.


## D56: next-generation PolyOrch whitepaper adjudications (2026-12-18, user-adjudicated one by one)

Ten adjudication points from the v0.2 discussion draft were walked one by one and ruled:

1. **CLI naming (A):** keep `polyorch`; no `porch` primary name or alias.
2. **Whitepaper placement (B):** full English formal edition tracked at
   `docs/plans/next-gen-orchestrator/WHITEPAPER.md`; the Chinese chat draft is not tracked.
3. **Product form (direct replacement):** the independent Rust core/CLI replaces the
   CMake helper surface on a new branch; no compatibility layer and no sunk-cost carry-over.
4. **TOML boundary (A):** `polyorch.toml` declares orchestration and connection facts only;
   native manifests stay the sole configuration truth.
5. **MVP scope (A):** one end-to-end vertical slice with Cargo/CMake/custom adapters,
   Pixi provider, JSON graph/plan/doctor/list/describe, lockfile + `--frozen`, prebuilt
   checksum-verified release, and minimal provenance; other features deferred.
6. **External protocol (A):** JSON-RPC 2.0 over stdio (newline-delimited); DAP/LSP/BSP/
   BEP/MCP are interaction references, not copied envelopes.
7. **Release (A):** GitHub Releases prebuilt binaries + SHA-256 checksums + version-pin
   file/wrapper for v0.1.0; signing and package channels follow later.
8. **Platform/provider scope (A):** Linux x64 + Pixi only in v1.
9. **Extension architecture (A):** orthogonal BuildAdapter/DependencyProvider/
   ExecutionProvider axes; first-party Rust traits built in; third-party external JSON-RPC;
   borrow xmake/xrepo layering ideas without embedding their core. CMake/C++ first-party;
   vcpkg/Conan/Docker on the same architecture (v2 timing unless scope is reopened).
10. **License (B):** MIT OR Apache-2.0 dual license for the new implementation.

Evidence: `docs/plans/next-gen-orchestrator/WHITEPAPER.md` includes the full adjudication
record and the corrected v0.3 English edition. Gate evidence is recorded in the closure
summary; run `bash scripts/check.sh --strict`.


## D57: next-generation ecosystem integration architecture adopted (2026-12-18, user-adopted)

Adopted the recommended ecosystem integration refinement after the D56 adjudication walk:

- **Four orthogonal extension faces:** BuildAdapter, Toolchain/EnvironmentProvider,
  DependencyProvider, ExecutionProvider. This makes the EnvProvider role explicit and
  supersedes the earlier "three axes" shorthand in plan prose (D56 remains historical).
  First-party faces are built-in Rust traits; third-party extensions use JSON-RPC 2.0
  over stdio.
- **Coupled suites vs orthogonal providers:** Cargo, dotnet/NuGet, pnpm/npm workspaces,
  Flutter/pub, Gradle/Maven, and Python PEP 517 frontends own their native dependency
  resolution and lockfiles; vcpkg/Conan, Pixi/system/conda/SDKs, rosdep, and Docker/Podman
  are orthogonal providers. Do not force coupled suites through an external provider.
- **Target composition:** one primary BuildAdapter per target; cross-language pipelines
  use artifact edges (CMake library -> Python/Rust packaging, server binary -> OCI image
  target); language is metadata, not an extension point.
- **Lock semantics:** `polyorch.lock` records orchestration resolution (adapter/provider
  versions, matrix expansion, graph digest, native lockfile paths/digests, environment
  snapshots, artifact plan), never a second copy of package locks; providers without a
  native lock must emit a snapshot digest or be marked non-hermetic.
- **Platform and execution:** canonical OS/arch/libc/triple platform axis with
  `requires_host` constraints (for example iOS/macOS build needs macOS host); explicit
  skip/failure on capability mismatch; Docker/Podman share an ExecutionProvider trait
  and container image packaging is a separate target/artifact with digest locking.
- **Ecosystem mapping:** C/C++ via CMake; Rust via Cargo; Python via PEP 517/uv; C# via
  dotnet; TS/JS via Node workspace/pnpm; Flutter/Dart via Flutter adapter with mobile
  SDKs; Lua via LuaRocks or process adapter; Android via Gradle; iOS/macOS via
  xcodebuild/SwiftPM; ROS/ROS 2 by wrapping Colcon and mapping underlay/overlay to
  environment layers.
- **Config escalation:** native tasks first; repository script references with
  inputs/outputs/platforms/needs for glue; no inline shell logic in TOML; v1 has no
  embedded orchestration scripting language; v2 optional sandboxed Starlark only on a
  real repeated macro need (Pkl/CUE/Jsonnet/Nix not adopted).

Recorded in `docs/plans/next-gen-orchestrator/WHITEPAPER.md` sections 9.5, 9.7, and
13.1. Evidence: live web checks on 2026-12-18 (Starlark specification, starlark-rust,
Pkl docs/bindings, CUE/Dagger docs, Nix flakes docs) and the gate run after write-back.


## D58: script runtime dependency and script language policy (2026-12-18, user-selected A)

The user selected option A for script interpreter/runtime supply:

- **Environment-provider resolution (A):** tasks declare a runtime name; the active
  Toolchain/EnvironmentProvider (Pixi in v1) resolves exact interpreter path/version.
  Explicit `provider = "system"` fallback is allowed but marked non-hermetic; optional
  Docker/Podman execution can supply the interpreter inside a digest-pinned image later.
- **Rejected:** bundling Python/Lua/Node runtimes into the PolyOrch binary/release bundle,
  and repository vendoring of interpreter binaries as a general mechanism. PolyOrch core
  stays a single Rust binary; only tasks using scripts need an interpreter.
- **Lock/frozen behavior:** interpreter version, provider identity, and environment
  snapshot/image digest go into lock/provenance; `--frozen` rejects implicit downloads and
  fallback; missing interpreter is hard failure (optional SKIP only by explicit rule).
- **Script language:** Python 3 is the default repository glue-script language (stdlib
  first; third-party deps via project environment or PEP 723 + `uv lock --script`; `uv`
  and other tools supplied by the environment provider, never bundled). Lua is allowed
  only when the project ecosystem already uses Lua, with interpreter from its env
  provider. Shell is limited to platform-specific or container-only tasks.
- **Starlark:** removed from the default v1/v2 roadmap and deferred to backlog as a
  candidate only if real repeated config-macro demand appears; Pkl/CUE/Jsonnet/Nix not
  adopted. Declarative `copy`/`exec` tasks plus external scripts cover occasional
  extensions; no implicit global hooks and no inline multi-line shell in TOML.

Recorded in `docs/plans/next-gen-orchestrator/WHITEPAPER.md` sections 9.7, 9.8, and 13.1.
Evidence: live web checks on 2026-12-18 (uv Python-version docs, Bazel rules_python
toolchain docs, Pixi manifest/environment docs, pre-commit supported languages docs,
PEP 723/uv scripts docs) and the gate run after write-back.


## D59: next-generation plan, architecture, and design docs revised (2026-12-18)

Comprehensive documentation revision applied on top of D56-D58:

- Added `docs/plans/next-gen-orchestrator/ARCHITECTURE.md`: target architecture,
  four orthogonal extension faces, coupled-suite vs orthogonal-provider model,
  config/task/script boundary, platform/lock/provenance/security, protocol overview.
- Added `docs/plans/next-gen-orchestrator/DESIGN.md`: implementation layout, data model,
  TOML schema v1 draft, lock/frozen algorithm, BuiltAdapter/provider traits, external
  JSON-RPC 2.0/stdio contract, CLI/output/exit design, release/wrapper design, test plan.
- Added `docs/plans/next-gen-orchestrator/PLAN.md`: Phase 0-3 deliverables, acceptance
  criteria, risks, open items, v0.1.0 definition of done; direct replacement on new
  branch, no compatibility layer.
- Revised `WHITEPAPER.md` for consistency: removed stale Starlark/v2 and mixed-provider
  examples, aligned phases with D58, added companion links and D56-D58 appendix rows.
- Updated `docs/README.md` doc map and `docs/architecture.md` top pointer to the
  next-generation replacement documents (current CMake-surface baseline unchanged).
- Updated `.agents/memorys/status.md`: next-generation proposal recorded; stale O4 open
  item closed with pointer to `history-archive.md:297-300`.
- All next-generation documents remain proposal-only; no Rust code, branch, or release
  artifact created. Evidence: `bash scripts/check.sh --strict` and generated-layer sync.


## D60: expert-panel review adjudications executed (2026-12-18, user-adjudicated one by one)

A five-role sequential expert-panel review (correctness, evidence/devil's advocate,
architecture/long-term, security/supply-chain/operations, delivery/ecosystem; weaker
isolation declared) audited the next-generation docs across 36 dimensions with live-web
mainstream comparison. Eight adjudication points were ruled one by one and applied:

1. **Locked/frozen modes (A):** `--locked` asserts lock unchanged (no lock writes) but
   allows locked provisioning/downloads through providers; `--frozen` = locked + no
   network/downloads/installs/environment writes + hermetic only, preinstalled tools/env
   required; dev overrides rejected under both; explicit `system`/non-hermetic allowed
   only normal/`--locked` and marked `hermetic: false`.
2. **Lock content/canonicalization (A):** lock stores resolution and artifact **plan**
   only (no output digests); output digests/provenance go to `artifacts --json`/provenance;
   canonical digests follow RFC 8785 JCS semantics; lock comparison is
   reformat-invariant.
3. **Config bindings/platforms/refs (A):** explicit target/task `env`/`deps`/`exec`
   references or `[defaults]`; no implicit filename/platform matching; canonical platform
   catalog (OS/arch/ABI canonical IDs mapped to Rust triples, Pixi subdirs, native names);
   typed `needs` refs `target:<id>`, `target:<id>#<verb>`, `task:<id>`,
   `artifact:<target>/<artifact-id>` with cycle/unknown-ref validation.
4. **Task/script security (A):** workspace-confined copy with absolute/`..` rejection,
   no symlink following by default/out-of-workspace links rejected, conflict fails unless
   `replace=true` atomic, exec bits preserved/setuid stripped; exec command arrays no
   shell or `$` expansion, script files with runtime name, cwd in workspace; default clean
   env with explicit `pass_env`/`secrets` allowlists, fixed precedence, missing secret
   fails, values redacted everywhere; release guard records script digests and blocks
   dirty/dev override; no implicit hooks.
5. **Provider tool bootstrap (A):** provider binaries never bundled; discovery explicit
   config/path (normal/`--locked`) → managed tool store (explicit `polyorch tool install`,
   Phase 2, pinned version+checksum; no implicit downloads) → host PATH (record
   path/version, host-provided); v1 only host discovery; `--frozen` requires hermetic
   preinstalled state.
6. **Release/version contract (A):** v1 SHA-256 is integrity only and must not claim
   publisher authentication; Phase 2 adds GitHub Artifact Attestations/Sigstore and
   signing; `.polyorch-version` exact `X.Y.Z`; wrapper cache/atomic/offline/locked
   behavior; `.polyorch.local.toml` gitignored override and precedence (CLI `--source` >
   `POLYORCH_DEV_SOURCE` > local file > locked release); `polyorch` is semver requirement
   (`0.1` shorthand `>=0.1.0,<0.2.0`); `schema` integer exact match, no auto-migrate in
   v1; lock records CLI/schema versions.
7. **External protocol (A):** Phase 1 keeps internal seam + fake adapter fixtures;
   Phase 2 entry gate requires frozen protocol spec + contract tests; explicit rules for
   initialize/version mismatch, reject batch, explicit `$/cancelRequest` (cancelled request
   still responds), reverse requests forbidden in protocol v1, message size limit (default
   16 MiB), per-request timeout, crash/EOF pending-request failure + process-tree cleanup,
   monotonic event seq/task id, bounded backpressure/coalescing, `shutdown`→`exit`, standard
   plus application error-code namespace.
8. **Scheduler/CLI contract (B):** v1 deterministic topological order executes one action
   node at a time (native Cargo/CMake internal parallelism preserved); Phase 2 adds opt-in
   `--jobs N` (default 1) with conflict checks and unchanged schemas; query `--json` =
   single `{schemaVersion, command, data, diagnostics}` document; execution `--json` =
   NDJSON events (runStarted/taskStarted/taskLog/taskDiagnostic/taskArtifact/taskFinished/
   runFinished) with monotonic seq, final runFinished exitCode matching process; diagnostic
   object/categories; exit codes 0 success, 1 task/build failure, 2 validation failure,
   3 explicit capability SKIP; deterministic topological+lexicographic order; `plan`/
   `--dry-run` prints resolved commands/cwd/redacted env/inputs/outputs without execution.

Write-back: updated `docs/plans/next-gen-orchestrator/{ARCHITECTURE,DESIGN,PLAN}.md`,
`WHITEPAPER.md` (row 9 four faces, D60 adjudication section, appendix/14.1 rows, examples),
added C2 evidence notes and terminology cleanup; updated `.agents/memorys/status.md`.
Evidence: `bash scripts/check.sh --strict` after write-back.


## D61: remaining next-generation open-item adjudications executed (2026-12-18, user-adjudicated one by one)

Six remaining open items were walked one by one after the D60 panel review and applied:

1. **R1 branch/repository topology (A):** same repository long-lived branch (working name
   `next`) carries the replacement implementation; keep repository history and governance
   assets (`.agents/`, `scripts/agents/`, gates, memory, plans), remove old product tree
   on the new branch, add Rust workspace and dual license; old CMake line enters
   maintenance-only (security/blocking fixes, no new features); v0.1.0 cutover switches
   default branch, archives/tags old line with manual migration guide; no compatibility
   layer.
2. **R2 managed tool store (A):** narrow scope only `pixi` and optionally `uv`; compilers/
   build tools/package managers/container engines/plugin binaries excluded; built-in
   catalog shipped with PolyOrch pins name+exact version+platform -> official upstream URL
   + SHA-256 (future attestation optional); explicit `polyorch tool install <name>@<version>`
   only, no online `latest`, mirror/proxy base URL allowed only matching digest; platform
   cache path (e.g. `~/.cache/polyorch/tools/<name>/<version>/<platform>/`), temp download
   -> digest verify -> atomic extract/move under file lock, `tool list|verify|remove`, no
   background update; explicit install only outside `--frozen`, build commands never
   auto-install (including `--locked`); lock records tool name/version/source(managed|host)/
   path/digest (host executable digest too); `--frozen` verifies digest/requires exact
   locked tools present, never installs.
3. **R3 release trust & channels (A):** v1 SHA-256 remains integrity only; Phase 2 enables
   GitHub Immutable Releases and GitHub Artifact Attestations (OIDC/Sigstore, SLSA Build
   L2, `gh attestation verify` online or offline bundle/trusted root) for archives,
   checksum manifest, release metadata; wrapper optional verification/printing command;
   Docker images use buildx provenance/attestations + digest. cosign/minisign/self-managed
   keys only when non-GitHub/offline distribution needs them. Channels: v1 Releases;
   Phase 2a Releases + attestations + optional Docker digest image; Phase 2b one channel at
   a time on demand (Homebrew own tap because core rejects third-party prebuilt binaries,
   Scoop/winget, Pixi/conda-forge, apt/deb, cargo/npm/PyPI wrappers after clear role); each
   channel has documented maintainer/credential ownership, least privilege, clean-tag
   automation, rollback; no broad simultaneous launch.
4. **R4 parallel scheduler (A):** v1 sequential remains N=1 subset; Phase 2 `--jobs N`
   (default 1) bounded deterministic: ready queue topological+lexicographic, global
   monotonic seq; declared output overlap/nesting detection serializes conflict nodes with
   diagnostics, tasks may set `exclusive = true`; default fail-fast cancels running tasks/
   kills process trees, `--keep-going` continues independent nodes and skips dependents
   with stable diagnostics; Ctrl-C same cancellation path; adapters declaring
   `supports_job_hint` receive `max(1, floor(N/active_core_jobs))` hint, others keep
   native defaults documented; per-task stdout/stderr logs/queues, NDJSON events never
   interleaved, human `[taskId]`/`--output=group`, bounded queues/coalescing; tests for all
   cases; event/exit schema unchanged.
5. **R5 diagnostics & schema evolution (A):** immutable ASCII codes
   `POLYORCH_<AREA>_<SLUG>`, fixed AREA set (CONFIG/LOCK/FROZEN/TOOL/PLATFORM/ADAPTER/
   PROVIDER/TASK/PROVENANCE/RELEASE/USAGE/INTERNAL), never renamed/reused; deprecated codes
   kept with replacement; single registry `schemas/diagnostics.json` with
   code/severity/area/summary/explanation/replacement; generated docs/object; CI gate all
   emitted codes registered and every code tested/explained; diagnostic object fields with
   mutable message and stable code; secrets never emitted. Tool version SemVer 2.0; four
   independent integer schema versions (toml `schema`, lock `schemaVersion`, query/event/
   diagnostic `schemaVersion` in every document/event, exported via `polyorch schema
   --json`); same-major additive-only evolution (new optional fields/events/codes/enum
   values; consumers ignore unknown; no removal/rename/type/semantic/required tightening),
   breaking changes need major/version bump + migration notes; event protocol optional
   dual-emit via `--event-schema-version`/capability for at least one release cycle;
   config/lock schema bumps require explicit `polyorch migrate`, no silent edits.
6. **R6 Phase 2 priority & Phase 3 triggers (A):** Phase 2 waves: 2a protocol freeze +
   contract tests, vcpkg/Conan providers, Docker/Podman execution, managed tool store,
   parallel `--jobs`, attestations + first demand-backed channel; 2b adapters by real
   fixture order Python(PEP 517/uv) -> Node/pnpm -> dotnet/NuGet -> Gradle/Android ->
   Flutter/Dart -> SwiftPM/xcodebuild -> Colcon/ROS 2 (LuaRocks only real rockspec, xrepo
   only real demand); 2c platforms Linux arm64 -> macOS -> Windows only with CI runner
   verification, unsupported explicit SKIP exit 3. Phase 3 each requires measured trigger
   + new ruling: cache (≥2 runs repeating unchanged inputs with stable declarations),
   affected analysis (large graph + evidenced unrelated PR tasks), remote execution
   (local parallelism/cache stable, hermetic tasks, capacity saturation), WASM plugins
   (real third-party JSON-RPC adapters/providers + isolation/distribution pain), offline
   mirrors/SBOM/provenance expansion (real enterprise/compliance/mirror need; SBOM may
   start as provenance attachment), Starlark/Pkl/CUE (≥2 repos duplicating same
   non-expressible macro and script/plugin insufficient), Bazel/Buck2 evaluation only on
   measured graph/scheduler bottleneck; benchmark harness for synthetic 100/1,000/10,000
   targets measuring graph/plan time/memory before setting any performance SLO; no
   daemon/cache/remote before evidence.

Write-back: updated ARCHITECTURE.md, DESIGN.md, PLAN.md, WHITEPAPER.md (D61 section
13.3, appendix row, fast reference, phase text), `.agents/memorys/status.md`, and
evidence notes in DESIGN §11. Evidence: `bash scripts/check.sh --strict` after write-back.


## D62: next-generation second-round adjudications (2026-12-21, user-adjudicated one by one)

After another-AI consolidation was reviewed against D56-D61, six open items were walked
one by one and applied (S1 was revised during the walk after user objection to external
interpreters; the final ruling is embedded QuickJS):

1. **S1 script stack and atomic task operations (final ruling: embedded QuickJS JS):**
   scripts no longer use an environment-provided external interpreter (supersedes the
   Python 3 external-interpreter parts of D58). PolyOrch embeds a pinned, statically
   linked QuickJS engine (vendored C/FFI; build-time C compiler only, end-user release
   binary self-contained) as the single v1 script stack; Boa is rejected (official
   experimental, incomplete ES coverage, no Node APIs). Script tasks use JS/ES modules
   (`runtime = "js"`) executed by a same-binary isolated runner subprocess with captured
   stdout/stderr/exit, cancellation/process-tree cleanup, and time/instruction/memory
   limits; no external Python/Node/Lua core script runtime; Starlark stays config-macro
   backlog only. Built-in atomic tasks are `copy` plus new filesystem `link`
   (symlink/hardlink, workspace-confined, explicit platform/device diagnostics); packaging
   formats and compiler/linker operations are NOT built in (native adapters/`exec`
   command arrays or user JS scripts via separate graph tasks). One Rust operation
   registry is the single implementation exposed as TOML tasks, leaf CLI commands
   (`polyorch fs copy`, `polyorch fs link`), and generated JS host bindings
   (`polyorch.fs.*` + `.d.ts`) — no duplicated PolyOrch-maintained script libraries; JS
   host API in v1 is workspace-confined fs/task context only, with no arbitrary shell/
   child-process host binding; native tools run as separate graph tasks. Scripts record
   engine version/PolyOrch version, script path/digest, env snapshot, inputs/outputs and
   secret names only in provenance; `--frozen` works without downloading a script
   interpreter.
2. **S2 Bundle/CAS/cache scope (A):** no CAS, Bundle export/import, task-result cache,
   CacheBackend, or BundleStore in v1; they are Phase 3 candidates with measured triggers
   and a new ruling (existing R6 trigger discipline). v1 keeps explicit inputs/outputs
   and artifact provenance digests only; `polyorch.lock` still never stores build-output
   content digests. Any future Bundle format needs separate schema/trust/signature/
   platform-prerequisite/licensing/GC design and must not bypass R3 supply-chain trust or
   R2 tool boundaries; `pixi`/`uv` narrow managed store and native caches cover v1.
3. **S3 TUI/Web/IDE/MCP clients (A):** v1 delivers only CLI + single-JSON queries +
   NDJSON events + diagnostics/exit codes; no TUI/Web/IDE crate in v1. TUI is a Phase 2
   thin client after the machine contract is stable (features limited to capabilities
   existing at that time; no parallel/cache/Bundle views before the features exist).
   MCP server adapter is prioritized over a dedicated IDE plugin; IDE integration stays a
   thin adapter over CLI/JSON (optional JSON/SARIF diagnostics later); Web is deferred; a
   future `polyorch serve` must default to loopback/read-only with token/explicit
   authorization for writes. Clients never manage core subprocesses or credentials, and no
   DAP/LSP/full Docker-management UI is built.
4. **S4 platform identifiers and structured prerequisites (A, plus Linux binary
   compatibility model):** keep canonical `os-arch` platform IDs (`linux-x64`,
   `linux-arm64`, `macos-x64`, `macos-arm64`, `windows-x64`, `android-arm64`,
   `ios-arm64` mapping to Rust triples/Pixi subdirs/CMake); do not switch to arch-first
   names or add loongarch64/riscv64 without CI runner evidence (R6 2c: Linux arm64 ->
   macOS -> Windows; unsupported SKIP exit 3). Adopt optional additive structured
   prerequisites (`libc: glibc|musl|static`, `glibc_min`, `libstdcxx_min`,
   `linux_kernel_min`, `distro_constraint` default None, `macos_min_version`,
   `msvc_runtime_min`) on platform/artifact/environment metadata, with Phase 2c/3 probe
   and validation before execution/import; distro names never enter platform IDs.
   Linux binary compatibility details: dynamic glibc artifacts check `(host major,
   minor) >= required` (PEP 600 semantics); C++ checks highest required
   `GLIBCXX_x.y.z`/`CXXABI_*` symbol version instead of GCC version; static/musl artifacts
   carry `libc = static` or musl rules; optional kernel/distro predicates checked via host
   probe/os-release; ELF inspection (`PT_INTERP`, `DT_NEEDED`, `.gnu.version_r`) can derive
   prerequisites, explicit declarations can raise but not lower them; failures are stable
   PLATFORM-domain diagnostics before launch/import. PolyOrch release/artifact CI records
   its measured glibc/libstdc++ baseline and smoke-tests on the old-glibc baseline image;
   do not bundle glibc; artifact ids remain PolyOrch-internal keys while native package
   names (wheel/npm/deb/rpm/OCI) stay owned by native tools. musl/major platform additions
   require later additive schema/CI decisions; distro package names are hints only.
5. **S5 toolchain resolution and managed tools (A):** keep explicit `[env.*]`
   EnvironmentProvider binding and host-first discovery; v1 Pixi (+ explicit `system`
   fallback marked `non-hermetic`); Phase 2 managed store remains narrow (`pixi`, optional
   `uv`, explicit `polyorch tool install <name>@<version>` only, built-in pinned
   URL+SHA-256 catalog, atomic locked cache, verify-only frozen); no `mode =
   auto|managed|system|path`, no implicit adapter-default discovery, no core delegation to
   rustup/mise/proto, no managed compiler/container-engine/plugin catalog, and no
   toolchains in Bundle. External managers may live inside a project environment or a
   future provider implementation, never as hidden core resolution; if a preference
   selector is ever added it must be additive and map to explicit recorded resolution.
6. **S6 dependency-graph authority and config schema (A):** keep explicit typed `needs`
   (`target:`, `task:`, `artifact:`) for cross-target edges and explicit env/deps/exec
   bindings; native manifests remain authoritative only for project-internal
   dependencies/locks (adapter probe/graph may surface native facts); do NOT auto-infer
   cross-target edges from native manifests; reject `[workspace] members`, singular
   `[target.*]`, untyped mixed `deps` lists, target-level `outputs`, and TOML
   condition/variable interpolation in v1. Configuration stays static TOML + deterministic
   matrix/template expansion with unknown-key validation; `why`/`explain` cover
   graph/dependencies/planning/blocking, not `explain_cache_miss` until cache exists
   (S2=A). Future edge-generation helpers or opt-in inference require a new ruling and
   must not become the core graph authority by default.

Write-back: updated next-gen ARCHITECTURE.md, DESIGN.md, PLAN.md, WHITEPAPER.md
(D62 section 13.4, appendix/fast reference/evidence notes), `.agents/memorys/status.md`,
and generated layers. Evidence: `bash scripts/check.sh --strict` after write-back.


## D63: project documentation revised to the D56-D62 architecture baseline (2026-12-21)

Following the D56-D62 rulings, the project-level documentation baseline was revised so
that the working architecture, design, product surface, constraints, descriptions, and
plans all describe the next-generation target instead of the old v1.0/Xmake/CMake-first
narrative:

- `docs/architecture.md` replaced with the D56-D62 target baseline (invariants, system
  overview diagram, static TOML/typed `needs`, embedded QuickJS script stack + single
  operation registry with `copy`/`link`, four orthogonal extension faces, environment/
  platform/Linux binary compatibility model, lock/frozen/provenance, CLI/events/diagnostic
  registry/schema versions, security/trust, phases, superseded whitepaper statements).
- `docs/derived/` rewritten for the working product surface: `adapters.md` (four faces,
  adapter/provider phases), `cli.md` (target commands/config/tasks/locked/frozen),
  `environment.md` (embedded QuickJS, Pixi/host-first narrow managed store, canonical
  platform IDs + structured prerequisites/Linux compatibility, DependencyProvider),
  `outline.md` (goals/non-goals, architecture summary, tracked roadmap summary), and
  `competitive-analysis.md` (sourced conservative comparison; unverified historical claims
  marked TBD); `naming.md` remains valid brand-history record.
- `docs/modules/` rewritten as the target module reference (00-overview crate/workspace
  layout, 01-contract authority/tasks/script/providers/platform/lock contracts,
  02-dependency-workflow release/dev/branch workflow, 03-error-model exit codes/diagnostic
  registry/failure policy, 04-testing-strategy planned test layers, 05-surface-inventory
  planned CLI/config/lock/JS surface, 06-thirdparty-face DependencyProvider/ExecutionProvider
  and JSON-RPC/stdio extension design). Old-line CMake function inventory is historical and
  retained in git history/old line, not a compatibility contract.
- `docs/tutorials.md` rewritten as the target Phase 1 workflow guide (explicitly not
  executable yet); `docs/README.md` doc map/reading paths updated; root `README.md` and
  `README_zh.md` rewritten to target status/architecture/layout/entry points.
- `AGENTS.md` manual knowledge base updated (target overview, structure, lookups,
  conventions, anti-patterns, commands, two-line notes), `.agents/templates/CONSTRAINTS.md`
  and `.agents/rules/common/constraints.md` updated for target scope/constraints/version
  sources (generated `CONSTRAINTS.md` re-synced), `.agents/memorys/status.md` updated
  (target phase/modules/open items/D62 details). Stale `docs/modules/05-surface-inventory.md`
  references in `deprecation-and-migration` skill and `cmake-surface` role updated to
  old-line maintenance note.
- `docs/whitepaper.md` remains the untouched frozen v1.0 record; `docs/reference/` remains
  externally sourced research; D56-D62 detailed next-gen docs remain under
  `docs/plans/next-gen-orchestrator/` and were updated in commit `4d75a92`.

No source code, tests, build manifests, or dependency files changed; this is a
documentation/constraints/status alignment only. Evidence: `bash scripts/check.sh --strict`
(ok=25, skip=0, optional_skip=1 `legacy-gate` due to missing ninja/cxx/cargo on host,
fail=0) and `python3 scripts/agents/agents-cli.py check` after sync.


## D64: third-round expert-panel review and 13 adjudications (2026-12-21, user-adjudicated one by one)

A five-role parallel expert panel (contract correctness, runtime/scheduler/Linux
compatibility, extension faces/supply chain, community practice/long-term, security/DX/
feasibility) reviewed the D56-D62 baseline across 48 dimensions with live web research on
2026-12-21 (search-returned page excerpts; role 4 read quickjs-ng SECURITY.md full file;
role 3 checked Bellard license page) and merged findings into 13 adjudications, all ruled A:

1. **Lockfile portability/identity (A):** committed lock is portable per-platform
   resolution only (schemaVersion, informational generatedBy excluded from identity,
   explicit input digests, per-platform target graph/adapter contract/provider lock/
   logical tool/env snapshot incl. concrete QuickJS version+snapshot/artifact plan); host
   paths/executable digests in local state/provenance; manifest inputs/comparison fields
   explicit; host A lock validates on host B; patch upgrades no churn.
2. **Frozen/hermetic/probe purity (A):** three honest tiers (locked resolution / PolyOrch
   no network-download-install-lock/env writes / sandboxed hermetic later); plan/dry-run
   read-only probes only, configure explicit; native offline flag mappings (Cargo/Pixi/
   CMake; never Pixi --frozen as freshness substitute); --frozen allows task outputs/logs/
   provenance; system only if explicitly locked, never silent substitution; host never
   claims hermetic.
3. **Artifact handoff/provider composition (A):** one canonical artifact ref grammar
   `artifact:<target>/<artifact-id>` and fixed verb set/default build; producer locator +
   explicit consumer binding; typed provider contribution protocol (env deltas/toolchain
   file/prefix/lock identity) with conflict diagnostics; built-in copy/link host-side,
   containers see mounted workspace.
4. **Config schema v1 completion (A):** closed schema: no free-form metadata (typed
   non-build fields only); single provider per binding, multiple named bindings; named
   `[platform_sets.<id>]` (no matrix/template/conditions); add requires_host/timeout/
   exclusive/limits/group/native/process fields + adapter-validated native selectors;
   all examples validate.
5. **v1 adapter/provider contracts (A):** normative capability cards/trait semantics
   (readonly vs configure probe, cancel/events/limits/secrets, contributions, bounded
   jobs/output declarations); CMake out-of-tree enforcement/source-tree binaryDir reject/
   File API lifecycle/native selectors/artifact locators/pack staging; Cargo package/
   profile/features native selectors/`--locked`/`--offline` mapping/stable JSON messages/
   test outcome; process manifest reuses task schema; Pixi typed manifest/lockfile/
   environment binding/mode mapping.
6. **QuickJS source/pin/security/notices (A):** pin official Bellard QuickJS 2026-06-04
   snapshot (digest/LICENSE/patches); disable bytecode and std/os; own update/CVE/fuzz+
   ASan/UBSan policy; third-party notices shipped/checked; runner is resource/fault
   isolation not security sandbox; quickjs-ng only explicit future re-vendor ruling.
7. **JS host API/runtime contract (A):** minimal complete `polyorch.fs` (copy/link shared
   registry + readFile/writeFile only declared outputs/mkdir/readDir/stat/remove/rename)
   on core fd-relative layer; read-only task context; logs/error mapping; workspace-only
   relative ES modules; deterministic UTC/locale/clock/PRNG; default limits 60 s/256 MiB/
   1 MiB stack/interrupt ticks/16 MiB buffer overridable via timeout/limits; generated
   `.d.ts`; sync host API; no shell/network/std/os/bytecode.
8. **Filesystem safety/archives (A):** fd-relative confinement (openat2 RESOLVE_BENEATH/
   NO_SYMLINKS/NO_MAGICLINKS + dirfd fallback), reject special/multi-link files, symlink/
   glob/metadata rules, no directory merge, atomic replace only file/symlink/empty dir
   (non-empty fails), secure allowlist archive extraction (regular files/dirs only) into
   private 0700 temp + atomic move, cache perms/reverify/stale-lock rules.
9. **Scheduler/execution lifecycle (A):** deterministic plan + per-task event order only
   (parallel cross-task order not fixed); persistent token pool + GNU Make FIFO jobserver
   + bounded-adapter capability else exclusive (no floor snapshot); output/resource
   conflict serialization/unknown outputs exclusive/exclusive adapters+tasks; timeout/
   cancel TERM grace/KILL + process group/subreaper/optional cgroup; fixed 0-3 exit/status
   matrix incl partial SKIP/platform boundaries; workspace single-writer lock fail exit2;
   private run dirs 0700/logs 0600; bounded stdout backpressure coalesces only taskLog,
   lifecycle/diagnostic never dropped.
10. **Provenance/artifacts/secrets/release guard (A):** dedicated provenance/artifact
    schema+version core-written private run dir; canonical tree SHA-256 (sorted paths/
    type/exec bit/content/symlink target, no timestamps/owner; reject special/multi-link);
    core recomputes adapter/plugin metadata; secrets precedence + missing pass_env fails +
    best-effort streaming literal redaction with documented encoded/binary/artifact limits;
    release guard exact git porcelain-v2 clean start/end + tracked config/lock/scripts +
    no dev overrides + lock match; no git dev/unverified; local provenance unsigned.
11. **CLI/machine/schema/diagnostics (A):** four contracts/version fields and seven schema
    files; unified selector grammar + complete commands/flags incl clean/env install/fs/
    init/doctor/dependents/verbose; query single JSON always incl failure; execution NDJSON
    always ending runFinished incl pre-run failure; fixed event payload/status enums;
    diagnostic object/registry aligned with help/remediation; strict config unknown keys
    vs additive machine tolerance/unknown-ignore matrix; schema --json export all.
12. **External plugins/JSON-RPC protocol (A):** `[plugins.<id>]` kind/command array/clean
    env/pass_env/secrets allowlist, no shell/PATH/download; lock/provenance logical identity
    + local executable digest verification; trust equal project code (no host sandbox);
    core revalidates metadata/recomputes digests/owns authoritative events/diagnostics/
    exit; normative four-face methods (adapter/env/dep/exec), $/event notifications with
    requestId, $/cancelRequest still-responds/race rules, initialize/initialized/shutdown/
    exit version/capability negotiation, fixed app error-code table + error.data mapping,
    16 MiB line/timeout/backpressure/crash/EOF limits, no batch/reverse requests; four-face
    fake external plugins + negative fixtures required before freeze/exposure.
13. **Phase sequencing/scope/measurement/governance (A):** Phase 0 split 0a decisions/basis
    -> 0b schema/protocol freeze gate; Phase 1 split 1a core vertical slice -> 1b release/
    adoption (init/doctor/log controls/dependents query/cache-key descriptor/fresh-CI
    pinned setup-pixi docs/unconditional old-glibc pinned-image smoke/benchmark baseline
    protocol/docs cleanup); Phase 2 split 2a-1 protocol/fixtures -> 2a-2 providers/store/
    parallel/attestations/SARIF+JUnit exporters + conda, MCP after contract stability then
    TUI then IDE, Web deferred; Phase 3 opt-in exported metrics formulas (no silent
    telemetry) + thresholds/implementation new ruling; CONTRIBUTING/SECURITY/DCO/license
    transition/credential backup.

Write-back: updated PLAN/DESIGN/ARCHITECTURE/WHITEPAPER next-gen docs, root
`docs/architecture.md`, `docs/derived/*`, `docs/modules/*`, `docs/tutorials.md`, root
README/README_zh/AGENTS, constraints template + rules, status, naming/competitive notes,
and generated layers. Evidence: governance gates after write-back (`bash scripts/check.sh
--strict`) and agents-cli check.


## D65: contributor bootstrap and onboarding contract (2026-12-21, user-directed)

The user directed a single foolproof repository bootstrap for the next-generation line
(A+), modeled on vcpkg's thin bootstrap contract and refined through community/long-term
review. End users of released `polyorch` binaries still need no Rust, C compiler,
Python/Node/Lua, or repository bootstrap; `polyorch init` remains the project-template
command and `polyorch doctor` the project-prerequisite checker, never repository setup.
The old-line `bootstrap.sh` is governance/pixi only and is not carried as product
bootstrap; the new-line root `bootstrap.sh` is the sole contributor entry for v1 Linux
x64 (no `.bat`/`.ps1` until Windows CI in Phase 2c).

1. **Single entry and help:** `./bootstrap.sh` performs OS/arch check, compiler
   probe/install, rustup/toolchain setup, `cargo build --locked`, and prints the binary
   path/next steps; `-h`/`--help` is side-effect-free: help requires no network/tool
   checks, exits 0; unknown args exit 2; exit 1 for prerequisite or build failure.
   Flags: `--mirror cn`, `--release`, `--install-compiler`, `--no-install-compiler`,
   `-h`/`--help`; help documents side effects, env vars, and exit codes in English (C4).
2. **A+ system compiler path:** honor `CC` then `cc`/`gcc`/`clang` and verify with a
   compile+link probe, not only `command -v`; existing virtual environments
   (Dev Container/Nix/Pixi/...) are used directly and never trigger installation.
   Missing compiler: show the exact OS package-manager command (Debian/Ubuntu
   build-essential, Fedora/RHEL gcc, Arch gcc, Alpine build-base, SUSE gcc), prompt
   `[Y/n]` default yes interactively, run via root/sudo and re-probe; non-interactive
   default never mutates the system and prints the command/exit 1; explicit
   `--install-compiler` allows unattended install; `--no-install-compiler` forbids all
   system package writes. Only install the missing compiler package: no system upgrade,
   no shell rc/PATH/Cargo-config writes, no overwrite of existing compiler, no `curl|sh`
   compiler download. Optional Dev Container docs are the zero-host-change route;
   built-in Zig/Pixi/Nix/default compiler downloaders are rejected (a Zig private
   compiler only as a future explicit option + new ruling).
3. **Rust/dependency bootstrap:** commit `rust-toolchain.toml` (exact stable pin,
   `rustfmt`/`clippy`, `minimal` profile; concrete version chosen in Phase 0a),
   `Cargo.lock`, and workspace `rust-version` MSRV with CI MSRV job. `bootstrap.sh`
   downloads a pinned `rustup-init` version + SHA-256 (from `RUSTUP_UPDATE_ROOT`,
   official or mirror), verifies it, runs `-y --no-modify-path --profile minimal
   --default-toolchain none`, then installs the toolchain from `rust-toolchain.toml`; no
   shell rc edits; idempotent reruns skip installed pieces; product build needs no
   npm/pip/Pixi/Python. `cargo build --locked` default (debug; `--release` optional).
4. **Mirror/egress policy:** default uses official sources; `--mirror cn` is explicit
   only, applies to this invocation (rustup TUNA `RUSTUP_DIST_SERVER`/`RUSTUP_UPDATE_ROOT`
   plus crates RsProxy sparse via temporary Cargo config), never overwrites user
   `~/.cargo/config.toml` or writes shell configs; OS package mirrors remain system-owned;
   no auto geo-detection/default mirror; rustup auto-install is rustup's standard
   behavior, not PolyOrch runtime behavior; repo bootstrap is dev tooling and does not
   change `--frozen`/no-implicit-download runtime guarantees (D62/S5).
5. **Evidence (checked 2026-12-21):** vcpkg current `scripts/bootstrap.sh` (prerequisite
   checks/per-distro hints, pinned tool + SHA-512, no compiler install) and Microsoft
   Learn bootstrap docs; uv CONTRIBUTING (Rust + C compiler, distro commands);
   rust-lang/cc-rs docs (does not ship compiler); Rust Book/rustup book
   (`rust-toolchain.toml`, track `Cargo.lock`, `RUSTUP_DIST_SERVER`/`RUSTUP_UPDATE_ROOT`);
   TUNA/RsProxy mirror docs; VS Code Dev Containers docs, Nix `nix develop`/NixOS Wiki
   Rust, Pixi Rust/compiler docs, Zig C-compiler docs; versioned rustup-init archive URL
   checked on official + TUNA. Full URLs/caliber in DESIGN §11 and WHITEPAPER §13.6.

Write-back: updated DESIGN/PLAN/WHITEPAPER/ARCHITECTURE and root architecture baseline,
`docs/derived/*`, `docs/modules/*`, `docs/tutorials.md`, README/README_zh/AGENTS,
constraints template + rules, status, and generated layers. Evidence: governance gates
after write-back (`bash scripts/check.sh --strict`) and agents-cli check.

## D66: AgentsKit governance refactor plan and nine adjudications (2026-12-21, user-adjudicated one by one)

After adding `tools/AgentsKit` as a submodule (pinned `833fc3b`), the user asked for a
full analysis and a plan to refactor PolyOrch's agent governance with AgentsKit. A
read-only survey found the current PolyOrch surface: 38 skills, 84 rule Markdown files,
6 roles, 3 teams, 26 `scripts/check.sh` legs, legacy `.agents/agents/targets.json`
schema 0, legacy schema 1 `.agents/mcp.json`, and custom `scripts/agents/` generators.
AgentsKit v0.1.0 provides schema 3 targets, schema 2 MCP selection/rendering, OpenCode
role-card rendering, baseline skills/rules/memory/drift gates and conflict-safe pack
installation, but not root `AGENTS.md` marker rendering, `check --staged`/`--worktrees`,
or `upgrade`; its license is `UNLICENSED`/pending owner confirmation. A read-only
`agents-kit check --json` reported 756 errors / 1 warning, of which 736 came from the
ignored `.agents/.pixi` and `.agents/.lsp-prefix` trees and 7 from `book-to-skill`
placeholder links.

Nine items were presented one at a time and all ruled A:

1. **Boundary:** AgentsKit owns the generic engine (schema 3 targets, schema 2 MCP,
   MCP/OpenCode generated layers, baseline gates); keep a thin PolyOrch extension in
   `scripts/agents/` for `AGENTS.md`/`SKILL.md`/`CONSTRAINTS.md`, memory digest, context
   budget, numbering, quotas, inventory, rule-ref, doc/staged gates, and MCP
   provisioning/probing.
2. **Canonical config:** hand-migrate to `.agents/targets.json` schema 3 and
   `.agents/mcp.json` schema 2; delete `.agents/agents/targets.json`; remove obsolete
   `opencode_extra_mcp`/custom target fields; keep `websearch` as a disabled custom
   remote server entry; preserve non-MCP `.opencode/opencode.json` keys.
3. **MCP runtime:** keep PolyOrch `mcp_cli.py setup`/`mcp-launch.sh`/`mcp-serve.mjs`/
   `mcp_probe.py`/`mcp-servers.json`; use schema 2 explicit `bash` command overrides;
   do not run `agents-kit init`; evaluate AgentsKit's generic launcher later.
4. **Roles/teams:** keep the 6 PolyOrch roles and 3 teams; add AgentsKit YAML
   frontmatter to teams; let AgentsKit render and track `.opencode/agents/`; retain
   project-specific `agent-lint.py` checks.
5. **Skills/rules:** keep existing 38 skills and 84 rules authoritative; do no bulk
   `packs install` in this refactor; future kit-only additions need a separate ruling
   and NOTICE/license review.
6. **Entrypoint/hooks:** keep `scripts/agents/agents-cli.py` as a thin orchestrator
   (AgentsKit sync/check followed by PolyOrch hub/strong checks); retain
   pre-commit staged-snapshot semantics while invoking AgentsKit from the real checkout;
   retire `mcp-links.py` after parity.
7. **False positives:** fix AgentsKit upstream `RulesGate` to skip hidden/vendor/
   nested-repo directories with tests, fix the 7 `book-to-skill` placeholder links, and
   bump the submodule pin.
8. **License boundary:** use AgentsKit only as an internal submodule tool; copy no
   `packs/`/`templates/` content into PolyOrch; record license confirmation as an open
   item before public distribution or future pack copies.
9. **Plan record:** create tracked `docs/plans/agentskit-governance-refactor/PLAN.md`,
   record D66, update `docs/README.md`, `status.md`, and generated layers.

Implementation completed 2026-12-21 in commits `f28fc50..47d1841` plus the final
RulesGate `tmp`-scratch fix (upstream submodule commits `a27213d`, `8002e14`):
schema 3/2 config, team frontmatter plus tracked `.opencode/agents/`, thin
`agents-cli.py` orchestration, retired `mcp-links.py`, and fixed `book-to-skill`
placeholder links. Evidence: `agents-kit check --json` 0 errors / 0 warnings;
`scripts/agents/test_agents.py` 20/20; `bash scripts/check.sh --strict` ok=25 skip=0
optional_skip=1 fail=0. Open items: AgentsKit license confirmation before public
redistribution or pack copies; push the local upstream AgentsKit fix commits and keep
the submodule pin synced; future opt-in AgentsKit packs; later evaluation of AgentsKit
MCP launcher/catalog and codegraph `1.6.7`. Write-back: new plan, D66, `docs/README.md`,
`status.md`, generated decision index and memory digest.

## D67: Phase 0a foundation landed on branch `next` (2026-12-21)

Branch `next` was cut from `feat/agent-governance-port` and the old CMake product tree was
removed from it (old line remains maintenance-only for the ruled 90-day post-v0.1.0 window,
LR2). Phase 0a tasks T0A-1..T0A-7 were implemented and verified: Rust workspace skeleton
with pinned toolchain 1.100.1/MSRV 1.85 and dual licenses; D65 `bootstrap.sh` with pinned
rustup-init 1.29.4 SHA-256, mirror/update policy and clean-rootfs smoke; vendored QuickJS
`2026-06-04` with no bytecode/libc/std/os, ASan/UBSan fuzz lane, CVE-2025-46687 floor seed,
notices and simulated CVE re-vendor drill; DESIGN §12 contract closure plus seven draft
schema/registry files and 46 valid/invalid fixtures; docs contradiction/phase cleanup
(TUI 2b, IDE 2c, Xrepo 2b on-demand, conda 2a-2); CI lanes/validators/pins/benchmark
scaffold. Evidence: `bash scripts/check.sh --strict`, `bash scripts/ci/run-lane.sh
{fast,msrv,integration,security,system,perf}`, `scripts/ci/test-bootstrap.sh`,
`scripts/ci/check-quickjs.py`, `scripts/ci/run-quickjs-security.sh`,
`scripts/ci/quickjs-cve-drill.sh`, `scripts/ci/validate-schemas.py`, and
`scripts/ci/check-doc-examples.py`. On 2026-12-21 the user ruled T0A-8: do not push
AgentsKit local commits `a27213d`/`8002e14` (commit locally only; carry policy approved)
and internal use license is sufficient, while public distribution/archiving/exposure and
pack/template copies remain blocked pending separate public license confirmation
(recorded in `docs/governance/agentskit-status.json`; `scripts/ci/check-agentskit-boundary.py`
checks the boundary and `--release-gate` remains blocked).


## D68: G0b schema and contract freeze (2026-12-22)

Phase 0b (T0B-1..T0B-4) completed and G0b passed on branch `next` at commit `956ee32`.
Frozen surface: six JSON schemas (`polyorch`, `polyorch-lock`, `query`, `events`,
`diagnostics`, `provenance`) plus `diagnostics.json` registry (98 codes with unique
remediation help and sample objects), contract version/CLI tables golden, diagnostics
generated docs, pre-freeze four-face JSON-RPC fixture skeleton (final external protocol
freeze remains G2a1), minimal vertical workspace fixture plus negative config corpus,
and benchmark protocol schema/harness placeholder (baseline in T1B-3). Evidence:
`bash scripts/check.sh --strict` (38 legs), `scripts/ci/check-schema-golden.py`,
`scripts/ci/check-diagnostics.py`, `scripts/ci/check-protocol-fixtures.py`,
`scripts/ci/validate-workspace-fixtures.py`, `tests/golden/schema-freeze.json`. Open
items: final protocol freeze G2a1, dependency license manifest T1B-1; subsequent frozen
contract changes follow additive/version rules or a new ruling.


## D69: G1a vertical slice passed (2026-12-22)

Phase 1a T1A-1..T1A-11 passed G1a at commit `85279d6`: Rust config/graph/planner,
portable lock + locked/frozen provider checks, fd-relative fs/archive/redaction/digest,
provenance/release guard, QuickJS host API/runner, CMake/Cargo/process adapters,
Pixi/system providers, scheduler lifecycle/backpressure, CLI query/NDJSON/exit matrix,
and the vertical workspace fixture are implemented and tested (`cargo test --workspace
--locked` 24 test binaries; `check.sh --strict` 38 legs; integration lane PASS).
Round-1 (13) and round-2 (5) fresh-context review blockers were remediated; evidence in
`docs/governance/g1a-evidence.md`. Remaining: Phase 1b release/adoption (T1B-1..T1B-4),
Phase 2 gates, Phase 3 ruled triggers.


## D70: Phase 1b implementation landed; G1b blocked on release conditions (2026-12-22)

T1B-1..T1B-4 implementation landed on `next`: `.polyorch-version`/semver CLI enforcement,
release archive builder + metadata/checksum/version/tag/clean-tree checks, dependency
license manifest + notices, `tools/polyorch` wrapper (pre-download mode/dev-override/
manifest/version parsing, private cache, flock, secure archive extraction, checksum,
offline/reverify, signal cleanup), pinned old-glibc baseline + smoke, minimal smoke image
without compilers/interpreters, benchmark harness + checked-in 100/1k/10k cold/warm
baseline with SHA256SUMS, final `init`/`doctor`/`dependents` contract tests, CONTRIBUTING/
SECURITY/onboarding/migration/license-transition docs, DCO cutoff checker, and clean
environment/rootfs package-manager matrix. Local evidence: cargo tests 27 binaries,
fmt/clippy clean, `check.sh --strict` 38 legs, all six lanes PASS, baseline valid.
G1b is **not** marked passed: public release remains blocked by unconfirmed AgentsKit
public-distribution license (`check-agentskit-boundary.py --release-gate`) and pending
external second-custodian credential backup/recovery drill
(`check-release-credentials.py --release-gate`); no push performed.


## D71: User adjudications — AgentsKit MIT, solo-maintainer credential waiver (2026-12-22)

User-adjudicated one by one (2026-12-22):
- **Adjudication 1 (A)**: AgentsKit is written by the same author and licensed MIT;
  public distribution and archiving are allowed. `docs/governance/agentskit-status.json`
  records `license_status: confirmed`, `license` MIT, `public_distribution_allowed`/
  `archiving_allowed: true`; opt-in pack/template copies remain blocked pending a
  separate ruling. `check-agentskit-boundary.py --release-gate` passes.
- **Adjudication 2 (waiver)**: the release credential second-custodian and
  access-recovery drill requirement is removed for the solo-maintainer release model.
  `docs/governance/release-credentials.json` records the owner-managed backup policy and
  `secondCustodianRequired: false`; `check-release-credentials.py --release-gate` now
  checks record presence/no-secret only and passes. PLAN T1B-1/T1B-4/LR5/G1b references
  updated to the solo-maintainer policy note; no fabricated second custodian or drill.


## D72: G1b passed locally; Phase 2a-1 next (2026-12-22)

Phase 1b T1B-1..T1B-4 passed G1b at candidate commit `0c60271` after fresh-context review
round 1 (4 Blocking) and re-review remediation: release archive/wrapper/checksum/notices/
dependency-license inventory, old-glibc baseline/smoke, minimal smoke rootfs, benchmark
100/1k/10k baseline, onboarding/DCO/doctor/dependents/migration docs, release gates
(AgentsKit MIT confirmed and solo-maintainer credential waiver D71). Evidence:
`docs/governance/g1b-evidence.md`, `g1b-review.md`; `check.sh --strict` 38 legs, 26 test
binaries, all six local lanes PASS. User adjudication 3 (A): close G1b then start Phase
2a-1. No remote push or public v0.1.0 release was performed; GitHub-hosted CI is not
claimed green (AgentsKit pin remains local-only carry).


## D73: G2a1 passed locally; Phase 2a-2 next (2026-12-22)

Phase 2a-1 T2A1-1 passed G2a1 at candidate commit `fb6dca4` after fresh-context review
round 1 (8 Blocking: plan schema plugins property, bounded line/event queues, stderr
capture, request-path process-tree kill, shutdown validation, scalar error-data
redaction, event/artifact allowlist + digest recompute, core negative coverage) and
rounds 2-4 remediation (`2a0f27f`, `4564714`, `fb6dca4`). Protocol 1.0 is frozen with
23 fixture cases and core/CLI tests for `[plugins.<id>]` config/trust/clean-env/secrets,
lock logical identity + local-state executable digest verification under locked/frozen,
release-guard executable tracking, plan/`--dry-run` code-execution boundary, bounded
stdio/events/stderr, shutdown error handling, core-owned event allowlists and artifact
locator digest recomputation. Evidence: `docs/governance/g2a1-evidence.md`,
`g2a1-review.md`; `check.sh --strict` 38 legs, 27 test binaries, six local lanes PASS.
No remote push or public release performed; GitHub-hosted CI is not claimed green.


## D74: G2a2 passed locally; Phase 2b next (2026-12-22)

Phase 2a-2 T2A2-1..T2A2-9 passed G2a2 at candidate commit `8b26f1a` after fresh-context
review round 1 found six Blocking findings (parallel fail-fast dropped completed sibling
results; fail-fast did not cancel running siblings; TokenPool/FIFO jobserver dead code;
dependency Prefix/ToolchainFile contributions discarded; managed-store auto-selection
docs overclaim; MCP doctor spawned version probes) all remediated in `8b26f1a` and round 2
confirmed no open Blocking. Evidence: `docs/governance/g2a2-evidence.md`,
`g2a2-review.md`, `attestation-verification.md`; 37 test binaries, `check.sh --strict` 38
legs, six local lanes PASS, schemas 6/83/7, diagnostics 119 codes, protocol 23 cases,
attestation/wrapper self-tests PASS. No remote push/public release/GitHub-hosted CI claim;
attestation verification tests use a fake `gh` boundary; real remote attestation and
Docker-inner-jobserver semantics remain non-blocking follow-ups. Next: Phase 2b.


## D75: G2b passed locally with explicit LR7 deferrals (2026-12-22)

Phase 2b T2B-1..7 language adapters (python/pnpm/dotnet/gradle/flutter/swiftpm/colcon)
and T2B-9 read-only line-oriented TUI passed G2b at candidate commit `272ea76`.
T2B-8 LuaRocks/Xrepo and T2B-10 demand-backed release channels have no demand records;
the user explicitly ruled to defer both under LR7, recorded in
`docs/governance/lr7-deferrals.md` (no adapter/channel surface added; no secret values,
secret scan recorded in evidence). Fresh-context review round 1 found three Blocking
native command findings (Colcon `--log-base` ordering, SwiftPM resolver flags after
positional executable, Python locked/frozen uv lock/no-sync enforcement) all remediated
in `272ea76`; round 2 confirmed no open Blocking. Evidence:
`docs/governance/g2b-evidence.md`, `g2b-review.md`, `lr7-deferrals.md`; 42 test binaries,
`check.sh --strict` 38 legs, six local lanes PASS, schemas 6/85/7, diagnostics 122 codes,
protocol 23 cases. Native language toolchains are absent on the host, so command mappings
are verified by `cargo test --workspace --locked` fixture/contract tests
(`crates/polyorch-adapters/tests/language_adapters.rs`, `crates/polyorch-cli/tests/t2b_adapters.rs`)
through the fake-native-tool boundary plus primary CLI docs/source; no remote push/public
release/GitHub-hosted CI claim. Next:
Phase 2c platforms/IDE per ruling.

## D76: Phase 2c local prerequisite/ELF foundation and IDE adapter; platform runners deferred (2026-12-22)

Under the user ruling to defer named platform CI runner parts pending owner/cost, the
local Phase 2c scope was implemented: optional target/task `prerequisites` schema/validation
(closed platformPrereqs object), host probe (libc/glibc, libstdc++ GLIBCXX/CXXABI verdef,
kernel, os-release), in-tree ELF64 verneed/verdef/machine checks, pre-execution host
checks with exit 2 prerequisite failure vs exit 3 unsupported host/`requires_host`, doctor
host/target diagnostics, and T2C-4 thin read-only `polyorch ide <query>` CLI/JSON adapter
over stable query envelopes (ordered MCP->TUI->IDE; no duplicate engine/subprocess/
credentials). T2C-1 Linux arm64 runner evidence and T2C-2/T2C-3 macOS/Windows tasks remain
pending/deferred; G2c is not claimed passed. Local evidence:
`docs/governance/t2c-local-evidence.md`, `lr7-deferrals.md`; `t2c_platform.rs`,
`t2c_ide.rs`, core/config tests pass. `inspect_binary` remains an internal foundation API
until T2C-1 completes artifact/import wiring.


## D77: T2C-1 artifact ELF import wiring and T3-0 opt-in metrics basis (2026-12-22)

Under the user ruling to advance the locally verifiable Phase 2c remainder and T3-0
only, produced artifacts are inspected through `PlatformPrereqs::inspect_binary` before
import: ELF-derived `prerequisites` are recorded on `taskArtifact` events and provenance
artifact records, host-incompatible or malformed ELF artifacts fail the run exit 2 with
stable PLATFORM diagnostics and are not exposed. T3-0 adds formula-version-1 opt-in
metrics over archived `events.ndjson` + `provenance.json`
(`tools/metrics/export.py`, `docs/derived/metrics.md`) with no silent telemetry; formula
validation fixtures `tests/fixtures/metrics/` stay covered by
`python3 scripts/ci/validate-workspace-fixtures.py --self-test` (planted
expected/duration/inputsDigest mutations red) and `python3
scripts/ci/validate-workspace-fixtures.py`. Artifact wiring is tested by
`cargo test --locked -p polyorch-cli --test t2c_platform`. T3-1..9 remain pending
measured trigger + new ruling; platform CI runners Linux arm64/macOS/Windows remain
deferred, G2c/G3 pending; no push/public release/remote CI claim.


## D78: Examples/tutorials, self-hosting, and executable TUI adjudications (2026-12-22)

User-adjudicated one by one (2026-12-22):
- **Adjudication 1 (A)**: self-hosting is dual-track: add a repo-root dogfood
  `polyorch.toml` to exercise PolyOrch on its own Rust workspace and a standalone public
  multi-language example workspace with examples, tutorial chapters, and tests; staged
  delivery.
- **Adjudication 2 (B)**: upgrade `polyorch tui` from a read-only query panel to an
  executable thin frontend that reuses the existing CLI execution engine/scheduler; no
  duplicate engine or credential ownership; non-TTY/CI environments disable execution and
  fall back safely. This supersedes the read-only-TUI-only boundary for this workstream;
  contract docs/tests/tutorials must be updated with the implementation.
- **Adjudication 3 (A)**: core five language stacks first: C/C++ (CMake), Rust (Cargo),
  C# (dotnet), Python (uv), and JS/TS (pnpm). Public examples/tutorials for
  Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild, and Colcon/ROS 2 are deferred to a
  later implementation phase; existing adapters/fixtures remain unchanged.

Status: implementation landed on branch `next` (2026-12-22) by executing
`docs/plans/d78-examples-selfhost/PLAN.md` and
`docs/plans/d78-executable-tui/PLAN.md`: repo-root dogfood `polyorch.toml`, tracked
`examples/tutorial/` five-stack workspace with fake-tool contract tests, tutorial/README
updates, and executable line-oriented `polyorch tui` target count/tree/details plus gated
streaming execution over the existing CLI engine (dry-run/CI/TERM/non-TTY gates, 64 KiB
bounded line readers, terminal sanitization, signal forwarding/reaping/fallbacks,
PTY/secret tests). Local verification: `cargo test --workspace --locked` 46 test binaries
pass; `check.sh --strict` 38 legs; all six local lanes PASS; real native language
toolchains remain absent (fake-tool boundary). Addendum (2026-12-22): target-view
adjudication A selected a line-oriented target count/tree/detail snapshot first;
full-screen interactive CMake-style TUI is deferred to a later plan/ruling. Expert-panel
review fixes (dry-run gate, concurrent stderr drain, streaming/sanitization, status
fallback/signals, test/doc hardening) were adopted into
`docs/plans/d78-executable-tui/PLAN.md`. G2c/G3 remain pending; public v0.1.0 release and
remote CI are not claimed.


## D79: Self-host CLI/TUI front door in polyorch.sh (2026-12-23)

User adopted extending the repository `polyorch.sh` front door with thin self-host
commands while preserving its static-first help and exit-code contract:
- top-level `cli [args...]` and `tui [args...]` run from the repository root against the
  repo-root dogfood `polyorch.toml` (or pass `--manifest <path>` for the tutorial/other
  workspaces); `tui` prepends its product subcommand and both `exec` the binary with
  inherited TTY/signals/exit status;
- `./polyorch.sh cli -h`/`--help` and `./polyorch.sh tui -h`/`--help` print static
  wrapper help with exit 0 without binary lookup; global `-h` stays side-effect-free and
  no-args/unknown commands still exit 2;
- binary lookup is `POLYORCH_BIN`, then `target/debug/polyorch`, then
  `target/release/polyorch`; missing binaries fail fast with a `./bootstrap.sh` hint (no
  implicit build/network); `$HOME/.cargo/bin` is added to PATH only for cli/tui so Cargo
  targets resolve in non-login contributor shells;
- repo-root dogfood/tutorial runtime artifacts (`/polyorch.lock`, `/.polyorch/`,
  `/examples/tutorial/polyorch.lock`, `/examples/tutorial/.polyorch/`) are git-ignored.
No product engine, config schema, execution gating, or release wrapper surface changes.


## D80: Full-screen interactive TUI ruling and plan (2026-12-23)

User ruled to stop deferring full-screen interaction and advance now with a real
interactive TUI; discussion-stage adjudication:
- Product surface: `polyorch tui` / `./polyorch.sh tui` defaults to a full-screen
  interactive TUI on an interactive TTY when execution gates pass; non-TTY, CI, TERM
  unavailable/dumb, dry-run, and explicit `--plain` retain the line-oriented snapshot/REPL
  fallback. `polyorch.sh` stays a thin `exec` wrapper; gates remain product-owned.
- Dependency/UI stack: adopt `ratatui 0.29` + `crossterm 0.28` (ratatui 0.29 MSRV 1.74
  satisfies workspace MSRV 1.85; ratatui 0.30 requires Rust 1.88 and is rejected); allow
  the permissive `LLVM-exception` token in the dependency-license allowlist because
  transitive `linux-raw-sys`/`rustix`/`wasi` declare `Apache-2.0 WITH LLVM-exception OR
  Apache-2.0 OR MIT`. Custom ANSI/termios is rejected for long-term maintenance cost.
- Architecture: full-screen TUI is a thin frontend over existing query/CLI engine seams;
  background execution thread + bounded event channel; target/details/events/status panes,
  keyboard navigation/help/scroll/resize, Ctrl-C/x forwarding SIGINT to the child process
  group, terminal restore on normal exit/panic/signals, child-owned secret redaction and
  cleanup, no duplicate scheduler/credentials.
- First-version scope: target list/detail/events/status, keyboard/help/cancel, alternate
  screen/restore; no agent chat, server/client split, mouse UI, markdown/diff editor, Web,
  or IDE/LSP surface.
- Plan tracked at `docs/plans/d80-fullscreen-tui/PLAN.md`; implementation is pending and
  not yet claimed.

Panel hardening addendum (2026-12-23): four-role expert panel review findings were
adjudicated and incorporated into `docs/plans/d80-fullscreen-tui/PLAN.md` before any
implementation: single full-screen signal ownership via `tui_exec` external-signal mode +
async-signal-safe `signal_active_child`; RAII `TerminalSession` with partial-init cleanup
and thread-aware panic hook + debug restore failpoint; pending-cancel latch plus bounded
SIGINT -> SIGTERM -> SIGKILL escalation; byte+line-bounded logs, per-tick drain cap,
writer flush-before-Done and group-kill on write failure; SPDX `WITH`-aware license
allowlist with positive/negative tests; pin `instability 0.3.10` for MSRV 1.85; PTY
`setsid`/`TIOCSCTTY`/screen parser/termios baseline; full-screen secret/malformed/
crash/signal/panic/resize/orphan tests; targets-only first-version scope; stale wrapper
help/README/README_zh/outline/modules/docs/PLAN updates and status/AGENTS budget trimming.
Implementation remains pending.

Second-round re-review (2026-12-23): fresh-context four-role panel found no Blocking
findings after the first hardening pass. Remaining High/Medium findings were applied to
`docs/plans/d80-fullscreen-tui/PLAN.md`: PTY `setsid` replaces `process_group(0)` and
fails fast on controlling-TTY setup; secret canary fixture uses a target needing
`task:secret` because target adapter contexts do not receive secrets; bounded reader
`poll`/stop-flag/child-try_wait drain replaces unbounded scoped joins with documented
`setsid`-escape limit; `ChildGuard`/`abort_active_child` cleanup covers worker/UI panic,
draw errors, SIGHUP, and force deadline; signal guard install/restore ordering and EINTR
policy specified; panic restore-before-chain + worker panic output suppression; pure
helpers tested in-module while PTY tests assert screen tokens; added idle Ctrl-C,
partial-init/describe failure, help close, continuous-output, byte non-UTF-8,
same-group SIGINT-ignoring grandchild, pipe-holding descendant tests; Task 4 adds
architecture/CONTRIBUTING/READMEs/DESIGN/ARCHITECTURE stale-surface review and correct
budget baseline (7992/8000 B, 16369/16384 B); SPDX malformed/legacy cases added;
sanitizer extends format controls. Implementation remains pending.

Test/acceptance completion addendum (2026-12-23): user required the D80 plan to
cover complete automated tests and acceptance. The plan now carries an A1-A13 automated
Test & Acceptance Matrix (unit, PTY, wrapper, static/docs, MSRV/lane gates), deterministic
PTY/no-flaky rules, debug failpoints for UI panic during active run and worker panic,
wrapper PTY coverage, failure-target and continuous-output tests, and a required evidence
document `docs/governance/d80-tui-evidence.md` recording commands/results plus planted-
mutation negative proofs (dispatch/--plain, alt-screen/termios restore, secret redaction,
license grammar, instability/MSRV pin, status/AGENTS budget), with an explicit Definition
of Done and honest known limitations. Implementation remains pending.

Plan index/track-map addendum (2026-12-23): user chose option A to keep historical
plans physical and fix discoverability instead of merging into a mega-plan. Added
`docs/plans/README.md` as the single plan index (master roadmap, completed D78 examples,
completed/superseded D78 line TUI, active D80 full-screen TUI, D79 front door without
PLAN.md, governance history). Marked D78 executable TUI as historical/superseded
interaction by D80; D80 now carries a Related Plans and Supersession section and is the
single active implementation plan; D79 is indexed as its front-door prerequisite. No
plans were deleted or merged and no product code changed.

D80 landed addendum (2026-12-23): user authorized implementing the TUI plan until no
remaining tasks. Executed Tasks 1-4 (15/15 steps) in commits `b341b6f` (dependency
ratatui 0.29/crossterm 0.28.1, instability 0.3.10 MSRV pin, SPDX WITH-aware license
grammar, `--plain`, TerminalSession/PTY shell), `3f135fd` (navigation/help/layout/resize),
`6082d79` (background execution, bounded channel/logs, External signal mode,
CancelState escalation/group sweep, safety/panic tests), and the Task 4 docs/evidence
commit. `polyorch tui` defaults to the full-screen targets UI on TTY+enabled and keeps
`--plain`/non-TTY/CI/TERM/dry-run line fallback; `./polyorch.sh tui` remains a thin exec
wrapper. All A1-A13 automated evidence, six lanes, negative proofs, and known limits
(Linux x64; setsid-escape shortcut; no push/public release/remote CI claim) are recorded
in `docs/governance/d80-tui-evidence.md`. D78/D79/D80 plans are completed and
`docs/plans/README.md` has no active implementation plan.


## D81: TUI usability, mouse, Workspace Outline, and Action Palette (2026-12-23)

User adopted P0+P1 for the TUI usability upgrade, then required the four P2 candidates
to be adjudicated one by one before implementation; all four were ruled into the
initial scope:
- Adjudication 1 (target presentation): **B** -- VS Code CMake-style outline with flat
  top-level Targets/Tasks nodes and expandable `Needs` / `Used by` reference children;
  no forced single-parent dependency tree (multi-dependency/DAG edges preserved as
  reference rows). Rejected pure default tree and toggle-only tree.
- Adjudication 2 (tasks): **D** -- tasks are first-class in the initial implementation
  via unified Workspace Outline sections `Targets (N)` / `Tasks (M)`; target keys
  `b/t/p/r/c`, task run via `r`; task support not deferred and not hidden in a separate
  tab. Rejected targets-only deferral, mixed flat list, separate Tasks tab.
- Adjudication 3 (scrollbars): **B** -- visible 1-column scrollbars when overflowing
  plus thumb drag, track-click jump, wheel and keyboard; `--no-mouse` keeps keyboard and
  position indication. Rejected no-scrollbar and non-interactive indicator.
- Adjudication 4 (action palette): **B** -- lightweight context-aware searchable action
  palette (`Ctrl-P` / `:`), keyboard + mouse, disabled reasons, no arbitrary shell/
  parameters/full command center. Rejected no palette and full command center.

Scope also includes P0/P1: mouse capture with automatic capture-failure fallback and
`--no-mouse`/`--no-color`, keyboard parity, responsive layout, persistent two-row
status+hints footer, visible focus/styles, details/log scroll+wrap+follow without
drift, filter/refresh/elapsed/cancelling/quit feedback, help rewrite, and automated
unit/PTY/negative-proof evidence. Plan:
`docs/plans/d81-tui-usability/PLAN.md`; evidence to be recorded in
`docs/governance/d81-tui-evidence.md` after implementation. Implementation is pending
explicit start approval; no source code changed during adjudication.

D81 landed addendum (2026-12-23): user authorized start of the D81 TUI plan after
three review rounds. Landed Tasks 1-5 in commits `cb2cd90` (flags/color/TerminalSession
mouse lifecycle, fallback, panic cleanup, SIGSTOP suspend), `ed948ac` (unified workspace
model, graph reverse edges, lazy describe, tasks/filter/refresh), `6098a8e` (responsive
layout/focus/styles/no-color/status-hints/help/dirty loop), `f4e76b0` (display-width log
wrap/cache/follow anchor, details scroll, integer scrollbars, mouse/wheel/click hit
tests), and `5e0273b` (InputMode precedence, filter/help integration, Action Palette with
clean confirm/no quit/mouse). Final Task 6 updates docs/wrapper/budgets/evidence and
records B1-B9 plus 55 single-defect negative proofs in
`docs/governance/d81-tui-evidence.md`; `direct unicode-width 0.2` added for display-width
wrapping. All changes are local on `next`; no push/public release/remote CI claim.


## D82: toolchain, environment, and package-manager integration adjudications (2026-12-23, user-adjudicated one by one)

Ten points were walked one by one and ruled (order 1-10); plan and open risks live in
`docs/plans/d82-toolchain-management/PLAN.md`. No implementation has started.

1. **TUI environment/tool visibility (B):** Workspace Outline adds selectable/filterable
   `Environments`, `Dependencies`, and `Execution` nodes (zero-count hidden or `-`);
   target/task Details also show resolved `env`/`exec`/`deps` and read-only doctor tool
   hints; no new tab or TUI mutation. Rejected details-only and dedicated-tab options.
2. **Clean env for native targets (A):** target adapters use the selected env provider's
   clean environment delta like tasks (PATH includes provider environment only); missing
   tools fail rather than silently falling back to host tools; `system` remains the
   explicit host fallback. Rejected prepending host PATH or splitting task/target rules.
3. **Tutorial default environment (A):** `examples/tutorial` defaults to `pixi` with
   committed `pixi.toml` + `pixi.lock`; all six targets share the self-contained env.
4. **Root self-host default environment (A):** root `polyorch.toml` defaults to a pixi
   environment for `target:self`; `bootstrap.sh` remains the D65 contributor entry point
   and contributors are not forced to adopt pixi.
5. **Release distribution (A):** official releases include a pinned `pixi` executable by
   default; no `pixi-unpack` or pre-packed environments by default; fully offline prepared
   environments remain deferred (overrides the prior "never bundled" statement for pixi
   only).
6. **Python/pip boundary (A):** Python adapter stays on `uv` + `uv.lock`; PyPI/pip-style
   packages use pixi `pypi-dependencies`; no `provider = "pip"` and no plain
   `requirements.txt` adapter mode (explicit exec task or migration required).
7. **Tool provisioning/download timing (A):** bundled pixi provisions project tools on
   demand from committed `pixi.toml`/`pixi.lock` into pixi's shared cache and project env;
   do not bundle all tools and do not extend PolyOrch's managed catalog beyond pixi/uv;
   `plan`/`--dry-run`/`--frozen` remain read-only/no-download.
8. **Compiler/toolchain configuration and switching (B):** static `[env.*]` bindings
   select environments; add global `--env <binding-id>` run override
   (build/test/pack/run/clean/TUI/doctor); selected binding drives lock/frozen/provenance
   and TUI display; no per-target compiler/raw-flag fields; pixi/conda activation
   variables (`CC`/`CXX`/`CMAKE_ARGS`/flags) must propagate into the clean target env.
9. **Package-manager selection per ecosystem (B):** keep adapter defaults; add explicit
   typed `package_manager` selection to the Node adapter (`pnpm` default, `npm`, `yarn`)
   with per-manager lock validation/commands/fixtures; Python stays `uv`, Rust `cargo`,
   C# `dotnet/NuGet`, other adapters unchanged; no lockfile auto-detection and no broader
   ecosystem selector now.
10. **Cache/offline/switching semantics (A):** keep existing default/`--locked`/`--frozen`
    tiers: default/`--locked` may materialize/download missing pixi packages on real
    execution, `plan`/`--dry-run` stay read-only, `--frozen` only verifies/uses an already
    prepared environment with no network/install/writes; `polyorch env install` prewarms;
    use pixi's standard shared cache and `.pixi/envs`; no new `--offline` flag and no
    pre-packed environment bundles now; `--env` selects the active binding and TUI/docs
    show it read-only.

No adjudication was skipped. Implementation remained pending explicit user approval until
the 2026-12-23 authorization and landed addendum below; no source code changed during
adjudication.


D82 landed addendum (2026-12-23): user authorized all six implementation tasks; at the
Task 4 real-build gate the user approved A1+A2: add explicit `binutils = "*"` to the root
and tutorial `pixi.toml` (`ar`/CMAKE_AR in clean env) and extend provider activation to
retain only in-prefix activation PATH entries plus `DOTNET_*` and
`CARGO_TARGET_*_LINKER` (host PATH still never inherited). Tasks landed locally on `next`:
Task 1 (`79fdb5b`, review fix `0ccdb7b`) `--env` override, clean target/task env,
pixi/conda activation cache, frozen verify-only scoping, `envBindings` provenance/events;
Task 2 (`f6d0b51`, test follow-up `0a8ff81`) doctor metadata/active markers, bound-env
tool/C/C++ checks, top-level pixi check, list/describe additive fields and query schema;
Task 3 (`5c3990d`, review fix `65b452e`) Node explicit `package_manager` pnpm/npm/yarn,
fixed lock discovery/validation, no auto-detection; Task 4 (`09a8ab3`, `da52c2f`,
`89773d7`) A2 activation rules, pixi-backed root/tutorial manifests+locks, Ninja preset,
uv pytest/src config, root/tutorial/workspace gates, real root self build and tutorial
six-target build/test locally, plus three-part glibc_min and provider libstdc++ artifact
checks; Task 5 (`ab95ff1`) pinned pixi 0.87.0 bundled release staging/download/checksum,
license notices/manifest `bundled` entry, sibling-first resolver, doctor bundled check,
minimal-rootfs/old-glibc smoke and release tests; Task 6 TUI Environments/Dependencies/
Execution nodes, read-only config details/actions, atomic list+graph+doctor refresh,
wrapper `--env`, docs/evidence. Real-build, release-smoke, negative-proof, and review
evidence live in `docs/governance/d82-toolchain-evidence.md`; no push/public release/remote
CI claim.


## D83: Phase 3 trigger assessment (2026-12-23)

User chose assessment option A for the Phase 3 candidate backlog. Read-only assessment
of T3-1..T3-9 against PLAN §7/§12.9 is recorded in
`docs/governance/t3-trigger-assessment.md` using archived root/tutorial metrics exports
and `tools/bench/harness.py --verify-baseline benchmarks/baseline`.

- T3-1..T3-8: no measured trigger met with current local evidence; no candidate code.
- T3-1 formula v1 gap: action key omits verb/command and native adapter targets have
  `inputsDigest=null`; a formula extension is needed before repeat evidence is meaningful.
- T3-9: baseline evidence is valid; numeric threshold ruling pending (and a fresh
  re-baseline at the current commit is advised before fixing thresholds).
- G3 remains pending; no silent telemetry, push, public release, or remote CI claim.


## D84: T3-0 metrics formula v2 (2026-12-23)

User authorized starting the next local steps (formula v2 and T3-9 threshold work).
Formula v2 updates `tools/metrics/export.py`, `docs/derived/metrics.md`,
`tests/fixtures/metrics/`, and `scripts/ci/validate-workspace-fixtures.py`:

- Action key is now `(run.command, taskId, inputsDigest)`; F1 reports `command` and
  sorts by `(command, taskId, inputsDigest)`.
- Cache-repeat metrics F2-F5 (`repeatExecutions`, `repeatedKeyDurationMs`,
  `repeatedKeyWallTimeShare`, `sameInputsRepeatKeys`) count only keys with non-null
  `inputsDigest`; native tasks without declared inputs remain in F1 and total duration
  but cannot look cacheable.
- Fixtures add a repeated no-inputs task, a same-task/digest different-command run
  (`run-c`), and self-test mutations for command-identity and null-input exclusion.
- T3-1 still requires real archived declared-input evidence and a ruling; T3-9 still
  requires a numeric threshold ruling; no candidate code landed.


## D85: T3-9 performance regression threshold ruling (2026-12-23, user-adjudicated one by one)

Adjudication 1/1 walked via the one-at-a-time protocol and ruled A: on a matching
benchmark context (hardware, OS, runner, toolchain, scenario/mode; `commit` and
`polyorchVersion` informational), fail when candidate 5-repeat `medianMs` or
`medianPeakMemoryBytes` is strictly greater than 1.5x baseline; context mismatch prints
an advisory report and exits 0; baseline refreshes on environment/toolchain/harness/
scenario changes. This is the only numeric threshold ruled; daemon/cache/remote
decisions remain untriggered Phase 3 candidates.

Landed in `tools/bench/harness.py` (`--compare-baseline DIR --candidate DIR`,
`REGRESSION_RATIO = 1.5`, compare/context helpers, self-test time/memory/mismatch/
missing negative proofs), `scripts/ci/lanes/perf.manifest`, refreshed
`benchmarks/baseline/` (measured commit `7db1452` from source `0a1a257`), and
`docs/plans/next-gen-orchestrator/BENCHMARK.md`, `scripts/ci/README.md`, PLAN/outline/
status plus evidence `docs/governance/t3-9-evidence.md`. T3-1..8 remain pending measured
trigger + ruling; G3 pending overall; no push/public release/remote CI claim.


## D86: TUI IDE layout adjudications (2026-12-23, user-adjudicated one by one)

Eight points were walked one by one via the adjudication-walkthrough protocol with
decision-lenses (community practice, long-term, recommendation). Plan and design:
`docs/plans/tui-ide-layout/DESIGN.md` + `PLAN.md`; implementation not started pending
explicit approval.

1. **Left sidebar lower pane (A):** Workspace on top, Files below; Details stays in
   context-driven Main (no duplicate).
2. **Details vs file text (A):** single Main reading board, Workspace selection shows
   Details, Files selection shows preview; no tabs.
3. **Logs placement (A):** under Main in the right region only; sidebar full height.
4. **Files scope/safety (A + additions):** lazy FsRoot-confined workspace tree; optional
   Show all toggle (default off; includes hidden/state dirs; symlinks inert/caps kept)
   and optional Edit toggle (default off).
4a. **Editable scope (B):** built-in basic UTF-8 text editor plus full file management
   (new file/folder, rename, confirmed delete); basic undo/redo; no copy/move/paste,
   trash/delete undo, tabs, syntax highlight, or external `$EDITOR`; conflict-checked
   atomic save via FsRoot, unsaved-change guards.
5. **Keymap (A):** contextual keys; no digit pane jumps; Action Palette/footer mirror
   actions; existing Normal keys preserved; Edit mode owns text keys.
6. **Breakpoints/ratios (A):** Ide at w>=100 && body_h>=18; width 30/70 (sidebar clamp
   28..48), sidebar 55/45, right 60/40; fallback hides Files.
6a. **Collapse/expand (B):** Ctrl-B toggles sidebar, Ctrl-J toggles Logs, `+` maximizes
   focused pane, `_` restores normal Ide; toggles only in Ide; in-memory state only; no
   drag resize or persisted layout.

No adjudication skipped. Deferred: copy/move/paste, trash/delete undo, tabs/syntax/
formatter/search-replace, external editor, digit jumps, drag resize/persisted layout.
Plan status and index updated; no source code changed.


## D87: TUI IDE layout panel-response adjudications (2026-12-23, user-adjudicated one by one)

Six follow-up points from the four-role expert panel were walked and ruled; DESIGN/PLAN
updated (7 tasks incl. core FsRoot Task 0); implementation not started pending approval.

1. **Edit master gate (A):** runtime `edit_enabled` default false, action
   `files.toggle_edit` suggested `Ctrl-E`, all write routes gated, status `edit:on/off`.
2. **FsRoot contract (A):** strengthen `FsRoot` with additive strict no-symlink paths,
   bounded file/dir reads, exclusive create, exact `0o777` mode write and no-replace
   rename; save conflict is pre-write byte compare + atomic replace with documented
   concurrent-writer window (no OS CAS claim).
3. **New-file/text fidelity (A):** new files exist only as in-memory drafts until first
   save (exclusive create); existing files preserve LF/CRLF and final newline; edit
   accepts only valid UTF-8 (preview lossy+marker); non-UTF-8 filenames inert; mixed EOL/
   binary/oversized not editable.
4. **Show all / mode gating (A):** `.git`, `.polyorch`, `.pixi` view-only even with
   Show all+edit; edit forced off under `--dry-run`/`--frozen`; default/`--locked` allow
   after gate; update credential wording to distinguish task/provider credentials from
   user-selected local files.
5. **Collapse/maximize/focus state (A):** region-preserving maximize (right Main/Logs,
   left Workspace/Files), layered visibility/maximize with remembered sidebar focus,
   fallback Single/Compact/Stacked Tab never traps, strict Confirm > Prompt > Edit >
   Help/Palette/Filter > Normal precedence, Ctrl-C/unsaved guards, modal click/repeat/
   tiny-terminal rules.
6. **Execution context (A):** `b/t/p/r/c` enabled only in Normal Workspace focus or Main
   Details; disabled reason elsewhere; palette/footer use same `execution_context`;
   `x`/Ctrl-C cancel running job globally.

Also fixed plan commands to bin-only `--bin polyorch`/`--test` targets, FsRoot ownership
accessor, canonical workspace root helper, preview cache, cursor wrapping, docs/evidence
and test migration lists. No code changed.


D87 round-2 review addendum (2026-12-23): Four-role round-2 panel found 0 Blocking
and 9 High; plan/design revised to close them: protected dirs check ancestors/recursive
descendants and EditSession save; EditSession adds `mode` (0o644 new) and first-save
state transition; FileTree `create_file` removed (draft-only new file); named privacy
canary and preview/edit/filename sanitizer tests; complete Files/Edit/Logs/Normal key
tables, repeat policy, Ide-only layout keys, same-region sibling maximize rule;
wrapper/polyorch.sh and check-entry.sh help included; FsRoot `read_file_bounded`
prefix+truncated/escaped non-UTF8 names/no replace flag/forced fallback tests; split/join
line model removes had_final_newline ambiguity; `workspace_root(flags)` helper; modal
Ctrl-C/mouse/tiny-row/footer tables; test migration list, bin-only commands, exact
negative-proof commands; updated plan index. No code changed; implementation still
awaits approval and a focused re-review.


## D88: TUI panel-level collapse, zoom, and mouse title controls (2026-12-24)

User reported the D86 6a panel-level shortcuts (`Ctrl-B`, `Ctrl-J`, `+`, `_`) were poor
and had no mouse operation, then chose option B after community/mainstream practice and
long-term analysis. Mainstream references checked 2026-12-24: VS Code Custom Layout
(Maximize Panel chevron + `View: Toggle Maximized Panel` + sidebar/panel shortcuts),
JetBrains Tool Windows (header hide button, persistent tool window bar, maximize tool
window), and tmux(1) (`z` toggles pane zoom, mouse border resize).

Binding changes:
1. **Per-pane collapse:** `PanelState.collapsed: [bool; 4]` for Workspace, Files, and
   Logs; Main is never collapsed and only supports zoom. A collapsed pane keeps a
   one-line clickable stub; its sibling fills the region. Collapsing both Workspace and
   Files leaves a one-column `W`/`F` recovery rail (click to expand).
2. **Separate zoom:** `PanelState.zoomed: Option<PaneId>` is temporary within-region
   zoom; `z` toggles zoom/restore, replacing `+` and `_`. Focusing a same-region sibling
   clears zoom. Zooming a collapsed tool pane expands it first.
3. **Keyboard:** `z` toggles zoom, `h` folds/expands the focused tool pane, `Enter`/`Space`
   expands a focused collapsed stub, Main collapse returns `Main pane cannot be collapsed`.
   `Ctrl-B`, `Ctrl-J`, `+`, and `_` are removed from the primary keymap (v0.1 pre-release,
   no compatibility aliases); Action Palette retains `view.toggle_zoom`,
   `view.toggle_pane_collapse`, `view.toggle_sidebar`, and `view.toggle_logs`.
4. **Mouse:** pane title borders expose right-aligned `[▾/▸]` fold and `[□/▣]` zoom
   buttons (Main zoom only); clicking a collapsed stub or W/F rail expands that pane;
   double-clicking a Files file row opens its preview in Main inside TUI (500 ms
   threshold; never launches external tools). Under Orca terminals
   (`ORCA_VERSION`/`ORCA_APP_VERSION`/`ORCA_USER_DATA`/`ORCA_WORKSPACE_ID` or handle), rendered file labels and preview titles prepend
   a blank braille-cell guard U+2800 so Orca's host file-tap detector does not intercept clicks before
   the TUI mouse protocol; normal terminals are unchanged. Edit/modal mouse precedence
   and scrollbar drag cancels are unchanged.
5. **Status/state:** footer suffix is `edit:<on|off>  all:<on|off>  zoom:<Pane|none>`
   (compact `e:/a:/z:`); layout/edit state remains in-memory only, no schema changes.
6. **Fallback:** Compact/Stacked/Single reject `z`/`h` with
   `layout controls require wide layout` and retain state for return to Ide.

No code dependencies or schema changes; docs, help, tests, and evidence updated.


## D89: Show hidden directories in TUI Files by default (2026-12-24)

User requested `.pixi` and similar dot-directories be visible in the Files pane. Files now
shows all leading-dot directories by default (including protected `.git`/`.polyorch`/
`.pixi`, still view-only/read-only for mutations); leading-dot files (`.env` etc.) remain
hidden until the existing `Show all` (`a`) toggle. Normal files/dirs sorting keeps
directories first. In-memory display policy only; no schema or security-boundary changes.


## D90: Details action bar with mouse clicks and keyboard focus (2026-12-24)

User chose option B+C for Details: render a fixed one-row action bar above scrollable
detail content, clickable with the mouse and focusable with Left/Right + Enter. Actions
derive from the existing `ACTIONS` registry and `palette_action_enabled` dispatch path
(no second command surface): target selection shows Build/Test/Pack/Run/Clean, task
selection shows Run only, read-only config nodes/sections/references show none, and a
running execution appends enabled Cancel while execution verbs stay disabled and report
`action disabled: execution already running`. No Configure button is added because v1
has no configure execution verb (only the read-only `requires_configure` diagnostic;
explicit configure is separate). Full labels `[Build b]` fall back to compact `[b]` in
narrow panes. Clicking focuses Main and activates the same path as keys/palette; Clean
keeps its two-step confirmation; unsaved-edit/running/dry-run/frozen/CI/TERM guards are
unchanged. In Main Details, Left/Right focus buttons (from none: Right -> first,
Left -> last; clamped), Enter activates the focused button, and Esc clears button focus
before normal navigation. Scrollable content and scrollbar geometry reserve the action
row; in-memory UI state only, no schema or dependency changes.


## D91: Logs action bar with clear, follow, wrap, top, and bottom (2026-12-24)

User chose option A for Logs after noticing no IDE-like clear/action controls. Logs now
renders a fixed one-row action bar above scrollable log content, derived from `ACTIONS`:
`[Clear l]`, `[Follow f]`, `[Wrap w]`, `[Top g]`, `[Bottom G]` (compact `[l] [f] [w] [g] [G]`
in narrow panes). Mouse clicks focus Logs and activate through the same enablement/
dispatch path; focused in Logs, Left/Right moves focus, Enter activates, and Esc clears
button focus before normal Logs behavior; direct Logs keys `l`, `g`, `G` mirror the
buttons, and `f`/`w`/`Home`/`End` remain. `Logs` Clear empties only the in-memory log
buffer (and resets follow/anchor/scroll) with status `logs cleared`; it never deletes
`.polyorch/runs/<run-id>/events.ndjson` or other provenance/run artifacts. Clear is
disabled with `action disabled: no logs to clear` when empty; Top/Bottom are disabled
with `action disabled: no logs` when empty. Log viewport/scrollbar geometry and drag
mapping reserve the action row (also generalized for Details content row). In-memory UI
state only; no schema or dependency changes.


## D92: Workspace target Actions group with action bar kept (2026-12-24)

User-adjudicated one by one (three items):
1. **Tree model (C):** keep A's semantic Workspace tree and Details action bar, and add a
   default-collapsed `Actions` group under each target (A+C). Actions remain an optional
   secondary tree entry; action bar, shortcuts, palette, and footer stay primary and share
   the same action definitions/enablement/dispatch.
2. **Action selection (A):** selecting an action row selects a target+verb entry but keeps
   Details showing the parent target's details and highlights the matching action-bar
   button; Enter or mouse click runs that verb on the parent target (`target:<id>` with verb `<verb>`).
   Direct `b/t/p/r/c` keys still act on the parent target; target-level state remains on
   the parent row; Clean keeps its two-step confirmation; unsaved/running/mode guards
   stay unchanged.
3. **Verb availability (B):** show all five target verbs in `Actions`, but verbs the
   adapter does not support are disabled with their reason `action disabled: <reason>`
   (same rule as palette/footer). This requires a unified per-target supported-verb
   capability source before/with tree work so tree, action bar, palette, and shortcuts
   agree; no schema change is implied.

Implementation landed after explicit authorization (2026-12-24): `describe` now
projects an additive `verbs` capability list from the adapter capability card (process
uses its per-verb manifest tables; other built-in adapters use their capability card);
the query schema/fixture/golden were updated. Workspace target rows always expose a
default-collapsed `Actions` group with the five verbs (`ActionGroup`/`TargetAction`
selection rows); unsupported verbs render `(disabled)` in the tree and report
`action disabled: <reason>` on selection/click/Enter/Palette/footer/shortcut paths.
Selecting an action row keeps parent target Details and highlights its action-bar
button; Enter/click runs `target:<id>` with verb `<verb>` with existing Clean confirmation/guards;
`b/t/p/r/c` still act on the parent target. Implementation covered by
`ide_target_actions_group_tree_selection_capability_and_mouse`,
`tty_fullscreen_target_actions_group_keyboard_mouse_and_capability`, and
`describe_target_reports_supported_verbs`.



## D93: TUI hardening rulings and plan (2026-12-24, delegated adjudication)

After the five-role review of HEAD `47efdbe` (correctness, architecture,
UX/accessibility, security boundary, evidence/long-term), the user delegated
adjudication and a plan document. Rulings recorded in
`docs/plans/tui-hardening/DESIGN.md` and implemented by
`docs/plans/tui-hardening/PLAN.md`:

1. **Scope/priority:** fix correctness, safety, UX, and evidence gaps before new
   features; keep the fixed semantic IDE shell, thin frontend, default
   read-only/edit gate, no new dependency, no config/lock schema change.
   Deferred: tabs/multi-buffer, search/replace, syntax/format, copy/move/paste,
   trash undo, external `$EDITOR`, conflict reload/compare UI, run history,
   persisted layout/keymap customization, file/target picker, broader render split.
2. **Action/verb engine:** one action registry and guarded dispatch path shared
   by keys, palette, footer, action bars, and tree actions; one target-verb
   descriptor for verb/action id/shortcut/reason; all disabled errors use
   `action disabled: <reason>`; every Clean entry including direct `c` uses the
   two-step confirmation; bare single-key commands require no CONTROL/ALT, and
   Confirm/Prompt reject undocumented modifier variants and ignore Ctrl-Z.
3. **Capability:** target capability is tri-state `Known`/`Unknown`; missing,
   failed, or omitted `describe` data fails closed with
   `target capability unknown (describe unavailable)`; selected and
   expanded/Actions targets hydrate on selection, refresh, and expand-all.
4. **Layout/fallback:** keep Ide breakpoints/ratios; fix overlapping rects when
   both sidebar panes collapse and Main/Logs zoom; fallback adds Files as the
   fourth focusable full-body view (`Tab` cycle Workspace/Files/Main/Logs);
   Stacked requires `body_h >= 12`; fallback hides/ignores title collapse/zoom
   controls and retained collapse state does not swallow Enter/Space; tiny
   Help/Palette render in footer/header fallback.
5. **Modals:** prompt validation errors stay visible in the open prompt and
   clear on typing/retry/Esc; Unsaved renders `[Save] [Discard] [Cancel]` with
   `s`/`Enter` save, `d` discard, `Esc`/Ctrl-C cancel and mouse clicks for all
   three; Delete/Clean keep Cancel/Confirm.
6. **Execution/streams:** emit a final unterminated child line once; no
   busy-spin on early pipe close; force-cancel drops/drains the UI receiver
   before joining the worker; draw/poll errors and all non-normal exits abort
   the active child group; fullscreen execution paths re-check `disabled`.
7. **Editing:** enforce `EDIT_LIMIT_BYTES` during insert/newline; refuse files
   with no write bits (`mode & 0o222 == 0`) as read-only; group consecutive
   insertions into one undo block with cursor restore, make Tab one undo step,
   and skip rewriting clean files; strip CR from CRLF preview display; make
   exact-width end cursor visible; reserve Edit scrollbar column (wheel only);
   fsync parent directory after strict replace/create; document metadata/
   xattr/hardlink and concurrent-writer residuals.
8. **Files/security:** protected-descendant scan fails closed on non-UTF-8
   entries and enforces 100,000-entry/64-depth budgets; rename/delete use
   `stat_strict` current kind; F2/Delete share palette row-kind/protected gates;
   outline mouse clicks use `focus_pane`; Esc clears focused filter first;
   sanitizer escapes U+00AD/U+180E/U+2060/U+FFF9-FFFB/variation selectors.
   SIGQUIT restore remains a documented limitation.
9. **Docs/evidence:** fix DESIGN/PLAN statuses and superseded D86 sections; sync
   `polyorch.sh tui -h` and marker gates for D89-D92; Orca `U+2800` is a
   one-cell blank guard whose layout is compensated (not zero-width), Edit title
   is guarded, all six markers documented, env detection tested via injectable
   lookup; fix the evidence `#[ignore]` negative-proof predicate; use
   `target:<id>` + verb prose; clarify D92 query-schema wording. Real Orca GUI
   acceptance remains open.
10. **Structure/verification:** extract `tui_action.rs` and `tui_terminal.rs`,
    move fullscreen inline tests to `tui_fullscreen/tests.rs` without behavior
    change; leave broader App/render split for v2; every change TDD + negative
    proof + full gates + rebuild `target/debug/polyorch`; record evidence in
    `docs/governance/tui-hardening-evidence.md`.

### D93 addendum: user-adjudicated walkthrough (2026-12-24, one by one)

All eight adjudication items raised by the 2026-12-24 five-role plan review were
answered by the user one by one; none skipped:

1. **B** — add `view.focus_files` action (footer/palette mouse reachable; Ide
   expands collapsed Files; fallback full-body Files; Tab order Workspace ->
   Files -> Main -> Logs; no new shortcut).
2. **B** — Files marks read-only/unwritable files `[ro]`; `files.edit`/
   `main.edit` enablement returns `action disabled: file is read-only`;
   `EditSession::open` remains final guard.
3. **B** — NewFile prompt submit checks `stat_strict` existence (`file already
   exists` prompt error); first save exclusive create remains TOCTOU guard;
   update duplicate-draft test.
4. **A** — Unsaved modal adaptive buttons: full labels >=33 inner cols, compact
   27-32, text-only keyboard hint <27; per-frame hit rects; only Unsaved.
   (Superseded by Round 2 item 3: compact single-space 25-32, text-only <25.)
5. **A** — precise stream/cancel tests in-process with fake reader/worker; PTY
   only observable behavior; force order abort -> drop receiver -> join; no
   product debug subcommand.
6. **C** — refresh computes batch target-capability map from one loaded config
   via internal helper (no query schema change); selected details still use
   describe; cached-Err retry explicit.
7. **B** — Linux strict parent-dir fsync with `fchmod` before `sync_all`;
   `EINVAL/ENOTSUP/EOPNOTSUPP` degrade as unsupported filesystem; other errors
   fail; `EditSession::save` reconciles post-rename durability-unconfirmed state;
   failpoint/spy tests.
8. **B** — split Task 1 into 1a (registry/verbs/dispatch/shared surfaces/Clean)
   and 1b (key map/modifier/modal discipline), each independently green.

Recorded in `docs/plans/tui-hardening/DESIGN.md` and
`docs/plans/tui-hardening/PLAN.md`. Remaining five-role review findings still
need the plan-text revision before implementation; no code changed.

### D93 addendum: second user-adjudicated walkthrough round (2026-12-24, one by one)

Eight follow-up items from the plan re-review were answered by the user one by
one; none skipped:

1. **C** — protected path reason first: `action disabled: protected state
   directory is read-only`; ordinary no-write-bit file: `action disabled: file
   is read-only`; both `[ro]`, `EditSession::open` final guard.
2. **A** — core strict existence helper distinguishes Missing/Exists/Other;
   prompt keeps open on Exists (`file already exists`) and Other (`cannot check
   file: <reason>`); explicit Missing only creates draft; exclusive save remains
   TOCTOU guard.
3. **A** — Unsaved compact label `[Save] [Discard] [Cancel]` is single-space 25
   columns: >=33 full labels, 25-32 compact, <25 text-only; supersedes Round 1
   item 4's 27-32/<27 wording.
4. **A** — single App `capabilities: HashMap<NodeKey, TargetCapability>` map is
   sole enablement source; batch refresh fills from one config load, successful
   selected describe updates same key, Unknown/Err retries once on explicit
   selection/refresh; `DescribeInfo` display-only.
5. **B** — core write/create return `WriteOutcome::{Synced, DurabilityUnsupported,
   DurabilityUnconfirmed}`; `Err` means uncommitted; committed file stays on
   unconfirmed durability; `EditSession::save` reconciles saved state/status and
   failpoint tests cover outcomes.
6. **C** — Task 1b owns Normal keys/modifier discipline/direct execution only;
   Task 4 owns all Confirm/Prompt keys plus modal rendering/buttons/errors;
   supersedes Round 1 item 8 wording.
7. **A** — fallback Files keeps existing Esc semantics; fallback footer clickable
   `Files`/`Back` toggle via `view.focus_files` between Files and previous pane.
8. **A** — internal `StreamSource`/event (`Data/Eof/Pending/Err`) seam; production
   wraps fd+poll, scripted in-process tests drive reader/worker; PTY observable
   behavior only.

Recorded in `docs/plans/tui-hardening/DESIGN.md` and `PLAN.md`; plan task-body
revision and full negative-proof matrix remain open; no code changed.

### D93 addendum: plan revision (2026-12-24)

`docs/plans/tui-hardening/DESIGN.md` and `PLAN.md` were revised to fold D93,
both user-adjudicated walkthrough rounds, the five-role review findings, the
pre-flight test migration matrix, the acceptance/test coverage matrix, and the
complete negative-proof matrix into 12 executable tasks (1a/1b, 2-6, 7a/7b,
8-10). Implementation is still not started; real Orca GUI acceptance and
documented metadata/concurrency/SIGQUIT limitations remain open.

D92 item 3's "no schema change is implied" referred to no config/lock schema change; the query schema later gained the additive optional verbs field and fixture/golden were updated.

## D94: vcpkg/Conan tooling and toolchain integration plan (2026-12-24/25, user-adopted)

> Note: D95 (below) partially supersedes this entry for TUI session environment switching and dependency state layout/fingerprint/materialization scope; the remaining D94 rules stay active.

User adopted the architecture and CLI/TUI walkthrough A/A/A for dependency provider
tooling and toolchain management. Design and plan:
`docs/plans/deps-toolchain/DESIGN.md` and `docs/plans/deps-toolchain/PLAN.md`.

1. **Toolchain source:** optional `[deps.<id>].toolchain = "<env-binding-id>"` and
   `[defaults].toolchain = "<env-binding-id>"` reference existing `[env.*]` bindings
   (`system` or `pixi`); omitted keeps legacy host-PATH behavior. CLI `--toolchain
   <env-binding-id>` overrides dep toolchains for one invocation (independent from
   `--env` target/task env override). Selected env materializes before dependencies;
   provider context receives its env delta; missing selected tool fails closed with no
   host fallback.
2. **Provider executable source:** optional `[deps.<id>].tool = "system" |
   "toolchain" | "managed"`; default `toolchain` when `toolchain` is set else `system`.
   `tool_version` exact string is required iff managed and rejected otherwise. First
   slice supports managed vcpkg bundle only; Conan managed is rejected with a config
   error (use Pixi/system). Tool identity stays in provenance/local-state, not portable
   lock.
3. **Managed vcpkg bundle:** pinned repo snapshot + pinned vcpkg-tool executable in
   built-in tool catalog/private cache with SHA-256 verification; existing `polyorch
   tool install/list/verify/remove` lifecycle, default-only mutations; default
   deps install/execution auto-ensures configured managed bundle, locked/frozen never
   download/install and fail closed if missing. vcpkg root resolves from explicit env
   `VCPKG_ROOT`, `.vcpkg-root` ancestor, or `<env-prefix>/share/vcpkg`; workspace vcpkg
   caches under `.polyorch/cache/vcpkg/<binding-id>/`.
4. **Conan home/profile:** Conan comes from system or Pixi toolchain env; workspace-local
   `CONAN_HOME` default `.polyorch/conan-home/<binding-id>` with optional workspace-
   relative `conan_home`; ambient `~/.conan2` never implicit. Explicit `profile` is
   native input; if omitted, default/locked initialization runs `conan profile detect
   --force` once into workspace-local home and records digest in local-state/provenance,
   reused while unchanged; frozen verifies only without tool/network.
5. **CLI/TUI:** add `polyorch deps install [--locked|--frozen] [deps-id...]` lifecycle
   (deps-install NDJSON/provenance), `--toolchain` flag, doctor additive toolchain/
   toolSource/toolVersion/tool/root/home/hint fields, and TUI read-only Dependencies
   details plus `deps.install`/`deps.verify` actions. Walkthrough rulings A/A/A: (A)
   TUI switching stays config/launch-flag only, no in-session selector or config writes;
   (A) TUI exposes only deps install/verify actions, global tool install/remove stays
   CLI-only; (A) Conan auto-profile strategy uses workspace-local home + detect-once
   digest as above, explicit profile preferred.

Final plan is ready; implementation requires explicit execution authorization first.


## D95: dependency state isolation and TUI session environment switching (2026-12-25, user-adjudicated one by one)

User adjudicated 6/6 questions one by one on 2026-12-25. Design and plan:
`docs/plans/deps-toolchain-revision/DESIGN.md` and `PLAN.md`. D95 partially
supersedes D94 for TUI session switching, dependency state layout/fingerprints,
and materialization scope; implementation requires explicit execution
authorization.

1. **Dependency state layout (A):** scope dependency prefixes, Conan homes, and
   vcpkg caches/scratch (downloads, binary cache, buildtrees, packages) by
   `binding-id + toolchain-id`; keep the global managed tool cache separate.
   Record local-only dependency state fingerprints in `.polyorch/local-state.json`
   and provenance (provider, binding/toolchain, manifest/lock/profile digests,
   triplet, tool identity, env activation digest, layout version); portable lock
   shape and host path/digest exclusions unchanged. vcpkg buildtrees/packages
   roots are redirected out of the managed tool root into workspace state; Conan
   keeps one home per binding+toolchain with generated-profile toolchain context.
   Explicit workspace-relative `conan_home` is a base directory resolving to
   `<conan_home>/<toolchain-id>`; old single-toolchain paths are legacy and not
   reused across toolchains. Local-state records (`depsTools`, `conanProfiles`,
   dependency state) are keyed by `(provider, binding-id, toolchain-id)`; legacy
   records lacking toolchain are preserved but ignored for verification and
   unrelated fields are preserved. Old local-state layout directories are not
   auto-deleted; default/locked build the new layout and docs allow manual cleanup.
2. **Stale state under modes (B):** default rebuilds stale state; `--locked` may
   rebuild stale dependency state via staging plus atomic replacement while
   keeping the lock unchanged, never downloading managed tools, and preserving
   old state on failure; `--frozen` verifies only and fails on missing/mismatch.
   Lock identity mismatch fails as before.
3. **Materialization scope (A):** build/test/pack/run/clean materialize only
   dependency bindings referenced by active plan nodes; shared bindings
   materialize once per run and each target receives only its resolved deps env;
   `needs` does not propagate deps env. The active env set is recomputed as active
   target/task env bindings plus toolchain env bindings of referenced deps only.
   `deps install` without ids prewarms all `[deps.*]`; explicit ids narrow both the
   deps and the toolchain env bindings to those referenced.
4. **Cleanup scope (A):** v1 adds no `deps clean`/cache GC command; docs list safe
   regenerable local-state paths and require stopping active runs before manual
   removal; `polyorch tool remove` remains the managed tool cleanup surface.
5. **Records (A):** add D95 and tracked revision design/plan; preserve D94 as
   history with a partial-supersede note; update plan index/status/digests and
   context budget checks.
6. **TUI session switching (A):** `Activate <env-id>` sets a session-only linked
   override (`--env <id>` and `--toolchain <id>`); effective precedence is session
   override > CLI startup flags > config defaults; no config writes; actions are
   disabled while running and affect only later actions; refresh uses effective
   flags and keeps doctor hints visible; exit restores startup default. Activation
   selecting an id equal to both startup env and startup toolchain defaults clears
   the override instead of storing an equal-value override. `env.reset` on
   Environment nodes is enabled while an explicit session override exists and
   clears it back to startup flags or config defaults. This supersedes D94 item 5's
   launch-flag-only/no-in-session-selector restriction.


## D96: local-state architecture review and eight adjudications (2026-12-25, user-adjudicated one by one: 8/8 A)

User adjudicated 8/8 expert-panel follow-up questions one by one on 2026-12-25.
This entry extends/qualifies D95 local-state/runtime-state architecture and
implementation; no code or docs implementation changes were made in this
adjudication round. Tracked design/plan:
`docs/plans/local-state-architecture/DESIGN.md` and `PLAN.md`; explicit
execution authorization remains open in the adjudication round. Implementation
then landed locally on 2026-12-25 in commit `18346c4` with evidence in
`docs/governance/local-state-architecture-evidence.md`.

1. **Reuse and frozen completeness (A):** dependency state reuse uses a local
   completion marker plus fingerprint match and required-output validation before
   materialization; `--locked`/`--frozen` verify the marker and key outputs, not
   only directory existence plus metadata. Fresh state skips provider
   materialization. Marker/version schemas stay local-only, never portable lock.
2. **Rebuild transaction and crash recovery (A):** keep backup/move-aside +
   in-place materialization for providers whose generated files embed absolute
   paths, but make it honest and recoverable: construction journal/record,
   error-reporting restore, startup/doctor recovery/reap of orphan `.tmp`
   backups, and docs that do not claim atomic directory replacement. True
   staging/atomic swap remains future work only for relocatable providers.
3. **Activation fingerprint scope (A):** dependency fingerprints bind only the
   selected environment/toolchain activation record/digest (not the whole
   `.polyorch/env-activation` directory); validate workspace/platform identity,
   prune unreachable entries, and ensure unrelated env activation changes do not
   invalidate frozen dependencies.
4. **State-path trust boundary (A):** treat `.polyorch` as untrusted on access;
   all PolyOrch-owned state path components (`.polyorch`, runs, activation
   cache, local-state, workspace lock, deps/conan-home/cache roots, provider
   prefix/home/toolchain dirs) use no-follow fd-relative confinement (reuse the
   existing FsRoot/openat layer), reject symlinks parents/leaves, enforce
   uniform private permissions, and validate activation cache permissions/owner/
   non-symlink on read. Legitimate symlinks inside provider payload trees remain
   allowed.
5. **Legacy layout handling (A):** do not auto-delete legacy dirs; new dependency
   state carries ownership/completion markers and an unrecognized/legacy
   existing path is reported and never overwritten or deleted as PolyOrch state;
   `doctor` lists legacy/unknown paths and sizes; cleanup docs name exact safe
   legacy items and forbid deleting parents containing new toolchain children;
   a versioned state root is deferred to a future incompatible layout change.
6. **System-toolchain cache isolation (A):** system toolchain may resolve tools/
   compilers from host PATH, but dependency download/binary-cache locations stay
   under workspace `(provider,binding,toolchain)` state; ambient
   `VCPKG_DOWNLOADS`/`VCPKG_DEFAULT_BINARY_CACHE` are not implicitly inherited.
   Shared/global cache is an explicit opt-in design for later, never an ambient
   side effect.
7. **v1 cleanup/observability (A):** v1 adds no destructive clean/GC command;
   extend doctor/status observability with per-area disk use, legacy/unknown
   paths, orphan `.tmp` backups, permission/symlink/local-state anomalies, run
   count/age, and docs/CI cache contract. Explicit dry-run/scoped cleanup command
   is deferred to v1.1 and builds on the same detection rules.
8. **Provider state-root and local-state ownership (A):** add a small internal
   provider state-root contract (prefix/home/cache/work keyed uniformly by
   provider/binding/toolchain) consumed by generic backup/fingerprint/verify/
   doctor/cleanup, and consolidate `.polyorch/local-state.json` read-modify-write
   into one owner module with schema validation, unknown-field preservation, and
   atomic writes. Existing paths/config/lock shapes stay unchanged; no public
   plugin protocol is added.

No-contest implementation-plan items from the panel (not separate adjudications):
fix the Conan omitted-profile default->locked backup bug, reconcile DESIGN/
derived docs/evidence drift (staging wording, frozen writes, legacy cleanup,
smoke/provenance claims), and add negative proofs for symlink/frozen-partial/
activation-scope/transaction-recovery/legacy-collision cases.

## D97: target-action audit remediation, TUI action state, and release-guard warning semantics (2026-12-27)

User adjudicated the 2026-12-25 core action model (11/11), the 2026-12-27 TUI
action-state model (4/4), and the 2026-12-27 expert-panel audit remediation (6/6)
and authorized local implementation in `docs/plans/target-actions/PLAN.md`.

1. **Action model:** one explicit action DAG with shared typed metadata,
   `configure`/`install`/`deploy`, ownership-scoped `clean`, pack/SDK output,
   controlled embedded JS actions, and typed `[actions.*]`/`[bundles.*]` remain
   binding; adapter-default prerequisites come from one shared registry and
   expanded cycles fail closed.
2. **Path/security and deploy/permission boundaries:** core no-follow safe-fs
   primitives confine clean/install/pack/bundle operations; deploy is an
   explicit root action only, requires `--confirm`, and is rejected under
   `--frozen` across plan/dry-run/bundle/TUI; JS `process.run` `passEnv` is
   limited to the action allowlist with redacted values and clamped timeouts;
   process manifest secrets join the effective allowlist without duplication.
3. **TUI action state:** per-action state is keyed by canonical action node ID
   from structured `ref`/`verb` events (`Idle/Queued/Running/Ok/Failed/Skipped/
   Cancelled/TimedOut/Stale`); target rows show last-run action summaries such as
   `[ok configure]`; selection movement never overwrites status; prerequisite,
   env/toolchain/session-override, and config-refresh changes mark dependents
   stale; force-cancel stays in TUI and marks cancelled; transient state is
   session-memory only.
4. **Events/pack/SDK correction:** task-scoped events carry `ref`/`verb`,
   per-action log files do not overwrite, `pack`/`install`/dry-run share resolved
   output options, configure failures use configure diagnostics, SDK pack
   requires relocatable metadata and license files, and manifest records
   provider/licenses/external honesty.
5. **Release guard (user-approved earlier, recorded here):** dirty tracked,
   untracked, submodule, protected-input, and default-mode dev-override states
   emit warning diagnostics and downgrade provenance origin to `dev`/unverified
   instead of blocking normal runs; only a clean exact-tagged commit plus lock
   match yields `release`; locked/frozen dev overrides and digest mismatches
   still fail hard. Start warnings are preserved on provider/pretask failures.
6. **Evidence:** local verification and test additions are recorded in
   `docs/governance/target-actions-evidence.md`; real vcpkg/Conan
   export/relocated-consumer smoke remains environment-dependent and is recorded
   as blocked/not run rather than passed.
7. **Example/action follow-ups (5/5 user-adjudicated 2026-12-27, Phase F):**
   tutorial `examples/tutorial/cpp` ships a complete relocatable SDK install
   interface (public header, `install(EXPORT)` config, `.pc`, license) and real
   pack/install tests without relaxing SDK validation; `install` is disabled
   with a truthful reason in describe/TUI when neither `--prefix` nor config
   `[targets.<id>.actions.install].prefix` is set, and the tutorial adds a demo
   prefix binding; Cargo `clean` is an ownership-scoped safe-fs removal of the
   adapter-owned target dir with no Cargo metadata/clean or provider/PATH
   dependency; failed prerequisites emit explicit `skipped` events with
   `ref`/`verb`/diagnostic reason for downstream nodes and TUI reduces
   per-action state from structured events with fallback only for pre-task/start
   failures; default Cargo `pack` reports `.crate` outputs/artifacts/provenance
   excluding `tmp-crate` scratch while explicit `--out-dir` copies crates.


## D98: structured log severity presentation and all-example log contract matrix (2026-12-27)

User adjudicated the logging analysis and options one by one (4/4) on 2026-12-27.
Analysis only; implementation remains pending explicit start.

1. **Severity and color semantics (A):** human-readable log presentation derives
   error/warning/success/info from event/diagnostic `severity` fields rather than
   text substrings; error is red, warning yellow, success green, notice/info/log
   default, and child stderr keeps its stream semantics; `--no-color` retains
   explicit textual `warning`/`error` markers. Release-guard dirty/untracked
   warnings stay visible as warnings and are not hidden. NDJSON, diagnostics and
   provenance machine contracts remain unchanged.
2. **Presentation architecture (A):** add one shared
   `Event -> LogRecord -> text/style` presentation layer used by TUI, line mode,
   tests and future exports; no TUI-only string patch and no third-party
   logging/telemetry framework; `events.schema.json` stays the single machine
   authority.
3. **Automated log testing (A):** build a declarative example x target x
   supported-action log contract matrix derived from example manifests,
   `describe`, and shared action metadata; assert lifecycle/ref/verb/stream/
   severity/logPath/no-ANSI/log-redaction invariants plus normalized golden
   snapshots; coverage guard fails on unenrolled targets/actions; hermetic
   fake-tool execution is the required gate and real-tool smoke is a separate
   optional layer. No new test dependency is required.
4. **Scope and blocked policy (A):** cover all `examples/tutorial` targets and
   supported actions, `examples/cpp-deps` two targets (hermetic/disabled/dry-run
   contract plus optional real smoke), and root `target:self`; new examples
   enroll automatically. Missing tools/network/legacy state are recorded as
   explicit `blocked` with exact reason, never passed. Release warnings remain
   visible; no log filter/level UI in this change (deferred; future filters,
   grouping, CI annotations and external sinks build on the shared LogRecord
   layer in v2/v3+).

Open/deferred: implementation of the presentation layer and matrix gate; log
filter/level/grouping UI; real cpp-deps vcpkg/Conan smoke remains environment/
network blocked; root provider actions still need manual D96 legacy-state
handling.
8. **Timestamp and code-location links (3/3 user-adjudicated 2026-12-27):**
   human logs prefix full UTC RFC3339 timestamps copied from event envelopes
   (no render-time/local-time substitution; raw fallback uses `-`); code
   locations use existing free-form `diagnostic.detail.location` populated from
   real adapter spans (Cargo/rustc primary span first) without changing frozen
   event/diagnostic schemas or registry codes; TUI exposes structured `LogLink`
   targets (`ref`/artifact/log/run/provenance/validated code location) with
   mouse hit regions and keyboard activation, workspace-relative safe-fs
   validation, existing read-only preview/`Ctrl-E` gates, and no untrusted
   child ESC/OSC passthrough; OSC 8, external editor open and local-time
   display are deferred.

### D98 addendum: log presentation cleanup, task blocks, and live run output (3/3 user-adjudicated one by one, 2026-12-27)

Follow-up to the D98 logging implementation after a screenshot/log-clutter
review; user adjudicated three items one by one (3/3) on 2026-12-27:

1. **Presentation + live output scope (B):** regularize human log presentation
   by removing repeated fields and duplicate link-target labels, binding trusted
   `LogLink` targets to inline spans (artifact/log/ref/provenance/code) rather
   than appending duplicate paths, and stream program stdout/stderr as
   incremental `taskLog` events through the existing `run_command_streaming`
   seam (adapter command paths must be wired to it; `cargo`/`cmake`/`process`
   currently capture directly) so `run`/build output appears in Logs while
   running; machine NDJSON schema, provenance, redaction, log files, and
   cancellation remain unchanged; raw TTY passthrough is rejected for v1.
   Implementation is planned in two slices (presentation cleanup first, then
   live taskLog streaming) with formal F1/F2 tasks in the plan and has not
   started.
2. **Task-block layout (B):** visually group each task from `taskStarted`
   through indented `taskLog`/artifact/diagnostic rows to a `taskFinished`
   closing summary; block markers/key by task id, preserve event order (parallel
   safe), keep one linear log without adding filter/tab UI, avoid duplicating
   the UI final status line, and use short inline markers such as `↗ logs(N)` /
   `↗ ref` instead of repeating full paths.
3. **Timestamp display (A):** keep the D98 full UTC RFC3339 timestamp on every
   human log line (dim styling allowed), with `- ` fallback for non-event UI
   lines; do not reopen D98 item 5.

Open/deferred: follow-up presentation/layout and live-streaming implementation;
raw TTY passthrough rejected; log filter/search/tab UI deferred to v2/v3+;
existing D98 blocked real-smoke and root legacy-state limits remain.

### D98 addendum 2: F2 streaming API, coverage boundary, and golden normalization (3/3 user-adjudicated one by one, 2026-12-27)

User adjudicated three F2 implementation-design items one by one on 2026-12-27
for the pending logging follow-up (no implementation started):

1. **Adapter streaming API (B):** add an explicit `BuildAdapter` streaming
   method (default delegates to `run` so existing `.run()` callers/tests remain
   compatible); command adapters override it through a shared helper using
   `run_command_streaming` with a callback; leave adapter `RunContext` unchanged
   and add no dependency or schema change.
2. **Streaming coverage boundary (A):** stream external command adapters used by
   public examples (`cmake`/`cargo`/`process`/`python`/`node`/`dotnet`);
   QuickJS script tasks and pure internal steps keep end-of-task output as an
   explicit documented boundary; future JS streaming may reuse the same sink
   shape if separately ruled.
3. **Live taskLog golden normalization (A):** normalized goldens canonically
   group each task's live `taskLog` chunks by stream (stdout before stderr,
   preserving within-stream order) and recompute normalized rendered/link view
   from that canonical event view; runtime assertions separately verify
   per-stream order, no lost/duplicated chunks and stream labels; lifecycle/
   artifact/diagnostic/run event order remains strict; cross-stream arrival
   order is documented as non-semantic.

Open/deferred: F1/F2 implementation remains pending explicit authorization;
QuickJS/internal-step streaming deferred; existing D98 blocked real-smoke and
root legacy-state limits remain.

### D98 addendum 3: F1/F2 implementation-design adjudications (2/2 user-adjudicated one by one, 2026-12-27)

Additional implementation-design points for the pending logging follow-up were
user-adjudicated one by one on 2026-12-27 (no implementation started):

1. **Inline link location model (A):** the record/projection exposes structured
   text segments (plain vs link spans, e.g. `LogSegment`/`LogSpan`) rather than
   tail-appended labels, single-string byte offsets, or substring lookup;
   `format_record` joins segments for line mode, and the TUI wraps/truncates/
   redacts spans and derives hit regions directly from link spans. No machine
   schema change.
2. **Streaming callback granularity (A):** the `BuildAdapter` streaming callback
   receives raw byte chunks (`FnMut(AdapterStream, &[u8])` shape); command
   adapters only forward chunks and still return the full `RunOutcome`.
   `run.rs` owns per-stream line framing, UTF-8 lossy handling, streaming secret
   redaction, bounds/truncation, flush/order rules and `taskLog` event emission;
   adapters do not duplicate framing/truncation/redaction policy.

Open/deferred: F1/F2 implementation remains pending explicit authorization;
existing D98 blocked real-smoke/root legacy-state limits remain.

### D98 addendum 4: F1/F2 follow-up implemented locally (2026-12-27)

F1/F2 landed locally on branch `next` with no schema/diagnostic/provenance change
and N41-N49 observed red then restored green:

1. **F1:** `LogRecord` uses structured `LogSegment` spans; `format_record` never
   appends duplicate link suffixes; inline compact task/action tokens, artifact
   id-once links, short `↗ stdout`/`↗ stderr` log markers, inline `runDir`/
   `provenance` tokens; TUI task blocks keyed by task id with bounded open-block
   state and single footer final status; existing color/no-color/release-warning/
   safe-fs/edit-gate contracts preserved.
2. **F2:** explicit `BuildAdapter::run_streaming` raw-byte callback with default
   delegation to `run`, implemented for process/cargo/cmake/python/node/dotnet;
   `run.rs` owns per-stream `RedactionStream` chunk redaction, line reassembly,
   64 KiB truncation marker, EOF/failure/cancel/timeout flush and exactly-once
   emission; TUI bounded channel blocks instead of dropping lifecycle/diagnostic/
   live taskLog events; matrix canonicalizes per-task stream order and checks
   live/log-file equality; QuickJS/internal steps remain end-of-task.

Evidence: `docs/governance/logging-contract-evidence.md` (778 workspace tests,
N41-N49). Honest limits: real cpp-deps/root legacy smoke remain `BLOCKED`;
parallel precomputed execution (`--jobs > 1`/`--keep-going`) emits taskLog after
scheduled task completion rather than interleaved live; no push/release/remote
CI claim.

## D99: repeatable and overwrite install policy (2026-12-28, user-adjudicated one by one: 5/5)

Follow-up design discussion after the tutorial `install target:cpp` failure
(`POLYORCH_ADAPTER_INSTALL_DEST_NONEMPTY` on the second install). User
adjudicated five items one by one on 2026-12-28; no implementation was started
in this session. The decisions supersede the CMake/global "non-empty install
destination is always rejected" behavior for PolyOrch-owned prefixes while
preserving fail-closed handling for unowned/modified destinations.

1. **Default repeat/overwrite policy (A):** a destination previously installed
   by PolyOrch for the same target/action and still matching its ownership
   ledger may be replaced transactionally: prepare and validate the new packed
   tree in staging, then atomically swap/replace the prefix and remove stale
   files owned by the previous install. A failed or interrupted install must
   leave the old prefix intact or recoverable. Destination absent/empty still
   installs normally. This replaces the current empty-only behavior for managed
   prefixes.
2. **Ownership evidence (A):** maintain a workspace-private local-state ledger
   (under PolyOrch's local state, not in the delivery tree and not in the
   portable lock) recording the prefix identity, target/action owner, installed
   file list and content digests. A prefix is "owned and unchanged" only when
   path/owner/file list/digests match; missing/extra/modified files make it
   unowned/modified. Reuse the existing D96 private-file confinement and
   journal/recovery patterns; keep the installed tree itself clean (no hidden
   marker file inside `dist/install/...`).
3. **Foreign or modified destination (A + interactive confirmation):** when
   the destination is non-empty and unowned, modified, or mismatched, an
   interactive human terminal may show the destination and mismatch summary
   and ask for explicit confirmation (`y`/`yes`; default No; N/Enter/EOF/Ctrl-C
   cancels without changes and exits non-zero). Confirmation uses the same
   replace path as the explicit `--replace` flag. In non-interactive contexts
   (`--json`, non-TTY, `CI`, TUI worker child) never read stdin and fail closed
   with the existing/renamed diagnostic hinting at `--replace`; `--replace`
   bypasses the prompt. Full-screen TUI uses the existing in-app confirmation
   modal; the worker child cannot prompt on the terminal (implementation may
   require a read-only preflight or confirm-then-rerun-with-`--replace` flow).
4. **Install directory naming (A, long-term view ignoring sunk cost):** keep
   `dist/install/<target>` as the documented workspace convention for install
   prefixes. `dist/` holds generated deliverables and `install/` is the
   human-readable installed tree; `--prefix` remains the CMake-aligned CLI/config
   term. Do not use `out/` for install destinations because pack already uses
   `out_dir`/`--out-dir` and `out/` is ambiguous/ephemeral; if future naming
   unification is done, prefer a prefix-oriented `dist/` subdirectory, not `out`.
5. **`clean` and installed-tree lifecycle (A):** `clean` remains build-tree
   cleanup only and never deletes the installed prefix. Repeat/overwrite is
   handled by the managed transaction above; removing an installed tree requires
   explicit user action. A dedicated uninstall/removal command using the
   ownership ledger is deferred as a future separate feature, not part of this
   change.

Sources considered during the walkthrough (checked 2026-12-28): CMake
install/prefix/DESTDIR and install-manifest docs; Cargo `install` metadata/
`--force`/`--no-track` and clean semantics; Meson install `--only-changed`/
`--destdir` and separate uninstall target; pip `--force-reinstall`, `--target`
behavior, `pip uninstall`; Python wheel `RECORD` per-file hashes; dpkg file/
checksum lists and `--force-overwrite` off-by-default; Nix immutable store
approach; Terraform/apt interactive approval vs automation flags.

Open/deferred (historical; these questions were subsequently closed by
addendum 1 and addendum 2): no code/plan implementation yet; follows-up work
must define the local ledger schema and integration with D96 local-state/journal
recovery, the exact diagnostic codes/help text (existing
`POLYORCH_ADAPTER_INSTALL_DEST_NONEMPTY` vs new modified/foreign codes), CLI
`--replace` parsing/help, interactive prompt implementation and exit code, TUI
preflight/two-pass confirmation flow, docs/TUI/CLI updates, and automated
tests/negative proofs (owned repeat/update, modified/extra detection,
interactive yes/no/EOF/cancel, non-interactive no-hang, TUI modal, clean remains
build-only, failure rollback/recovery). Future explicit uninstall/GC remains
deferred; naming change to `dist/prefix` is not planned.

### D99 addendum 1: scope, sequencing, dependency-example bindings, TUI confirmation, and diagnostics code (5/5 decided, 2026-12-28)

Follow-up adjudications after the D99 walkthrough, user-adjudicated one by one
on 2026-12-28 (plan merged into `docs/plans/install-lifecycle/PLAN.md`):

1. **Managed install scope (A):** CMake install and bundle install share the core
   ownership-ledger/transactional-replace lifecycle; process adapter `[install]`
   commands and JS actions bound to install are explicitly outside managed
   replacement (prefix env only; user command owns the destination); future
   adapters reuse the shared helper.
2. **Sequencing/test anchor (A):** implement install lifecycle first independent
   of the planned `examples/dependencies` rename; lifecycle tests use tutorial
   cpp, bundle, and temp fixtures and do not hardcode old `examples/cpp-deps`
   names; the merged plan adds rename verification for `vcpkg_smoke` /
   `conan_smoke` with explicit `--prefix` first/repeat install.
3. **Dependency-example default install bindings (A):** `examples/dependencies`
   `vcpkg_smoke` / `conan_smoke` remain default install-disabled; verify via
   explicit `--prefix` or config binding; tutorial cpp keeps its default binding;
   matrix counts remain 49 execution + 23 capability + 7 failure after rename.
4. **TUI confirmation mechanism (A):** TUI performs a read-only preflight via
   the shared engine install check before spawning the worker; when confirmation
   is needed it uses the existing in-app modal, confirmation passes `--replace`
   to the worker, and cancel spawns no worker/changes nothing. Worker final
   validation still handles preflight-to-execution races; the thin frontend
   does not duplicate ledger/ownership rules.
5. **Diagnostics/help-code contract (B):** add one shared diagnostic code
   (name corrected by addendum 2 to
   `POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED`) for CMake+bundle managed
   install destinations that are unowned/modified/need confirmation; detail
   carries `prefix`, `reason` (`foreign`/`modified`) and mismatch summary; help
   explains owned auto-replace, interactive confirmation, non-interactive
   `--replace`/new `--prefix`; retain
   `POLYORCH_ADAPTER_INSTALL_DEST_NONEMPTY` and
   `POLYORCH_ADAPTER_BUNDLE_DEST_NONEMPTY` for non-directory/legacy/bundle-pack
   cases; update registry/schema/samples/fixtures/goldens/docs accordingly.

Plan merge: `docs/plans/dependencies-example/PLAN.md` and the D99 install
lifecycle are merged into the single plan
`docs/plans/install-lifecycle/PLAN.md`; old plan path retired. All follow-up
adjudications are closed (5/5); no code has been implemented.

### D99 addendum 2: F5 diagnostic code name corrected to ADAPTER domain (2026-12-28, follow-up adjudication A)

A plan review found the originally proposed F5 code
`POLYORCH_INSTALL_DEST_REPLACE_REQUIRED` uses an `INSTALL` area token that is
not allowed by the frozen diagnostics contract: `scripts/ci/check-diagnostics.py`
`AREA_RE`/`CODE_RE` and `schemas/diagnostics.schema.json` code pattern/registry
area enum allow only `CONFIG`, `LOCK`, `FROZEN`, `TOOL`, `PLATFORM`, `ADAPTER`,
`PROVIDER`, `TASK`, `PROVENANCE`, `RELEASE`, `USAGE`, `INTERNAL`, `LOCAL`.
The existing install/bundle destination diagnostics already live in `ADAPTER`.

User adjudicated **A** on 2026-12-28: keep the single shared code + structured
`detail` (`prefix`, `reason` `foreign`/`modified`, mismatch summary) design, but
name it `POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED`. Do not expand the
diagnostic domain enum. Synchronize
`schemas/diagnostics.json`, `tests/fixtures/diagnostics/sample-objects.json`,
`tests/golden/diagnostic-coverage.json` (ADAPTER ownerTask `T1A-6`),
`docs/governance/diagnostics-registry.md` (via
`scripts/ci/check-diagnostics.py --write`),
`tests/golden/schema-freeze.json` (via
`scripts/ci/check-schema-golden.py --write`), and update the retained
`POLYORCH_ADAPTER_INSTALL_DEST_NONEMPTY` help to its narrowed non-directory/
legacy scope. The plan also records the review follow-ups: D96 doctor/state
integration for the ledger path, `--replace` coexistence with existing
`fs copy`/`fs link` passthrough, and Part B live/historical surface additions
(`test-examples-real.sh`, `docs/derived/cli.md`, log-contract matrix/goldens,
and four additional historical rename-note files). No code has been implemented.

### D99 addendum 3: repeatable install lifecycle and dependency example consolidation implemented locally (2026-12-28)

Implemented the merged plan `docs/plans/install-lifecycle/PLAN.md` locally on branch
`next`: `polyorch-core::install` (ownership ledger under `.polyorch/state/installs/`,
transactional staging/swap/rollback/journal recovery, tree digest/classification),
CMake and bundle install wiring, shared
`POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED` diagnostic (ADAPTER area; generated
registry/samples/coverage/schema-freeze/docs synced; old non-directory code help
narrowed), CLI `--replace` with interactive TTY default-No confirmation and
non-interactive fail-closed/no-stdin behavior, TUI read-only preflight + existing
confirm modal passing `--replace` to the `--json` worker on confirm and spawning no
worker on cancel, D96 doctor/state integration, and process/JS custom-install boundary
(env-only, out of managed scope). `clean` remains build-only; future uninstall/GC
deferred.

Part B moved/renamed `examples/cpp-deps` to `examples/dependencies` with
`dependencies-example` names, `vcpkg_smoke`/`conan_smoke` targets, regenerated
`polyorch.lock`, selector-capable `scripts/ci/test-deps-real.sh` (`vcpkg|conan|all`),
updated `test-examples-real.sh`/live docs/log-contract matrix+goldens (49 execution +
23 capability + 7 failure cells), and added the former-path note to eleven historical
plan/evidence files.

Verification: `cargo test --workspace --locked` 793 passed across 57 test binaries;
`cargo clippy --workspace --all-targets --locked -- -D warnings` rc=0; `cargo fmt --all
-- --check` rc=0; `bash scripts/check.sh --strict` 38/38; six `run-lane.sh` lanes PASS;
N50-N60 planted-defect red/green observed; diagnostics/schema self-tests fresh (145
codes). Honest limit: real `test-deps-real.sh` provider smoke is blocked on this host
(missing `ninja`/`conan`/`vcpkg`; recorded `FAIL`, never claimed PASS), and actual
first/repeat install for renamed `vcpkg_smoke`/`conan_smoke` targets with real providers
was not run (default-disabled + explicit `--prefix` describe/plan verified; lifecycle
covered by tutorial/CMake/bundle fixtures). Evidence:
`docs/governance/install-lifecycle-evidence.md`. No push/tag/release/remote CI claim.

### D99 addendum 4: dependency example defaults to pixi and all-action coverage (2026-12-28)

User correction after implementation: `examples/dependencies` must default to the
shared `pixi` environment/toolchain rather than `system`, and all its actions must be
covered by tests. Updated `examples/dependencies/polyorch.toml` defaults (`env = "pixi"`,
`toolchain = "pixi"`) and both dependency bindings to `toolchain = "pixi"`, retaining
`[env.system]` for explicit `--env system --toolchain system` override, regenerated
`polyorch.lock`, and updated the example README and `scripts/ci/test-deps-real.sh`
(default Pixi paths locked/frozen, then explicit system override).

Coverage: `example_log_matrix` covers all 16 standard-action cells (8 verbs ×
`vcpkg_smoke`/`conan_smoke`) with default Pixi env, and the new
`dependencies_example_all_actions_default_pixi_and_explicit_install_lifecycle` test
verifies every standard action is present, install remains default-disabled, and
explicit-prefix install/repeat/modified/`--replace` works with fake providers under
default `pixi`. Workspace tests: 794 passed. Evidence updated in
`docs/governance/install-lifecycle-evidence.md`; real vcpkg/Conan provider smoke remains
environment-blocked (missing `ninja`/`conan`/`vcpkg` on PATH).

### D99 addendum 5: dependency example real actions and relocatable SDK (2026-12-28)

A real TUI run exposed `POLYORCH_ADAPTER_CMAKE_SDK_INCOMPLETE` on
`examples/dependencies` `conan_smoke#pack`: both example CMake projects installed only
executables, without the header/CMake export config/relocatable `.pc`/license/library
required by the CMake SDK pack gate. After adding those rules, Conan `CMakeDeps`/
`CMakeToolchain` metadata also failed the SDK absolute-path leak gate.

Fixed in the example: both `vcpkg`/`conan` CMake projects now build a small library +
smoke executable, install header/export config/relocatable `.pc`/license, and register a
CTest; `conanfile.py` removes the `CMakeToolchain` `find_paths` block, drops generated
`CMakePresets.json`, and copies the resolved `zlib` `include/`/`lib/` payload into the
provider output prefix so exported metadata is relocatable and leak-free. `polyorch.lock`
was regenerated. Local CMake/CTest/install checks passed for both projects (vcpkg
with the Pixi compiler and a temporary fmt config; Conan with a temporary cache copied
from the materialized home); full real `polyorch pack` for Conan/vcpkg remains
environment-blocked on this host by Conan provider re-materialization needing
`center2.conan.io` (SSL EOF) and the missing vcpkg provider bundle. The hermetic
all-action/default-Pixi test continues to pass and guards the SDK source layout.
Evidence updated in `docs/governance/install-lifecycle-evidence.md`.

### D99 addendum 6: install/export follow-up adjudications (2026-12-28, user-adjudicated one by one 4/4)

User adjudicated four follow-up decisions one by one after the D99 implementation:

- **X1 (A) -- multi-target/workspace selection entry:** keep explicit static
  `[bundles.<id>]` members as the only multi-target selection mechanism; do not
  add CLI `--all`/multi-selector or implicit library-target discovery.
  "All workspace libraries" is expressed by an explicit bundle.
- **X2 (A) -- exported content scope:** export the complete set produced by the
  target's native install rules; do not add PolyOrch component/tag filtering in
  v1. Library-only export uses a project-level pure-library target or a future
  separate ruling.
- **X3 (C) -- `examples/dependencies` default posture:** add default install
  prefixes `dist/install/vcpkg_smoke` and `dist/install/conan_smoke` for both
  targets and add an explicit `isolated` bundle example for multi-target export;
  bundle install still requires explicit `--prefix`. This supersedes F3's
  default install-disabled posture and requires example README/tests/capability
  and log matrix/golden updates. Isolated layout is required because
  `examples/dependencies/vcpkg/LICENSE` and `conan/LICENSE` differ while both
  install `share/licenses/LICENSE`.
- **X4 (A) -- `dist` delivery:** keep directory-first managed install into
  `dist/install/...`; `pack` remains staging (not an archive); v1 adds no
  built-in tar/zip. Single-file archives use native tools/scripts (for example
  CPack/Meson/script) or a future separate ruling.

Status: **Task X3 implemented and verified locally 2026-12-28** (X1/X2/X4 remain
design boundaries with no code change). `examples/dependencies/polyorch.toml` now has
default `dist/install/<target>` prefixes and an explicit isolated
`bundle:dependencies`; `polyorch.lock` was regenerated; README/docs/evidence and
goldens updated; hermetic tests cover default prefixes, no-prefix repeat/modified/
`--replace`, explicit prefix override, locked-clean freshness, and isolated bundle
path/refusal/ledger/doctor behavior; N61/N62 red/green recorded. Real `pack`, default-
prefix installs, and bundle install passed manually on existing materialized state;
full `scripts/ci/test-deps-real.sh` was not run as one invocation. The walkthrough
recorded community evidence (CMake/Meson/Cargo/vcpkg live-web snippets, 2026-12-28) and
repo anchors in `docs/plans/install-lifecycle/PLAN.md` under "Install/Export Follow-up
Adjudications".

### D99 addendum 7: vcpkg SDK export metadata leak fixed and X3 verified (2026-12-28)

The TUI's real `vcpkg_smoke#pack` exposed `POLYORCH_ADAPTER_SDK_ABSOLUTE_PATH_LEAK` on
`.polyorch/build/vcpkg_smoke/release/install/deps/vcpkg/fmt/vcpkg/compiler-file-hash-cache.json`
(and `vcpkg/manifest-info.json`): SDK export copied the vcpkg binding root including
vcpkg's provider-local bookkeeping directory `vcpkg/`, which stores absolute compiler
and manifest paths. Fixed by adding top-level exclusion support to
`state_fs::copy_tree_excluding_top`, a provider export exclude helper
(`vcpkg` -> `["vcpkg"]`), and wiring SDK dependency export to skip provider-local
bookkeeping while keeping the consumer triplet payload (`x64-linux/...`) and the
fail-closed absolute-path leak scan unchanged. Fake vcpkg now writes leaky metadata in
the hermetic matrix test and asserts its exclusion; real `pack target:vcpkg_smoke` and
`pack target:conan_smoke` both passed. Verified with workspace tests 795 passed,
`example_log_matrix` 7 tests (51 execution + 21 capability + 7 failure cells),
`install_lifecycle` 8 tests, N61/N62 red/green, and real default-prefix/bundle installs
on existing materialized state; evidence updated in
`docs/governance/install-lifecycle-evidence.md`.

## D100: bindings example post-H1 dist-structure rulings implemented locally (2026-12-29, user-adjudicated one by one: 12/12)

Implemented all 12 follow-up rulings for `examples/bindings/` after the
dist-structure expert-panel review, preserving the H1/F1 baseline:
staging stays flat `dist/install/bindings/<target>/` with stable target ids while
`packaging/build_release.py` builds/verifies the release aggregate
`dist/release/bindings/<platform>/<version>/`; only `cpp_util` is core-free and
`c_binding`/`cpp_binding` carry the core runtime (custom/language/web/rust
staging carry member artifacts only, no `metadata/members.json`, complete web
static + `server.mjs`); C/C++ SDK CMake/ConfigVersion/pkg-config/SONAME/`$ORIGIN`
contract; CMake-only `sdk-manifest.json`; stripped/relative-RUNPATH binaries and
workspace-path leak scans; dedicated `clean-staging-root` command with legacy-only
scope, unknown/symlink fail-closed, TTY `[y/N]` default-No, TUI `staging.clean`
modal default-cancel, `--dry-run`, `--clear-stale-dist`, locked/frozen refusal,
and ordinary install legacy preflight (`POLYORCH_USAGE_STAGING_LEGACY_LAYOUT`);
additive read-only describe/TUI install metadata (`prefix`, `installMode`,
`destructiveReset`); per-ecosystem self-contained release packages (Python
platform wheel + sdist, C# nupkg with RID native, Node prebuild package, Rust
crate with `POLYORCH_CPP_UTIL_SDK`, Web static/server/bridge, SDK prefixes) plus
manifest/checksums/licenses/SBOM. Optional monolithic archive was not produced.

Verification: `cargo test --workspace --locked` 804 passed across 59 binaries;
`cargo clippy --workspace --all-targets --locked -- -D warnings` rc=0;
`bash scripts/ci/test-examples-real.sh bindings` 136 PASS / 0 FAIL / 0 BLOCKED;
`bash scripts/check.sh --strict` 38/38; diagnostics 148 codes; fixture and
release-builder self-tests pass; N84-N109 planted-defect red/green recorded.
Evidence: `docs/governance/bindings-example-evidence.md`; plan
`docs/plans/bindings-example/PLAN.md`. No commit/push/tag/release/remote CI claim.

## D101: parallel build resource model adjudications (2026-12-29, user-adjudicated one by one: 4/4)

User-adjudicated the proposed two-layer parallel build model one item at a time,
one at a time from the discussion of catkin/colcon/CMake/Ninja/Cargo/Bazel/Nx
practice:

1. **Default budget (A):** default parallel budget is `auto = max(1, floor(effective_cpus * 2 / 3))`
   (effective CPUs respect affinity/cgroup quota where available); explicit
   overrides remain allowed. Current default `--jobs 1` is superseded for the
   future parallel implementation.
2. **CLI semantics (A):** redefine `--jobs <N|auto>` as the whole-run total CPU
   job-slot budget and add `--workers <N|auto>` as the max concurrently active
   outer target/task wrappers (default `auto` = effective `jobs`, bounded by
   `jobs`). Workers do not consume leaf jobserver tokens; native tools share a
   FIFO jobserver, and non-cooperative adapters fall back conservatively
   (exclusive/fixed reservation). This is a pre-v0.1.0 semantic correction.
3. **Configuration and lock (A):** add typed `[parallel]` (`jobs`, `workers`;
   `"auto"` or bounded integers) to `polyorch.toml`, but exclude execution
   policy from the resolution config digest so changing parallelism does not
   stale `polyorch.lock`; CLI/env overrides remain higher priority. Keep the
   single project manifest.
4. **Memory depth (A):** v1 ships CPU 2/3 budget plus a lightweight memory
   admission guard before launching new outer work (reserve roughly 1/3 total
   memory or configured floor; inspect host available memory best-effort, no
   memory values in lock). Defer Linux cgroup v2 hard memory limits and
   per-action CPU/RAM resource weights/ledger to a later phase.

Open follow-ups before implementation: write the implementation plan with exact
memory guard reserve/OS probes, fixed per-target/action `jobs` override (deferred
until measured demand), and cgroup v2/resource-ledger scope. No code implemented
for this model yet; no commit/push/release claim.

### D101 addendum 1: parallel CLI/config/TUI follow-up adjudications (2026-12-29, user-adjudicated one by one: 4/4)

Follow-up walkthrough on the operational surface for D101; all four rulings
chosen **A**:

1. **Config/env surface:** `[parallel]` starts with only `jobs` and `workers`
   (`"auto"` or bounded integers); add environment overrides
   `POLYORCH_JOBS`/`POLYORCH_WORKERS`; precedence CLI > env > `[parallel]` >
   `auto`. Memory reserve remains an internal safe default and per-target
   `jobs` overrides stay deferred until measured demand.
2. **CLI display:** `plan`/`--dry-run --json` show deterministic parallel
   policy/source only; host-resolved effective jobs/workers, effective CPU
   count, memory reserve/guard state and source appear in human pre-run
   summary, `runStarted`/provenance and TUI. Host values never enter
   `planDigest` or lock. Invalid values and `workers > jobs` fail before run
   with exit 2 diagnostics, no silent fallback.
3. **TUI display:** a compact always-visible parallel status (responsive on
   narrow terminals), a Details explanation block (source, budget, CPU,
   memory reserve/guard, target exclusivity), and runtime-visible active
   workers/limit plus memory-wait reason. Reuse the same resolved data as CLI;
   do not display unmeasured leaf token counts.
4. **TUI control:** Action Palette entry `Parallel settings` (found via Ctrl-P
   search; no new single-letter shortcut to avoid collisions) opens a
   session-only modal for jobs/workers with resolved preview, validation
   errors, reset-to-inherited and Esc cancel. Applies only to subsequent
   runs in the current TUI session with source `session`; never writes
   `polyorch.toml`. TUI worker passes the session override as CLI
   `--jobs/--workers` arguments.

Open items: implementation not started; exact plan/event/provenance field
names, memory reserve default constant and per-platform available-memory
probes, per-target/action fixed `jobs` override, and cgroup v2/action resource
ledger remain to be specified before coding. No commit/push/release claim.

### D101 addendum 2: Pre-T4 memory guard defaults (2026-12-29, user-adjudicated 1/1)

User selected **A**: v1 memory admission reserve is
`max(512 MiB, floor(total_memory / 3))`; Linux reads `/proc/meminfo`
`MemTotal`/`MemAvailable`; if the Linux probe is unavailable or on
macOS/Windows, runtime reports `memoryGuard=unavailable` and runs CPU-only
without claiming memory protection. Memory observations never enter lock or
`planDigest`. This closes the Pre-T4 decision gate in
`docs/plans/parallel-build/PLAN.md`; cgroup v2 hard limits and per-action
resource weights/ledger remain deferred. No code implemented; no
commit/push/release claim.

### D101 addendum 3: parallel model implementation and real-tool rulings (2026-12-29)

Implemented the parallel resource model locally per D101: typed `[parallel]`
config excluded from resolution digest, `--jobs`/`--workers` + env precedence,
auto 2/3 effective CPU, separate outer worker/leaf jobserver accounting,
CMake/Cargo eligibility allowlist, FIFO fail-closed diagnostic
`POLYORCH_PLATFORM_JOBSERVER_UNAVAILABLE`, memory admission guard
(Linux `MemAvailable`, `max(512 MiB, total/3)`, unavailable elsewhere),
runtime `parallel` observations in `runStarted`/provenance/TUI, session-only
TUI `Parallel settings`, real tool smoke script + pinned Pixi tool fixture +
integration self-test + nightly job registration check, docs/tests/evidence.

Real-tool implementation rulings:
1. **Implicit jobserver slots:** GNU Make 4.4/Ninja 1.13 build tools each run
   one implicit job slot outside FIFO tokens. Seed FIFO tokens =
   `jobs - workers` when `jobs > workers`; `jobs == workers > 1` concurrent
   targets use fixed per-target level 1 (sequential single-node uses fixed
   `jobs`); `jobs=1` sequential fixed 1. Real smoke 11/11 PASS locally with
   Make 4.4.1/Ninja 1.13.2/CMake 4.5.1/Cargo 1.100.1; first run exposed the
   oversubscription red before this ruling (N115/N116/N124).
2. **Exec task contract:** preserved existing conflict-aware parallel task
   contract for declared-output `exec` tasks and pass jobserver env; child
   processes inside exec commands are not individually tokenized (honest v1
   limit).
3. **Remaining limits:** adapter-side runtime tool-version probe/fallback diagnostic
   and full independent N110-N127 mutation campaign remain open; subset
   (N110/N113/N114/N119/N127 + real N115/N116/N124) observed red/green.
   Evidence `docs/governance/parallel-build-evidence.md`. No commit/push/release.

## D102: AgentsKit submodule rebased on upstream main and marker ownership split (2026-12-29)

User adopted the rebase recommendation and authorized a manual push. Local
submodule `main` carried two RulesGate fixes (`a27213d`, `8002e14`) on old
base `833fc3b` while upstream `origin/main` had advanced 35 commits to
`649aecc` (upstream RulesGate still lacked the skip rules). Replayed both
fixes onto `649aecc` adapting the new RulesGate/remote tests:
`74eae8d` (hidden/vendor/nested repo dirs) and `bff8b60` (top-level tmp);
commit bodies added for upstream commit-lint; fast-forward pushed
`649aecc..bff8b60` to origin/main. Pin `bff8b60` is now fetchable;
`docs/governance/agentskit-status.json` updated (`pin_in_remote=true`,
empty `local_commits_not_on_remote`, historical carry policy superseded).

Upstream integration rulings:
1. **OpenCode v2 role cards:** upstream AgentsKit now renders native
   OpenCode 2.x permissions arrays and omits v1 `tools`/`permission` maps;
   regenerated the six `.opencode/agents/*.md` cards via sync and updated
   `scripts/agents/test_agents.py`.
2. **Root-doc marker ownership:** upstream now renders and drift-checks
   `agents-skills`/`agents-memory`/`agents-mcp`; its full skills table and
   memory excerpts made `AGENTS.md` 27,338 bytes (over C8 16 KiB cap). Split
   ownership: PolyOrch keeps compact `polyorch-skills`/`polyorch-memory`
   markers in `hubs-links.py`/`gate-memory-digest.sh`/conventions C7;
   AgentsKit owns only `agents-mcp`. Trimmed redundant D64/D65 notes from
   `AGENTS.md` to stay under C8 with the MCP guidance.
3. **Sync rewrite semantics:** `agents-cli.py sync` passes upstream
   `--force` to preserve the canonical full rewrite of unregistered host MCP
   entries; test fixture copies upstream `templates/`.
4. **C4 cache skip:** new AgentsKit sync materializes a localized usage
   report under git-ignored `.cache/agents-kit/`; added `.cache` to the C4
   scan skip set (with gate-i18n self-test) alongside existing generated
   `.polyorch`/`dist` caches.

Verification: AgentsKit governance gate tests 16 OK; full upstream suite
292 passed / 4 failed / 1 error / 2 skipped with environmental failures
(git 2.25 lacks `worktree list -z`; umask 0002 mode expectations; self-repo
dry-run mode drift reproduced on unmodified `origin/main` baseline), not
caused by the rebased rules. PolyOrch `agents-cli.py check`,
`agents-cli.py sync`, `test_agents.py` (20 tests), `gate-memory-digest.sh`,
`check-agentskit-boundary.py`, and `check.sh --strict` verified locally; no
GitHub-hosted CI or PolyOrch remote push claimed.

## D103: proactive memory MCP workflow, descriptor/env policy, recursive mirror, and adapted memory-curation (2026-12-30, plan-adjudicated 30/30)

Context: the basic-memory MCP was enabled but low-use/incomplete; the generated
`agents-memory` marker said "Propose durable memory; do not rewrite canonical files
directly", the mirror skipped `.agents/memorys/decisions/`, derived-memory gate coverage
and env/path isolation were missing, and memory-curation had no local activation row.

Decision (supersedes/amends D102's marker-ownership item only; old D entries stay
verbatim):
- Marker ownership: AgentsKit owns generated `agents-memory` and `agents-mcp` markers
  (EN + zh-CN); PolyOrch owns `polyorch-skills`/`polyorch-memory` and `.agents/targets.json`
  keeps `root_docs.managed=["memory","mcp"]`.
- Write scope (PolyOrch current basic-memory workflow): MCP is read-only search; write
  durable memory directly to canonical `.agents/memorys/**/*.md` via guarded edits;
  decisions/lessons append-only with supersedes/amends notes; secret precheck before
  writing; speculation stays in chat/plans; after edits run `sync` (recursive mirror)
  then explicit `memory-index` (`sync` never indexes). Upstream `sqlite-fts5`
  staging/`memory_propose` contract stays unchanged; `reme`/`sqlite-fts5` are
  unsupported/fail-closed in the PolyOrch descriptor pending a separate ruling.
- Milestone 2 implementation: upstream AgentsKit descriptor API + recursive mirror +
  quiet/local-only basic-memory env flags + marker wording + ADR-0058; PolyOrch single
  env policy (`scripts/agents/memory-env-policy.json`), Python descriptor/wrapper, exact
  literal allowlist/forced values, Pixi `task.env` + `scripts/agents/memory_task.py`
  subcommands, explicit long `--probe-mode --probe-root <dir>` launcher/wrapper channel,
  derived-memory two-way gate route, read-only freshness status, deterministic
  `test_memory_mcp.py` gate vs optional real probe, adapted `memory-curation` (source
  `tools/AgentsKit/.agents/skills/memory-curation/SKILL.md` commit `e786258`, MIT, same
  author; attribution + changes note in `THIRD_PARTY_NOTICES`), exact TRIGGERS row,
  budget/context regeneration, governance runbook, and evidence record.

Consequences / Status: implementation local-verified; upstream generic wrapper launcher
follow-up tracked (A20 C, including Windows isolation); new ADR allocation upstream
ADR-0058; `mcp usage` report algorithm caveats deferred in the memory plan open items;
no call-count CI gate. Evidence in `docs/governance/memory-mcp-proactive-evidence.md`
and `docs/governance/memory-mcp-runbook.md`.

## D104: local device lifecycle P1-P3 and TUI device UX implemented locally (2026-12-31)

Implemented the 22-ruling device lifecycle plan (`docs/plans/device-lifecycle/PLAN.md`) locally
without push/release: closed `[devices.<id>]` / `[targets.<id>.device]` config with artifact
mapping and `.app` bundle bounds; device model/diagnostics (DEVICE area, 176 codes total);
host-wide per-device flock lease and detached spawn; Android/iOS official-tool providers for
P1-P3 (`list/start/stop/install/run/stop-app/logs/uninstall/forward/create/delete/erase/pair/
connect`, pairing CLI-only with no code capture); `device` CLI + `doctor --devices`; run
records/NDJSON events using `ProvenanceBuilder` and schema-valid device/provenance/query
fixtures; TUI slices A-C (device exec/actions, Devices section and target Device Details,
session-only target-scoped device override, static compatibility chooser, refresh scoping,
confirm + revalidation + `--confirm`, disabled `device pair`, frozen/plain behavior); output
bounds/control escaping/registered-secret redaction; fake-tool/PTY coverage plus opt-in
real-device read-only lane (locally `BLOCKED`, no adb/xcrun).

Verification: `cargo test --workspace --locked` rc=0; `bash scripts/check.sh --strict`
`ok=38 skip=0 optional_skip=0 fail=0`; schema fixtures 91 with golden fresh; diagnostics 176.
Local commits `c3e191d`, `954fac8`, `dbb08ad`, `55ce2f4`. Remaining: real-device/Xcode host
execution, raw identity/state-transition fields in device provenance, residual P1-P3
hardening/tests.

## D105: AgentsKit absorption plan adjudicated and panel-reviewed (2026-12-31)

Adopted a single multi-phase plan `docs/plans/agentskit-absorption/PLAN.md` for
full absorption of PolyOrch agent-governance mechanisms into the `tools/AgentsKit`
submodule, leaving the host with data/policy and a thin forwarding entrypoint.
Two user-adjudicated rounds one by one: round 1 6/6 (mechanism-to-AgentsKit
boundary; read commands offline fail-closed and write/`--fetch` submodule init;
one plan multi-phase P1-P5 with per-item verification; risk-ascending phase order;
MCP lifecycle moved upstream with safety guardrails; per-item closed loop and
rollback), then a three-lens expert-panel review, round 2 8/8 remediation
(baseline file/leg/caller inventory; real-path pin check with staged-transport
and test-only override separation; `bootstrap.sh` untouched with write-command
init; P1 agents-side forwarding and CLI contract with MCP deferred to P5;
acceptance matrix + evidence file + negative proofs all phases; seven-step
loop with upstream authorization/push/pin/status ordering; P5 decomposition and
upstream capability baselines; per-item reference/doc/help updates and doc
gates). Two re-review rounds (r3, r4) closed prior blocking/high findings and
remaining gaps (P5 command parity incl. pins/sync/`--force`, offline launcher
default, `mcp usage -h` helper exception, P4 caller/test rewiring, launcher
materialization for initialized repos). Status: plan revised, not started; no
code, script, gate, or schema change; upstream/host push and item execution
still need explicit authorization and per-item pin bumps.

Consequences / Status: no implementation claim. Verification for this record:
plan/documentation checks (`check-docs-links`, `check-doc-recon`,
`check-promises`, `check-agents-links`, `check-conventions`) green; workspace
tests and `check.sh --strict` not run for this plan-only change.

## D106: AgentsKit absorption P1-P5 implemented locally (2026-12-31)

Completed the AgentsKit absorption plan (`docs/plans/agentskit-absorption/PLAN.md`)
P1-P5 locally: host agent governance now keeps data/policy and thin forwarding
(`scripts/agents/agents-cli.py`, `check-manifest.py`, `mcp-servers.json`,
`memory-env-policy.json`, materialized upstream launcher files and host tests);
mechanisms moved to AgentsKit (root docs/templates/decision archive, inventory/quota/
budget lint, memory freshness/env-policy/task wrapper/structured lint, MCP pin registry/
lifecycle/provisioning/offline launcher/probe/status/materialization). Host MCP commands
`./polyorch.sh mcp ...` forward through `agents-cli.py mcp` with read/write + `--fetch`
guard and frozen `mcp usage` contract; host `mcp_cli.py`, `mcp_probe.py`,
`mcp-launch.sh`, `mcp-serve.mjs`, `serena-launch.sh` and `agent_common.py` were retired;
memory command invokes upstream `memory_task`; serena task invokes serena directly;
upstream launchers materialize via `sync --launchers` (boundary gate allows recorded
generated outputs only).

Verification: `cargo test --workspace --locked` rc=0 (862 passed/0 failed/0 ignored);
`bash scripts/check.sh --strict` ok=38 skip=0 optional_skip=0 fail=0; sync idempotent;
check read-only; host tests test_agents 37, test_mcp_usage_cli 8, test_memory_mcp 11,
optional probe 2; upstream selected suites 89 OK + self-check; evidence in
`docs/governance/agentskit-absorption-evidence.md`.

Consequences / Status: local implementation complete; upstream submodule has 11 local
commits (pin `b8826d1`, `pin_in_remote=false`, carry policy approved) not pushed; upstream
push requires explicit authorization; no gate census change (38 legs).
