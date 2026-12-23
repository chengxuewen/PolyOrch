# PolyOrch Next-Generation Architecture

| Field | Value |
|---|---|
| Status | Target architecture baseline; Phase 0a foundation landed on branch `next`, product implementation starts after G0b freeze |
| Date | 2026-12-18 (D65 revision 2026-12-21) |
| Decision basis | D56-D65; adjudications recorded in [WHITEPAPER.md](./WHITEPAPER.md) |
| Companions | [PLAN.md](./PLAN.md) (delivery plan), [DESIGN.md](./DESIGN.md) (detailed contracts), [WHITEPAPER.md](./WHITEPAPER.md) (history and adjudication record) |

> This document describes the next-generation replacement architecture. The root
> `docs/architecture.md` is the target architecture baseline for the replacement line
> (D63/D64). Branch `next` carries the Phase 0a foundation (Rust workspace skeleton,
> vendored QuickJS, draft contracts/schemas, CI lanes); old CMake product code lives only
> on the old line (D61/R1, LR2), and product phases start after G0b freeze.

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
| scheduler - platform sets - lock/frozen - events/diagnostics -     |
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
- Resolve environment/dependency providers, check the portable per-platform lockfile
  (D64 #1), and enforce `--locked` (lock immutable; locked provisioning allowed) and
  `--frozen` (locked plus PolyOrch performs no network/downloads/installations/lock or
  environment writes; all selected providers locked/verified; task outputs/logs/provenance
  writes allowed; `hermetic` reserved for future sandboxed execution, D64 #2).
- Plan, print, and execute commands through execution providers. v1 runs action nodes in
  deterministic topological order (one node at a time) while native tools keep their own
  internal parallelism; `plan`/`--dry-run` use only read-only probes and explicit configure
  is separate (D64 #2). Phase 2 adds opt-in `--jobs N` (default 1) with persistent token
  pool + GNU Make FIFO jobserver + bounded-adapter capability (else exclusive/serialized),
  output/resource-lock serialization, `exclusive`, fail-fast/`--keep-going`, timeout/
  cancellation (process group + subreaper + optional cgroup), fixed 0-3 exit/status matrix,
  workspace single-writer lock and private per-run dirs; cross-task event order is not
  promised deterministic (D64 #9).
- Stream structured events, diagnostics, and artifact records with stable JSON schemas;
  exit codes are fixed (`0` success, `1` task/build failure, `2` config/lock/tool
  validation, `3` explicit capability SKIP). Diagnostic codes are immutable
  `POLYORCH_<AREA>_<SLUG>` strings governed by `schemas/diagnostics.json` with a CI
  registry gate; four machine contracts carry independent integer schema versions and
  evolve additively within a major version (D61/R5).
- Record provenance/artifacts in a dedicated versioned schema with canonical tree SHA-256
  computed by the core (sorted paths/types/exec bit/content/symlink target, no timestamps/
  owner), secret names only and honest best-effort streaming literal redaction; release
  guard requires exact git porcelain-v2 cleanliness at start/end, tracked config/lock/
  scripts, no dev overrides and matching lock; local provenance is not signed (D64 #10).
  `plan`/`--dry-run` never executes; `explain`/`dependents` cover graph/planning/blocking/
  reverse-dependency views, not cache misses in v1 (D62/S2/S6, D64 #13).
- Execute built-in atomic tasks `copy`/`link` and embedded official Bellard QuickJS
  2026-06-04 JS script tasks via a single operation registry (TOML task, leaf CLI, JS host
  binding/`.d.ts`); packaging/archives remain native-tool/graph-task responsibilities;
  copy/link/host fs primitives use an fd-relative confinement layer (openat2/dirfd
  fallback; reject special/multi-link files; atomic replace only file/symlink/empty dir;
  non-empty dir fails); JS host API (`polyorch.fs` read workspace/write declared outputs +
  read-only task context) exposes no shell/std/os/bytecode, relative workspace-only ES
  modules, fixed clock/random/TZ, default limits (60 s/256 MiB/1 MiB stack/16 MiB buffer),
  generated `.d.ts`; runner is resource/fault isolation, not a security sandbox; notices/
  updates/fuzz+ASan policy owned (D64 #6/#7/#8). No external Python/Node/Lua runtime.
- Keep explicit EnvironmentProvider toolchain resolution and host-first discovery; Phase 2
  managed tool store is narrow (`pixi`, optional `uv`) with explicit install/digest and
  frozen verify-only; no implicit adapter default discovery, `mode` selector, external
  tool-manager delegation, or toolchain bundling in v1 (D61/R2, D62/S2/S5).
- Validate optional structured platform prerequisites (libc family, glibc/libstdc++
  symbol-version floors, optional kernel/distro/macOS/MSVC constraints) before execution/
  import in Phase 2c/3; platform IDs remain canonical `os-arch`; Linux checks use glibc
  tuple comparison, GLIBCXX/CXXABI symbol families, static/musl rules and explicit
  diagnostics; unknown platform id = 2, valid-unsupported capability no task run = 3,
  prerequisite unmet = 2 (D62/S4, D64 #9).
- Branch/line governance (D61/R1, D64 #13): replacement work lives on a long-lived branch
  `next` (LR1); old CMake line maintenance-only until the v0.1.0 cutover plus the ruled 90-day post-release window (LR2);
  Phase 0 splits 0a decisions/basis -> 0b schema-freeze gate; Phase 1 splits 1a core slice
  -> 1b release/adoption; Phase 2 splits 2a-1 protocol/fixtures -> 2a-2 providers/store/
  parallel/attestations/exporters; Phase 3 triggers have documented opt-in metrics and
  benchmark protocol. Contributor onboarding on the new line is the single repo-root
  `bootstrap.sh` (v1 Linux x64; `-h`/`--help`, A+ consent-based system compiler install
  or `--install-compiler`, `--no-install-compiler`, invocation-scoped `--mirror cn`,
  existing `CC`/virtual-env reuse; `rust-toolchain.toml`/`Cargo.lock`; no default
  Zig/Pixi/Nix; old governance bootstrap not carried) (D65); this is repository dev
  tooling, not a runtime feature or an exception to D62/S5 or `--frozen`.

### 2.2 Extension faces (four, orthogonal)

1. **BuildAdapter**: discovers targets and tasks from native manifests and invokes native
   build tools with a normative capability card (`readonly_probe`, `probe_requires_
   configure`, `supports_job_hint`, cancel/events/contribution/output declarations) and
   `probe_readonly`/`probe_configure`/`graph`/`plan`/`build`/`test`/`pack`/`clean`/`run`/
   `artifacts`. CMake enforces out-of-tree build root, native preset/target selector and
   explicit File API configure; Cargo supports package/profile/features native selectors,
   locked/offline flags, JSON message diagnostics/artifacts; process manifests reuse task
   schema. Coupled suites own internal dependencies/locks; not forced through external
   `DependencyProvider` (D64 #5).
2. **Toolchain/EnvironmentProvider**: supplies build tools, toolchains, project
   interpreters, environment packages. v1 binding `[env.<id>] provider = "pixi"` with
   typed `manifest`/`lockfile`/`environment` fields, or explicit `system` (`locked: false`,
   non-hermetic, rejected under frozen); no provider lists or silent fallback. Pixi
   materializeLocked under `--locked` (`pixi install --locked`), verifyLocked only under
   `--frozen` (never Pixi `--frozen` as freshness check replacement) (D64 #5/#2). PolyOrch
   orchestration scripts use embedded QuickJS, not provider-resolved interpreter. Provider
   tool binaries (`pixi`, `uv`, `cmake`, `cargo`, `docker`, `podman`) are never bundled;
   v1 host PATH discovery records path/version; Phase 2 adds narrow managed store (`pixi`,
   optional `uv` only; explicit install, pinned catalog URL+SHA-256, atomic locked cache,
   verify-only frozen). Portable lock stores logical tool identity; host path/digest in
   local state/provenance (D64 #1). Plugin binaries are not managed. No mode selector,
   implicit adapter dispatch, rustup/mise/proto delegation or toolchain Bundle (D62/S5).
3. **DependencyProvider**: supplies orthogonal external dependencies (vcpkg/Conan
   Phase 2a-2; Xrepo only on recorded real demand in Phase 2b). Providers return typed namespaced contributions
   (env deltas/toolchain file/prefix/lock identity) consumed by adapter capabilities with
   deterministic conflict diagnostics; native manifests/locks remain authoritative (D64
   #3). Artifacts are handed off via canonical `artifact:<target>/<artifact-id>` locator
   and explicit consumer binding; no implicit path guessing/interpolation (D64 #3).
4. **ExecutionProvider**: controls where commands run (host v1; Docker/Podman Phase 2a-2
   with digest/image/UID/mount/network/platform). Container image packaging is a separate
   artifact task; built-in copy/link/host fs primitives always execute on host workspace,
   container commands see the workspace via mount (D64 #3).

First-party implementations are compiled Rust traits inside the core. Third-party
extensions are external processes speaking the normative four-face JSON-RPC 2.0 over
stdio protocol (newline-delimited, initialize/initialized/shutdown/exit, capability
negotiation, methods for adapter/env/dep/exec, `$/event` notifications with requestId,
`$/cancelRequest` response/race rules, no batch/reverse requests, fixed error/diagnostic
mapping, limits; D64 #12), configured only via `[plugins.<id>]` with explicit command/clean
env/secrets allowlist, lock/provenance identity + local digest verification, trust equal
to project code (no host sandbox), core revalidates metadata/recomputes digests; protocol
frozen only after four-face fake fixtures/negative tests pass. Xmake/Xrepo contribute
design lessons only; not embedded. Language is target metadata, not an extension point.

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
sets (`[platform_sets.<id>]`), named `env`/`deps`/`exec` provider bindings (directly on
targets/tasks or via `[defaults]`), and task wiring/gates. No implicit filename/platform-to-provider matching;
unresolved or ambiguous bindings fail validation. Native manifests remain authoritative
for project-internal dependencies/locks; cross-target edges are explicit typed `needs` and
adapter probe/graph facts do not auto-infer cross-target edges (D62/S6). Canonical
platform IDs (for example `linux-x64`) map to Rust triples, Pixi subdirs, and native
platform names; optional structured prerequisites (libc/glibc/libstdc++/kernel/distro/
macOS/MSVC minimums) sit beside the ID, never inside it (D62/S4). Compiler flags,
dependency versions, link options, and test/build semantics stay in native manifests.
Configuration is static TOML with named `platform_sets` expansion (no matrix/template
expressions; D64 #4) and exported JSON Schema; no `[workspace] members`, singular
`[target.*]`, untyped mixed `deps`, target `outputs`, or condition/interpolation evaluator
is added in v1 (D62/S6, D64 #4). Dynamic discovery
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

Illustrative only; the full closed schema is in [DESIGN.md](./DESIGN.md) §3. v1 uses
`[platform_sets.<id>]`, single-provider bindings, typed task kinds, no free-form `metadata`
or matrix/template language (D64 #4).

```toml
[workspace]
name = "acme"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"
platform_set = "linux"

[platform_sets.linux]
platforms = ["linux-x64"]

[targets.cpp_core]
adapter = "cmake"
manifest = "native/CMakePresets.json"
preset = "release"

[targets.host]
adapter = "cargo"
manifest = "crates/host/Cargo.toml"
package = "host"
profile = "release"
needs = ["target:cpp_core"]

[env.dev]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[exec.host]
provider = "host"

[tasks.copy_web_assets]
kind = "copy"
from = ["frontend/dist/"]
to = "out/www/"

[tasks.gen_bindings]
kind = "exec"
script = "tools/gen_bindings.js"
runtime = "js"
inputs = ["idl/"]
outputs = ["generated/"]
limits = { time = "60s", memory = "256MiB", stack = "1MiB" }
needs = ["target:cpp_core#build"]

[tasks.link_lib]
kind = "link"
mode = "symlink"
from = "build/libcpp_core.so.1"
to = "out/lib/libcpp_core.so"
needs = ["target:cpp_core#build"]

[tasks.release_ready]
kind = "group"
needs = ["target:host#test", "task:gen_bindings"]
```

Future-phase targets/providers/plugins (`python`, `node`, `vcpkg`, `[plugins.*]`) are
marked illustrative and rejected until their phase lands; all v1 examples validate.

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
require a macOS host); `platform_sets` expansion is static; runtime capability checks produce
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

### 4.3 Lock and locked/frozen semantics (D64 #1/#2)

`polyorch.lock` records portable resolution only per platform: schemaVersion,
informational `generatedBy` (CLI/adapter package versions excluded from identity),
explicit input digests (`polyorch.toml`, task scripts, adapter native manifest/lock
identities), platform-keyed slices with target graph digest, adapter contract ids,
provider lock identities/lock digests, logical tool identities (`name/version/source`;
managed digest pinned by catalog), environment snapshot/`locked` status, concrete QuickJS
version `2026-06-04` + snapshot digest, artifact plan (no output content digests). Host
paths/executable digests live in `.polyorch/local-state.json`/provenance; host A lock
validates on host B path; CLI/adapter patch upgrades do not churn identity; resolution/
semantic changes bump schemaVersion. JCS canonical comparison is reformat-invariant.

Three tiers: locked resolution; PolyOrch-managed no-network/no-install/no-lock-write;
future sandboxed hermetic only. `--locked` never writes lock, may materialize locked
environment through provider (`materializeLocked`; Pixi `--locked`); no implicit tool
downloads; provider selection cannot silently change (`system` only if already selected,
recorded non-hermetic). `--frozen` implies locked plus no PolyOrch network/download/
install/environment/lock writes; `verifyLocked` only; system/non-hermetic rejected; dev
overrides rejected; outputs/logs/provenance writes allowed; host execution is not claimed
OS-hermetic (Cargo `--locked --offline`, CMake explicit configure/no auto-fetch caveat,
never map to Pixi `--frozen`). `plan`/`--dry-run` use only read-only probes; configure is
explicit (D64 #2).

### 4.4 Provenance (D64 #10)

Dedicated `provenance.schema.json` with own schemaVersion, written by core in private
per-run dir (`.polyorch/runs/<run-id>/`, 0700; files 0600). Canonical tree SHA-256:
workspace-relative UTF-8 byte-sorted entries, type file/dir/symlink, executable bit only,
file content digest, symlink target bytes; no timestamps/owner/xattr/ACL; special/
multi-link files rejected. Core computes inputs/outputs digests before/after tasks and
recomputes adapter/plugin-reported metadata (untrusted). Records PolyOrch/QuickJS version,
schema/protocol versions, commit/dirty/dev|release|unverified marker, target/task/adapter/
plugin, command/cwd, toolchain/interpreter, structured platform prerequisites, environment
snapshot digest, script path/digest, input/output digests, gate/test results, secret names
only, classification core/plugin. Secrets redacted best-effort streaming literal in
textual logs/events/diagnostics before persistence; encoded/binary/artifact leaks not
guaranteed (documented). Release guard exact git porcelain-v2 clean check start/end plus
tracked config/lock/scripts/no dev overrides/lock match; local provenance not signed;
signature attestations Phase 2a-2. Artifact content digests/prerequisites live here/
`artifacts --json`, never in lock.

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
      --frozen requires locked/verified state already present (no host OS-hermetic claim;
      system/non-hermetic rejected)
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

## 6. External Protocol and Machine Interface (D64 #11/#12)

Phase 1 keeps internal Rust seam + fake in-process fixtures; external process protocol is
a Phase 2a-1 deliverable gated by the normative spec in DESIGN §6 and passing four-face
fake external plugin/negative fixtures. External plugins use JSON-RPC 2.0 over stdio,
newline-delimited UTF-8, stdout protocol-only, stderr logs, batch rejected, reverse
requests forbidden (notifications allowed), initialize/initialized/shutdown/exit with
supported protocol versions/capability card negotiation, four-face methods
(`adapter/*`, `env/*`, `dep/*`, `exec/*`), `$/event` notifications with requestId
correlated into internal plugin-reported records with per-client `seq` (authoritative
NDJSON/global seq emitted only by the core event sink when plugin task dispatch lands),
`$/cancelRequest` (cancelled request still responds once; races/late cancel rules; kills
child tree), fixed application error codes + `error.data` diagnostic/pluginCode mapping,
bounded 16 MiB line/event-buffer/stderr/timeouts/backpressure/crash/EOF handling. Plugins
configured only via `[plugins.<id>]` (explicit
command array no shell/PATH/download, clean env, explicit pass_env/secrets); lock/
provenance logical identity + local executable digest verification; trust equal to
project code (no host sandbox); plugin metadata untrusted and core recomputes digests/
owns authoritative events/diagnostics/exit. The CLI machine surface has four versioned
contracts (config `schema`, lock `schemaVersion`, machine interface query/event/diagnostic
`schemaVersion`, provenance/artifact `schemaVersion`), fixed schema files, unified
selectors/commands/flags (incl. `init`, `doctor`, `dependents`, `clean`, `env install`,
leaf `fs`, `--verbose`), query single JSON even on failure, execution NDJSON always ending
`runFinished`, diagnostics object/registry with `help`, and 0-3 exit/status matrix
(DESIGN §7). DAP/LSP/BSP/BEP/MCP inform patterns only; MCP adapter comes after Phase 2a-2
contract stability (MCP 2a-2, TUI 2b, IDE 2c; D80 landed the full-screen TUI thin frontend and D81 adds the unified Workspace Outline, mouse/scrollbars, and Action Palette with `--plain` fallback), Web deferred.

## 7. Security and Trust Boundaries (D64)

- No implicit code execution during resolution/installation under `--frozen`; tasks,
  adapters, external plugins are code-execution boundaries shown by `plan`/`--dry-run`
  (which only use read-only probes; configure is explicit).
- Embedded JS scripts run in self-spawned same-binary QuickJS 2026-06-04 runner subprocess
  with limits/time/instruction-tick/memory/stack/cancellation and workspace-only module
  loader; host API is workspace read + declared-output writes + read-only task context;
  no shell/child-process/network bindings, no std/os modules, no bytecode; deterministic
  default clock/random/TZ; runner is resource/fault isolation, not an OS sandbox; secrets
  via explicit allowlist with honest best-effort streaming textual literal redaction
  (encoded/binary/task-written artifacts not guaranteed); rotate on suspected leak.
- Filesystem ops (copy/link/host fs primitives/archive extraction) use fd-relative
  confinement (openat2/dirfd fallback), reject special/multi-link files, symlink/glob/
  metadata rules, atomic replace only file/symlink/empty dir, non-empty dir fails; tool
  store/wrapper extract allowlist regular files/dirs only into private 0700 temp then
  atomic move, cache 0700, verify digests before use; workspace single-writer lock
  protects concurrent mutating invocations; per-run state private 0600 logs.
- PATH/environment injection explicit and logged; no silent fallback; provider selection
  explicit (no system substitution locked/frozen); cross-target edges explicit typed refs
  with fixed verb/artifact grammar; provider contributions conflict-diagnosed; artifact
  handoff explicit binding (no interpolation).
- External plugins: explicit `[plugins.<id>]` command/clean env/pass_env/secrets allowlist;
  no implicit PATH/download; lock/provenance logical id + local executable digest
  verification; trust equal to project scripts (full user privileges, network/files not
  restricted in v1); core revalidates metadata/recomputes digests/owns authoritative
  events, diagnostics, exit; protocol error data maps to registry codes with pluginCode
  preserved; four-face fixtures gate exposure.
- Tool provider executables (`pixi`, `uv`, `cmake`, `cargo`, `docker`, `podman`) never
  bundled; host-first discovery recorded; managed store narrow Phase 2a-2 (pixi/optional
  uv, explicit, pinned catalog, frozen verify-only); plugin binaries excluded from managed
  store. Platform prerequisite checks (glibc tuple, GLIBCXX/CXXABI families, static/musl,
  kernel/distro, ELF e_machine/class) before execution/import are diagnostics, not
  authenticity.
- v1 release SHA-256 integrity-only not publisher authentication; QuickJS vendored MIT
  license/notices in releases, pinned snapshot, update/CVE/fuzz/ASan policy owned; old-
  glibc smoke unconditional pinned image; dev override files/CLI/env rejected under
  locked/frozen and release guard checks exact git porcelain-v2 cleanliness/tracked
  config-lock-scripts/lock match; dirty/unverified cannot release; local provenance not
  signed. Phase 2a-2 enables GitHub Immutable Releases + Artifact Attestations (OIDC/
  Sigstore SLSA Build L2, offline verify, wrapper optional verify/print), cosign/minisign
  only non-GitHub/offline need; channels one at a time on demand with documented owner/
  credentials/rollback; SBOM/mirrors Phase 3 trigger.

## 8. Related Documents

- [WHITEPAPER.md](./WHITEPAPER.md): history, rationales, adjudication records D56-D65.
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
