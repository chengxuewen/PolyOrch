# PolyOrch Next-Generation Architecture

| Field | Value |
|---|---|
| Status | Target architecture for the replacement implementation; proposal, not implemented |
| Date | 2026-12-18 (D62 revision 2026-12-21) |
| Decision basis | D56, D57, D58, D60, D61, D62; adjudications recorded in [WHITEPAPER.md](./WHITEPAPER.md) |
| Companions | [PLAN.md](./PLAN.md) (delivery plan), [DESIGN.md](./DESIGN.md) (detailed contracts), [WHITEPAPER.md](./WHITEPAPER.md) (history and adjudication record) |

> This document describes the next-generation replacement architecture. It does not replace
> the current `docs/architecture.md` baseline for the shipped CMake helper surface; that
> baseline remains authoritative for the code currently on disk until the new implementation
> lands on its own development branch (Adjudication 3).

## 1. Position and Principles

PolyOrch is a workspace build orchestration layer and control plane for multi-language,
multi-platform, multi-architecture projects. It does not compile code, does not replace
CMake/Cargo/Ninja/Gradle/dotnet/pnpm/uv/Flutter/Colcon, and does not replace
Pixi/conda/vcpkg/Conan/Docker/Podman or package managers. It manages how tools are
connected, combined, executed, and traced.

The next-generation CLI (`polyorch`) is a direct replacement on a new branch: no
compatibility layer over the old CMake helper surface and no sunk-cost carry-over.
Existing six invariants remain in force:

1. Pin everything that affects build results in the repository.
2. Bridges discover, derive, and forward; they never transcribe native configuration.
3. Native build tools and manifests remain the single authority for their projects.
4. Zero intrusion into bridged project directories.
5. Optional missing pieces degrade with an explicit message; suspicious toolchain origins
   fail hard; capability gaps produce explicit SKIP or failure, never silent green.
6. PolyOrch does not reimplement build engines, package managers, or container engines.

Additional approved principles: unified entry not unified engine; unified contract not
unified toolchain; static parseable configuration first; machine-readable output first;
adapter process isolation (first-party in-process, third-party external); orthogonal
environment/dependency/execution providers; release and development states separated;
artifact traceability; no rebuilding infrastructure before real scale.

## 2. System Overview

```text
+---------------------------------------------------------------------+
| Client layer: polyorch CLI / TUI / VS Code / Web / AI (MCP)         |
+----------------------------------+----------------------------------+
                                   | JSON API, schema, events
+----------------------------------v----------------------------------+
| PolyOrch core (single Rust binary)                                  |
| manifest/schema - workspace model - target graph - action planner   |
| scheduler - platform matrix - lock/frozen - events/diagnostics -    |
| gates - provenance - atomic ops (copy/link) - embedded QuickJS JS   |
+----+------------------+------------------+------------------+-------+
     | first-party Rust traits; third-party = external process JSON-RPC 2.0/stdio
     v                  v                  v                  v
+-------------+  +-------------+  +-------------+  +-------------+
| BuildAdapter|  | EnvProvider |  | DepProvider |  | ExecProvider|
| how to build|  | toolchains  |  | external    |  | where it    |
|             |  | interpreters|  | deps        |  | runs        |
+------+------+  +------+------+  +------+------+  +------+------+
       |                |                |                |
+------v----------------v----------------v----------------v----------+
| Native tools and manifests (sole configuration truth)               |
| CMakeLists/Cargo.toml/pyproject/package.json/csproj/gradle/...     |
| vcpkg.json/conan.lock/uv.lock/pnpm-lock/packages.lock.json/...     |
+----------------------------------+----------------------------------+
                                   v
+---------------------------------------------------------------------+
| Artifacts + provenance: files/images, tool versions, env summary,   |
| command, input/output digests, dev(dirty)/release origin            |
+---------------------------------------------------------------------+
```

### 2.1 Core responsibilities

- Parse `polyorch.toml` and validate against the versioned JSON schema.
- Merge adapter-probed native facts into a language-neutral workspace model.
- Build the target graph (components/edges/artifacts) and per-invocation action graph.
- Resolve environment/dependency providers, check the lockfile, and enforce `--locked`
  (lock immutable; locked provisioning allowed) and `--frozen` (locked plus no network,
  downloads, installation, or environment writes; hermetic only).
- Plan, print, and execute commands through execution providers. v1 runs action nodes in
  deterministic topological order (one node at a time) while native tools keep their own
  internal parallelism; Phase 2 adds opt-in `--jobs N` multi-node parallelism with
  deterministic queueing, output-conflict serialization/exclusive tasks, fail-fast/
  keep-going cancellation and per-task isolated output, without changing event/JSON
  contracts (D61/R4).
- Stream structured events, diagnostics, and artifact records with stable JSON schemas;
  exit codes are fixed (`0` success, `1` task/build failure, `2` config/lock/tool
  validation, `3` explicit capability SKIP). Diagnostic codes are immutable
  `POLYORCH_<AREA>_<SLUG>` strings governed by `schemas/diagnostics.json` with a CI
  registry gate; four machine contracts carry independent integer schema versions and
  evolve additively within a major version (D61/R5).
- Record provenance (including script digests/engine version, platform prerequisites,
  secret names only) and expose graph/plan/explain/doctor/artifacts views;
  `plan`/`--dry-run` shows resolved plans without executing; `why`/`explain` cover graph/
  planning/blocking reasons, not task-result cache misses in v1 (D62/S2/S6).
- Execute built-in atomic tasks `copy`/`link` and embedded QuickJS JS script tasks via a
  single operation registry (TOML task, leaf CLI, JS host binding); packaging/archives
  remain native-tool/graph-task responsibilities; JS script runner is a self-spawned
  same-binary isolated subprocess with workspace-confined host bindings and resource
  limits (D62/S1/S6). No external Python/Node/Lua orchestration runtime is bundled or
  required.
- Keep explicit EnvironmentProvider toolchain resolution and host-first discovery; Phase 2
  managed tool store is narrow (`pixi`, optional `uv`) with explicit install/digest and
  frozen verify-only; no implicit adapter default discovery, `mode` selector, external
  tool-manager delegation, or toolchain bundling in v1 (D61/R2, D62/S2/S5).
- Validate optional structured platform prerequisites (libc family, glibc/libstdc++
  minimums, optional kernel/distro/macOS/MSVC constraints) before execution/import in
  Phase 2c/3; platform IDs remain canonical `os-arch`; Linux binary checks use glibc tuple
  comparison, libstdc++ symbol versions, static/musl rules, and explicit diagnostics
  (D62/S4).
- Branch/line governance (D61/R1): replacement work lives on a long-lived branch (working
  name `next`); old CMake line stays maintenance-only until v0.1.0 cutover/archival.

### 2.2 Extension faces (four, orthogonal)

1. **BuildAdapter**: discovers targets and tasks from native manifests and invokes native
   build tools (`probe`, `graph`, `plan`, `build`, `test`, `pack`, `clean`, `artifacts`).
   Coupled suites (Cargo, dotnet/NuGet, pnpm/npm workspaces, Flutter/pub, Gradle/Maven,
   Python PEP 517 frontends) own their native dependency resolution and lockfiles inside
   the adapter; they are not forced through an external `DependencyProvider`.
2. **Toolchain/EnvironmentProvider**: supplies build tools, toolchains, project
   interpreters, and environment packages (Pixi in v1; explicit `system` fallback marks
   `hermetic: false`; conda/SDKs later). PolyOrch orchestration scripts use the embedded
   QuickJS engine, not a provider-resolved interpreter (D62/S1); Python/Lua project
   runtimes may still be provided for native adapter builds/packaging. PATH/environment
   injection is explicit and recorded (D51 injection-contract lesson). Provider tool
   binaries (`pixi`, `uv`, `cmake`, `cargo`, `docker`, `podman`) are never bundled; v1
   discovers host PATH and records path/version, Phase 2 adds an explicit `polyorch tool
   install <name>@<version>` managed store with a narrow built-in pinned catalog (`pixi`,
   optional `uv` only; version/platform -> official URL + SHA-256, mirror must match
   digest, no online `latest`, no implicit downloads; atomic locked cache; `tool
   list|verify|remove`). Lock records `source(managed|host)/path/digest` including host
   executable digest; `--frozen` verifies digest and requires locked tool/environment state
   already present and hermetic; compilers/container engines/plugin binaries are not
   installed by the managed store. No `mode = auto|managed|system|path`, no implicit
   adapter-default discovery, no core delegation to rustup/mise/proto, and no toolchain
   Bundle in v1 (D62/S2/S5).
3. **DependencyProvider**: supplies orthogonal external dependencies (vcpkg, Conan,
   rosdep, system; optional Xrepo later) without copying dependency configuration into
   `polyorch.toml`. Native manifests/locks remain authoritative.
4. **ExecutionProvider**: controls where commands run (host, Docker/Podman later; remote
   later). Container image packaging is a separate target/artifact, not the same capability
   as executing commands inside a container.

First-party implementations are compiled Rust traits inside the core. Third-party
extensions are external processes speaking JSON-RPC 2.0 over stdio (newline-delimited
JSON; details in [DESIGN.md](./DESIGN.md)). Xmake/Xrepo contribute design lessons (rule/task/
package/repository separation, multi-source integration) only; Lua/Xmake/Xrepo are not
embedded into the core. Language is target metadata, not an extension point.

### 2.3 Composition model

Each target has one primary `BuildAdapter`. Cross-language composition uses artifact edges:
for example a CMake library artifact consumed by a Python wheel packaging target, a Cargo
`cdylib` consumed by a Node native addon target, frontend `dist/` consumed by an image
target, or Colcon `install/` consumed by a downstream target. The core sees only uniform
target/edge/task/artifact/environment objects.

## 3. Configuration, Tasks, and Scripts

### 3.1 Authority boundary

`polyorch.toml` declares orchestration and connection facts only: workspace metadata,
target-to-native-project mapping, adapter choice, typed `needs` references, platform
matrix, named `env`/`deps`/`exec` provider bindings (directly on targets/tasks or via
`[defaults]`), and task wiring/gates. No implicit filename/platform-to-provider matching;
unresolved or ambiguous bindings fail validation. Native manifests remain authoritative
for project-internal dependencies/locks; cross-target edges are explicit typed `needs` and
adapter probe/graph facts do not auto-infer cross-target edges (D62/S6). Canonical
platform IDs (for example `linux-x64`) map to Rust triples, Pixi subdirs, and native
platform names; optional structured prerequisites (libc/glibc/libstdc++/kernel/distro/
macOS/MSVC minimums) sit beside the ID, never inside it (D62/S4). Compiler flags,
dependency versions, link options, and test/build semantics stay in native manifests.
Configuration is static TOML with deterministic matrix/template expansion and exported JSON
Schema; no `[workspace] members`, singular `[target.*]`, untyped mixed `deps`, target
`outputs`, or condition/interpolation evaluator is added in v1 (D62/S6). Dynamic discovery
comes from adapter `probe`/`graph` JSON, cached and auditable. Exact schema/ref grammar is
in [DESIGN.md](./DESIGN.md) §3.

### 3.2 Tasks and occasional extensions

Native tasks are preferred (`cargo test`, `dotnet test`, package scripts, CMake targets,
`colcon test`). Extra operations are explicit task nodes on the graph, never implicit
global hooks:

- `copy`: built-in deterministic action; workspace-relative paths only (no absolute/`..`
  escape), symbolic links not followed by default and out-of-workspace links rejected,
  destination conflict fails unless `replace = true` (atomic replace), executable bits
  preserved while setuid/setgid are stripped, outputs must stay under declared paths;
- `link` (D62/S1): built-in filesystem symlink/hardlink task (not compiler/linker);
  workspace-confined source/destination/target, hardlinks same-filesystem only, atomic
  replace option, permission/cross-device failures stable and never silently downgraded
  to copy;
- `exec`: either a command argument array (no implicit shell/`$` expansion) or a
  workspace-relative script file plus `runtime = "js"` (embedded QuickJS) and optional
  literal `args`; `cwd` stays inside the workspace; default environment is
  provider-injected minimal platform variables plus literal `env`; host variables only
  via `pass_env`, secrets only via `secrets` (missing fails; names recorded, values
  redacted everywhere); precedence `task.env` > `secrets`/`pass_env` > provider env >
  platform defaults; multi-line shell text is not embedded in TOML;
- `native`: alias/forwarding to an adapter task or native verb;
- packaging/archive formats and compiler/linker steps are not built-in tasks: adapters
  (`pack`/`install`) or `exec` command tasks invoke native tools/packagers; JS scripts
  generate layouts/manifests via workspace-confined host fs bindings.

Single operation registry (D62/S1): each built-in atomic operation (starting with
`fs.copy`/`fs.link`) has one Rust implementation and schema, exposed uniformly as a TOML
task, leaf CLI command (`polyorch fs copy`/`polyorch fs link`), and embedded JS host
binding (`polyorch.fs.*`, generated `.d.ts`); no duplicate PolyOrch-maintained script
library. JS host bindings are workspace-confined fs/task context only in v1 and expose no
arbitrary shell/child-process API. Scripts run in a self-spawned same-binary isolated
runner subprocess with captured logs/exit, cancellation/process-tree cleanup, and
time/instruction/memory limits; host scripts are not claimed as an OS-level sandbox
(container execution is a Phase 2 ExecutionProvider).

Release guard: provenance records task kind, script path+digest, embedded QuickJS/PolyOrch
version, artifact platform prerequisites, environment summary, and secret names only;
dirty sources or locked/frozen dev overrides never produce release markers; custom tasks
participate in release only as committed config/lock.

Script runtime policy (D62/S1, supersedes the script-runtime parts of D58): the single v1
orchestration script stack is embedded QuickJS (vendored C/FFI, statically linked into the
PolyOrch binary, pinned version; C compiler required only to build PolyOrch, not to run
releases). No external Python/Node/Lua runtime is bundled or required for PolyOrch
orchestration scripts; Boa is rejected as an experimental engine; Starlark remains
config-macro backlog only; Pkl/CUE/Jsonnet/Nix are not adopted. Native ecosystem scripts
(`build.rs`, CMake, package.json scripts, project Python tools) remain owned/executed by
native tools, not PolyOrch's script layer. `--frozen` needs no script interpreter
download. Missing native toolchains still fail hard; capability gaps may SKIP only by
explicit rules. Shell commands are limited to platform-specific/container `exec` command
tasks, not multi-line TOML shell or an embedded JS host binding.

### 3.3 Config sketch

Illustrative only; the full schema is in [DESIGN.md](./DESIGN.md):

```toml
[workspace]
name = "acme"
schema = 1

[defaults]
env = "dev"
exec = "host"

[targets.cpp_core]
adapter = "cmake"
manifest = "native/CMakePresets.json"
preset = "release"
deps = "cpp"
platforms = ["linux-x64"]

[targets.py_client]
adapter = "python"
manifest = "python/pyproject.toml"
needs = ["target:cpp_core"]

[targets.host]
adapter = "cargo"
manifest = "crates/host/Cargo.toml"
needs = ["target:cpp_core"]

[targets.web]
adapter = "node"
manifest = "web/package.json"

[env.dev]
providers = ["pixi"]

[deps.cpp]
providers = ["vcpkg"]

[exec.host]
provider = "host"

[matrix.default]
platforms = ["linux-x64"]

[tasks.copy_web_assets]
kind = "copy"
from = ["web/dist/"]
to = "out/www/"
needs = ["target:web#build"]

[tasks.gen_bindings]
kind = "exec"
script = "tools/gen_bindings.js"
runtime = "js"
env = "dev"
inputs = ["idl/"]
outputs = ["generated/"]
needs = ["target:cpp_core#build"]

[tasks.link_lib]
kind = "link"
mode = "symlink"
from = "build/libcpp_core.so.1"
to = "out/lib/libcpp_core.so"
needs = ["target:cpp_core#build"]
platforms = ["linux-x64"]
```

Illustrative across phases; v1 implements Cargo/CMake/process adapters, Pixi/`system` env,
host exec, built-in copy/link operations, and embedded QuickJS JS scripts.

## 4. Environment, Platform, and Lock Model

### 4.1 Platforms

Canonical platform IDs are short `os-arch` names (`linux-x64`, `linux-arm64`,
`macos-x64`, `macos-arm64`, `windows-x64`, `android-arm64`, `ios-arm64`) mapped at adapter/
provider boundaries to Rust triples, Pixi subdirs, and native platform names (table in
DESIGN §3.1). libc/ABI/runtime minimums are optional **structured prerequisites** beside
the ID, not part of the ID: `libc: glibc|musl|static`, `glibc_min`, `libstdcxx_min`,
optional `linux_kernel_min`, optional `distro_constraint` (default None), later
`macos_min_version`/`msvc_runtime_min`; distribution names never enter platform IDs
(D62/S4). Targets declare `platforms` and `requires_host` (for example iOS/macOS builds
require a macOS host); matrix expansion is static; runtime capability checks produce
explicit SKIP (exit 3) or failure with diagnostics. v1 ships and validates `linux-x64`
only; macOS, Windows, and other architectures are added only with real CI matrix
verification (D61/R6 order; no loongarch64/riscv64 claims without CI).

Linux binary compatibility: dynamic glibc artifacts require host glibc and compare
`(host major, minor) >= required` (PEP 600 semantics); C++ dynamic artifacts check host
`libstdc++.so.6` for required highest `GLIBCXX_*`/`CXXABI_*` symbol versions instead of
guessing from GCC version; static artifacts skip libc checks; dynamic musl requires musl;
optional kernel/distro constraints are checked via host probe/os-release. Prerequisites
may be explicitly declared or derived by ELF inspection (`PT_INTERP`, `DT_NEEDED`,
`.gnu.version_r`); explicit values may raise but not lower derived requirements. Failures
occur before execution/import with a stable PLATFORM-domain diagnostic (Phase 2c/3
enforcement; release/artifact metadata records the measured build baseline; no glibc
bundling).

### 4.2 Environments

Environment providers resolve build toolchains/project interpreters and environment
packages; dependency providers resolve external packages; execution providers wrap the
command process. Providers are composed orthogonally: a Pixi environment can execute on
the host or inside a locked container, and C/C++ dependencies from vcpkg/Conan can be
consumed under that environment without mutating each other's files. In v1,
EnvironmentProvider is Pixi only (plus explicit `system` fallback if selected);
vcpkg/Conan/Docker/Podman are v2 built-in providers on the same contracts unless scope is
reopened by explicit ruling. Provider tools are host-first: v1 discovers PATH and records
path/version; Phase 2 managed store is narrow (`pixi`, optional `uv`; explicit
`polyorch tool install <name>@<version>`, pinned version+checksum, verify-only frozen); no
`mode` selector, implicit adapter-default discovery, external tool-manager delegation, or
toolchain Bundle is added (D61/R2, D62/S5). PolyOrch orchestration scripts use embedded
QuickJS, not an external provider-resolved script interpreter (D62/S1).

### 4.3 Lock and locked/frozen semantics

`polyorch.lock` records resolution and plan only: schema/version, selected
adapter/provider versions and protocol versions, platform matrix expansion, canonical
target graph digest, paths/content hashes of native lockfiles, environment snapshots
(provider lock hash, toolchain/interpreter versions, image digest when applicable), tool
paths/versions, and artifact **plan** (IDs/kinds/selectors, never artifact content
digests). It must not duplicate every package version into a second package lock or hold
build output hashes. Providers without a native lock must emit a verifiable snapshot
digest or be marked `non-hermetic`. Canonical hashing uses RFC 8785 JCS semantics; lock
comparison is canonical/reformat-invariant.

Modes: default resolves and may settle the lock and materialize environments;
`--locked` asserts the lock is unchanged (no lock writes) but may materialize missing
environments/download locked packages through providers; explicit `system`/non-hermetic
is allowed and marked `hermetic: false`. `--frozen` means locked + no network/downloads/
installation/environment writes + hermetic-only; missing tools/interpreters/environments
or non-hermetic state fail hard. Dev overrides are rejected under both `--locked` and
`--frozen`.

### 4.4 Provenance

Every artifact record contains: PolyOrch version (including embedded QuickJS engine
version)/protocol version, source commit and dirty state (dev vs release marker),
target/adapter identity, task kind, script path/digest, resolved command and cwd,
toolchain and interpreter version/path/provider, structured platform prerequisites
(libc/glibc/libstdc++/optional kernel/distro/macOS/MSVC), environment snapshot digest,
input/output digests, secret names only (never values), and test/gate outcome. Artifact
content digests and prerequisite metadata live here/`artifacts --json` (and future Bundle
manifests), not in the lock. Release artifacts must not originate from dirty sources or
local dev overrides.

## 5. Operation Flow

```text
polyorch.toml (connections)           native manifests/locks (truth)
          |                                      |
          +------------------+-------------------+
                             v
  (1) BuildAdapter.probe: native project/preset/graph metadata
                             v
  (2) Core merges target graph (dependency + artifact edges, platform expansion)
                             v
  (3) Resolve EnvironmentProvider/DepProvider; check lock per mode:
      default may update; --locked never writes lock but may provision env;
      --frozen requires locked+hermetic state already present
                             v
  (4) Build action plan; plan/--dry-run/doctor/explain inspect commands, bindings,
      cwd, redacted env names, and reasons without executing
                             v
  (5) v1 sequential deterministic topological execution (native tools keep internal
      parallelism; Phase 2 adds --jobs N). ExecProvider runs commands via
      BuildAdapters; NDJSON events: progress/log/diagnostic/artifact/taskFinished/
      runFinished; exit codes 0/1/2/3 fixed
                             v
  (6) Artifacts + provenance recorded (digests/script hashes/redacted secrets);
      lock identity written only in default mode
```

## 6. External Protocol and Machine Interface

Phase 1 keeps only an internal adapter/provider seam plus fake-adapter contract fixtures;
external process protocol is a Phase 2 deliverable gated by a frozen protocol spec and
passing contract tests. External adapters/providers use JSON-RPC 2.0 over stdio,
newline-delimited messages (UTF-8; stdout protocol-only, logs stderr; batch rejected).
`initialize` negotiates protocol version/capabilities; incompatible versions error and
terminate. `probe`/`graph`/`plan`/`run`/`artifacts` plus doctor/clean/explain are
capability-gated; events carry monotonic sequence and task id; cancellation is an explicit
PolyOrch `$/cancelRequest` notification (cancelled requests must still respond); reverse
requests are forbidden in protocol v1; message size/timeouts/process crash/EOF handling,
bounded backpressure, `shutdown`→`exit`, and JSON-RPC-standard plus application error
code ranges are specified in DESIGN §6. DAP, LSP, BSP, BEP, and MCP inform patterns only.
The CLI supports stable JSON (single document for queries, NDJSON events for execution),
diagnostics, logs to files, fixed exit codes 0/1/2/3, `schema --json`, leaf `fs` ops
(`polyorch fs copy`/`polyorch fs link`), and a thin MCP adapter over the same API. v1
delivers only CLI/JSON/events; TUI is a Phase 2 thin client after contract stability (no
parallel/cache/Bundle views before those features exist), MCP is prioritized over a
dedicated IDE plugin, IDE stays a thin CLI/JSON adapter (no DAP), and Web is deferred
(future `polyorch serve` defaults to loopback/read-only with token/auth for writes).
Clients never manage core subprocesses or credentials (D62/S3).

## 7. Security and Trust Boundaries

- No implicit code execution during resolution/installation in `--frozen` mode; tasks and
  adapters are code-execution boundaries and are shown by `plan`/`--dry-run`.
- Embedded JS scripts run in a self-spawned same-binary isolated runner subprocess with
  resource/time/instruction/memory limits and process-tree cancellation; their host API is
  workspace-confined fs/task context only (no arbitrary shell/child-process binding in
  v1); host scripts are not claimed as an OS-level sandbox, while Phase 2 Docker/Podman
  ExecutionProvider can supply isolation. Script engine/version/license/SBOM updates are
  part of PolyOrch release security maintenance (D62/S1).
- External scripts/providers operate inside resolved environments; host env and secrets
  are opt-in allowlists (`pass_env`/`secrets`), values are redacted everywhere, copies
  and links stay inside the workspace with safe symlink/hardlink/overwrite rules.
- PATH/environment injection is explicit and logged; no silent fallback to ambient tools;
  cross-target graph edges are explicit typed refs, not inferred from manifests (D62/S6).
- Tool provider executables (`pixi`, `uv`, `cmake`, `cargo`, `docker`, `podman`) are
  discovered/pinned or reported missing; they are not bundled into the PolyOrch binary.
  Platform prerequisite checks (glibc/libstdc++/libc/kernel/distro/MSVC/macOS) run before
  execution/import and do not claim security authenticity (D62/S4).
- v1 release SHA-256 is integrity only and explicitly not publisher authentication; dev
  override files/CLI/env are rejected under `--locked`/`--frozen`. Phase 2 enables GitHub
  Immutable Releases + Artifact Attestations (OIDC/Sigstore SLSA Build L2; optional wrapper
  verification/offline bundle instructions) and adds channels one at a time on real
  demand after v1 Releases (Docker digest image, Homebrew own tap, Scoop/winget,
  Pixi/conda-forge, apt/deb, cargo/npm/PyPI wrappers), each with documented maintainer/
  credential ownership, least privilege, clean-tag automation and rollback. cosign/
  minisign self-managed keys, SBOM, and offline mirrors are trigger-based later items
  (D61/R3/R6).

## 8. Related Documents

- [WHITEPAPER.md](./WHITEPAPER.md): history, rationales, adjudication records D56-D62.
- [DESIGN.md](./DESIGN.md): schemas, contracts, protocol, CLI, tests, release design, and
  C2 evidence notes.
- [PLAN.md](./PLAN.md): phases, work breakdown, acceptance criteria, risks, open items.

## 9. Evidence Notes (C2)

External facts summarized above (platform/toolchain behavior, provider versions, protocol
precedents, task/script practices including embedded QuickJS and alternative script
engines, cache/Bundle/client patterns, Linux binary compatibility prerequisites,
dependency authority, checksum/attestation limits, managed-tool/release channel patterns,
diagnostics/schema evolution, parallel/output practices, branch/rewrite discussions) are
sourced in [DESIGN.md](./DESIGN.md) §11 and the whitepaper adjudication record; citations
are dated 2026-12-18 and 2026-12-21. Ecosystem-specific claims for adapters not yet
implemented (Flutter, Android/iOS/Xcode, Colcon, LuaRocks, Docker/Podman details) remain
design assumptions/TBD until each adapter/provider phase verifies primary sources.
