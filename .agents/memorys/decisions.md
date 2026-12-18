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
