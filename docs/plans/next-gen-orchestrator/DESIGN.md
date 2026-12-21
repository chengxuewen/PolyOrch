# PolyOrch Next-Generation Detailed Design

| Field | Value |
|---|---|
| Status | Implementation design for the replacement line; proposal, not implemented |
| Date | 2026-12-18 (D62 revision 2026-12-21) |
| Basis | D56-D62; [ARCHITECTURE.md](./ARCHITECTURE.md), [PLAN.md](./PLAN.md), [WHITEPAPER.md](./WHITEPAPER.md) |

This document defines the concrete contracts to implement. Normative keywords (MUST,
SHOULD, MAY) describe requirements for the new implementation; nothing here is implemented
on the current branch. External claims are cited inline or in the Evidence Notes (C2)
section at the end.

## 1. Proposed Implementation Layout

The new development line is a standalone Rust workspace; the old CMake helper surface is
not carried as a compatibility layer. Final repository topology is an open item in
[PLAN.md](./PLAN.md); the proposed layout is:

```text
Cargo.toml                       # workspace; license = "MIT OR Apache-2.0"
LICENSE-APACHE / LICENSE-MIT
crates/
  polyorch-cli/                  # binary entry point, CLI/JSON/events/exit codes
  polyorch-core/                 # model, graph, planner, scheduler, operations, provenance
  polyorch-config/               # polyorch.toml parser + JSON schema export
  polyorch-lock/                 # lockfile schema, canonical digest, locked/frozen checks
  polyorch-script/               # embedded QuickJS engine, JS host API, isolated runner
  polyorch-adapters/             # built-in cargo, cmake, process adapters
  polyorch-providers/            # built-in pixi env provider (v1); later providers
schemas/
  polyorch.schema.json
  polyorch-lock.schema.json
  events.schema.json
  diagnostics.schema.json
tests/
  contract/                      # fake adapter/provider contract fixtures
  fixtures/                      # CMake + Cargo + Pixi + embedded JS script workspaces
  negative/                      # locked/frozen drift, missing tools, invalid config, dirty
tools/                           # task glue JS/ES modules (embedded QuickJS; no bundled Python)
.github/workflows/               # CI and release (Linux x64 first; C compiler for vendored QuickJS)
```

The core is a single Rust binary with an embedded, statically linked QuickJS engine for
JS script tasks (D62/S1). No external Python/Lua/Node runtime is bundled or required for
PolyOrch orchestration scripts; native toolchains and project dependencies still come from
the selected EnvironmentProvider (Pixi in v1) or host. Building PolyOrch from source
requires a C compiler for vendored QuickJS; release binaries are self-contained.

## 2. Data Model

Core language-neutral types (JSON-serializable; field names stable once schema v1 ships):

- `Workspace`: `name`, `schema` (integer), `polyorch` (semver requirement), optional
  `version`; loaded from `polyorch.toml`.
- `Target`: `id`, `adapter` (primary BuildAdapter id), `manifest` path, optional
  `preset`/`kind`, `env`/`exec`/`deps` binding ids, `needs` (typed refs), optional
  `platforms`, `metadata`. No compiler flags or dependency versions.
- `Edge`: `from`, `to`, kind (`build`, `runtime`, `test`, `tool`, `artifact`), optional
  artifact selector.
- `Artifact`: `id` (`target:group/name`), `kind` (binary/library/wheel/dist/image/...),
  path or coordinates, media type, digest (recorded in provenance/artifacts output, not in
  the lock), origin target/command, optional structured platform prerequisites (D62/S4).
- `Platform`: canonical `os-arch` plus optional libc/triple/ABI and structured
  prerequisites (libc family, glibc/libstdc++/kernel minimums, optional distro constraint,
  macOS/MSVC minimums); target `requires_host` and provider capability records.
- `EnvironmentSnapshot`: provider identities, resolved toolchain/interpreter paths and
  versions, provider lock hashes, optional image digest, `hermetic: bool`.
- `Task`: `id`, kind (`native`, `copy`, `link`, `exec`), typed `needs`, platform filter,
  `inputs`/`outputs`, `cwd`, literal `env`, `pass_env`, `secrets`, script/runtime or
  command array (optional literal `args` for scripts), optional `env`/`exec` binding
  overrides. Script tasks require `runtime = "js"` (embedded QuickJS) in v1.
- `Operation`: one Rust implementation + schema per built-in atomic operation (for
  example `fs.copy`, `fs.link`), uniformly exposed as TOML task, leaf CLI command, and JS
  host binding (D62/S1).
- `ProvenanceRecord`: PolyOrch version (including embedded QuickJS version), schema/
  protocol versions, commit + dirty state, `dev|release` origin marker, target/adapter,
  command/cwd, toolchain/interpreter, artifact platform prerequisites, environment
  snapshot digest, script path/digest, inputs/outputs digests, gate/test results, secret
  names only (never values).

Language identifiers/language lists are target metadata for UI/filtering only; behavior is
driven by the primary adapter and capability flags. A target has one primary adapter;
multi-tool pipelines are connected by artifact edges.

## 3. `polyorch.toml` Schema v1 (Draft)

Top-level tables: `[workspace]`, `[defaults]` (optional), `[targets.<id>]`, `[env.<id>]`,
`[deps.<id>]`, `[exec.<id>]`, `[matrix.<id>]`, `[tasks.<id>]`. Rejection rules: unknown
keys, absolute paths, build flags/dependency versions/commands embedded in non-task
tables, more than one primary adapter, duplicate ids, unknown refs, and cycles MUST fail
validation with stable diagnostics. Configuration is static TOML with deterministic
matrix/template expansion only: v1 has no `[workspace] members`, singular `[target.*]`,
untyped mixed `deps` lists, target-level `outputs`, or TOML condition/variable
interpolation (D62/S6); native manifests own project-internal dependencies, while
cross-target edges are explicit typed `needs`.

### 3.1 Bindings, platforms, and references (D60/A3)

- `[env.<id>]` is an EnvironmentProvider binding (`providers = [...]`; in v1 only Pixi
  plus explicit `system` fallback; later conda/SDK providers).
- `[deps.<id>]` is an optional DependencyProvider binding (v2 vcpkg/Conan/rosdep etc.).
- `[exec.<id>]` is an ExecutionProvider binding (`host` in v1; docker/podman later).
- Targets MUST resolve `env` and `exec` explicitly from their own fields or from
  `[defaults]`; ambiguity/missing binding is a validation error. `deps` is optional and
  only applies when a target declares it. No implicit filename/platform matching.
- `[defaults]` may declare named defaults: `env = "dev"`, `exec = "host"`, optional
  `deps = "cpp"`. Explicit target/task fields override defaults.
- Canonical platform IDs are used in config/lock; adapters translate at tool boundaries:

| Canonical ID | Rust triple (examples) | Pixi subdir | CMake system/proc |
|---|---|---|---|
| `linux-x64` | `x86_64-unknown-linux-gnu` | `linux-64` | `Linux` / `x86_64` |
| `linux-arm64` | `aarch64-unknown-linux-gnu` | `linux-aarch64` | `Linux` / `aarch64` |
| `macos-x64` | `x86_64-apple-darwin` | `osx-64` | `Darwin` / `x86_64` |
| `macos-arm64` | `aarch64-apple-darwin` | `osx-arm64` | `Darwin` / `arm64` |
| `windows-x64` | `x86_64-pc-windows-msvc` | `win-64` | `Windows` / `AMD64` |
| `android-arm64` | `aarch64-linux-android` | `android-aarch64` (when available) | Android NDK triple |
| `ios-arm64` | `aarch64-apple-ios` | n/a | Xcode SDK |

Only `linux-x64` is required in v1; others are added only with CI validation.

- Typed `needs` grammar: `target:<id>` (target dependency), `target:<id>#<verb>`
  (adapter verb/task on that target), `task:<id>` (workspace task), and
  `artifact:<target>/<artifact-id>` (explicit artifact edge). Unknown refs, duplicate
  definitions, and cycles MUST fail; `polyorch describe`/`plan` prints resolved bindings.
  Adapters may probe native facts (for example CMake File API, `cargo metadata`) but MUST
  NOT auto-infer cross-target edges from manifests into the core graph (D62/S6).
- Optional structured platform prerequisites (D62/S4) sit beside the canonical ID, not
  inside it: `libc: "glibc" | "musl" | "static"`, `glibc_min`, `libstdcxx_min` (symbol
  version such as `GLIBCXX_3.4.19`), optional `linux_kernel_min`, optional
  `distro_constraint` (default None; matched against host os-release), and later
  `macos_min_version`/`msvc_runtime_min`. Fields are additive optional schema; `distro`
  names and libc variants never change platform IDs. Linux checks compare
  `(host glibc major, minor) >= required` (PEP 600 semantics), verify host
  `libstdc++.so.6` has required `GLIBCXX_*`/`CXXABI_*` symbol versions, skip libc checks
  for static artifacts, require explicit matching libc for dynamic musl, run optional
  kernel/distro checks, and fail before execution/import with a stable PLATFORM-domain
  diagnostic. Values can be declared explicitly or derived from ELF inspection
  (`PT_INTERP`, `DT_NEEDED`, `.gnu.version_r`); explicit declarations may raise but not
  lower detected requirements. Enforcement/probing lands in Phase 2c/3; v1 validates only
  `linux-x64` and records release/artifact baseline prerequisites (details in §4.2/§8).

### 3.2 Example

This example is illustrative and spans future phases; v1 implements Cargo, CMake, process
adapters, Pixi/`system` env, host exec, built-in copy/link, and embedded QuickJS JS
scripts.

```toml
[workspace]
name = "acme"
schema = 1
polyorch = ">=0.1,<0.2"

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
platforms = ["linux-x64"]

[targets.host]
adapter = "cargo"
manifest = "crates/host/Cargo.toml"
needs = ["target:cpp_core"]

[targets.web]
adapter = "node"
manifest = "web/package.json"
platforms = ["linux-x64"]

[targets.gen]
adapter = "process"
manifest = "tools/gen.toml"
platforms = ["linux-x64"]

[env.dev]
providers = ["pixi"]

[deps.cpp]
providers = ["vcpkg"]             # v2 scope unless reopened

[exec.host]
provider = "host"

[matrix.default]
platforms = ["linux-x64"]

[tasks.copy_web_assets]
kind = "copy"
from = ["web/dist/"]
to = "out/www/"
exclude = ["**/*.map"]
needs = ["target:web#build"]
platforms = ["linux-x64"]

[tasks.link_engine_lib]
kind = "link"
mode = "symlink"
from = "build/libengine.so.1"
to = "out/lib/libengine.so"
needs = ["target:cpp_core#build"]
platforms = ["linux-x64"]

[tasks.gen_bindings]
kind = "exec"
script = "tools/gen_bindings.js"
runtime = "js"
env = "dev"
cwd = "."
inputs = ["idl/**/*.idl"]
outputs = ["generated/"]
needs = ["target:cpp_core#build"]
platforms = ["linux-x64"]

[tasks.check_manifest]
kind = "exec"
command = ["cargo", "run", "--bin", "check-manifest"]
cwd = "tools/check"
env = "dev"

[tasks.release_check]
needs = ["target:host#test", "task:gen_bindings", "task:copy_web_assets", "task:link_engine_lib"]
```

### 3.3 Task and script rules (D60/A4, D62/S1/S4)

- `native` aliases forward to adapter/native verbs; no duplicated build semantics.
- `copy`: source/destination MUST be workspace-relative; absolute paths and `..` escaping
  the workspace are rejected at validation; symbolic links are not followed by default and
  links pointing outside the workspace fail validation; destination conflict fails unless
  `replace = true`, which writes a temporary path and atomically replaces; executable bits
  are preserved, setuid/setgid bits stripped; outputs MUST remain under declared
  `outputs`; glob/exclude semantics are documented in the schema. Use native install/stage
  when the build tool owns output staging.
- `link` (D62/S1): built-in filesystem link task (distinct from compiler/linker steps),
  `mode = "symlink" | "hardlink"`, `from`/`to`, optional `replace`. Source/destination
  are workspace-relative; symlink targets must stay inside the workspace; hardlinks must
  be inside the workspace and on the same filesystem; `replace` uses atomic
  temp-and-rename; missing permissions (for example Windows symlink privilege) or
  cross-device hardlinks fail with stable diagnostics and never degrade silently to copy;
  outputs stay under declared paths; dry-run shows the planned link.
- `exec`: `command` is an argument array with no implicit shell expansion; `script` is a
  workspace-relative file plus `runtime = "js"` (embedded QuickJS; never an absolute
  interpreter path) and optional literal `args` array with no `$`/glob expansion; `cwd`
  MUST stay inside the workspace. No multi-line shell text in TOML; platform-specific
  shell commands are external files or `exec` command arrays with explicit platform
  filters. Native tools/packagers run as adapter actions or `exec` command tasks; no
  archive/package format is built into core.
- **Built-in operation registry (D62/S1):** every built-in atomic operation (start with
  `fs.copy` and `fs.link`) has one Rust implementation/schema/diagnostics and is exposed
  uniformly as TOML task (`kind = "copy" | "link"`), leaf CLI command (`polyorch fs copy`,
  `polyorch fs link`), and embedded JS host binding (`polyorch.fs.copy`,
  `polyorch.fs.link`, generated `.d.ts`). No PolyOrch-maintained Python/JS copy/link
  wrapper library or duplicate implementation is created; tests run the same cases through
  all entry points.
- **Embedded JS script runtime (D62/S1, supersedes the script-runtime parts of D58):**
  QuickJS is vendored and statically linked into the PolyOrch binary; the version is
  pinned with PolyOrch and reported in provenance. Script tasks are JS/ES modules
  (`.js`/`.mjs`, explicit `runtime = "js"`), executed in a self-spawned same-binary
  isolated runner subprocess: parent passes workspace root/task inputs/limits, captures
  stdout/stderr/logs/exit, maps nonzero exit to task failure, enforces
  time/instruction/memory limits, and kills the process tree on cancellation. `--frozen`
  needs no external script interpreter download; no external Python/Lua/Node interpreter
  is a core script runtime; Starlark remains backlog-only for future config macros;
  Boa is rejected as an experimental engine. JS host surface is workspace-confined fs/task
  context only in v1, with no arbitrary shell/child-process binding; secret values are
  never exposed except through the task secret allowlist, and host scripts are not
  claimed as an OS-level sandbox (container execution is a Phase 2 ExecutionProvider).
- Environment (`exec`): default environment is provider-injected minimal platform
  variables + task literal `env`; host variables are inherited only via explicit
  `pass_env = ["NAME"]`; secrets only via explicit `secrets = ["NAME"]` (missing secret
  fails; values are redacted from logs/events/provenance; names may be recorded). No
  `$VAR` expansion in task fields. Fixed precedence: `task.env` > `secrets`/`pass_env` >
  provider env > minimal platform defaults.
- No implicit global hooks in v1; extra actions attach through typed `needs`/artifact
  edges. Native ecosystem hooks remain in native files.
- `inputs`/`outputs` are declared for audit/provenance and future caching; v1 does not
  promise task-result caching or `explain_cache_miss`; `why`/`explain` cover graph/
  dependency/planning/blocking reasons only.
- Release guard: every artifact records task kind, script path + content digest, embedded
  script engine/PolyOrch version, environment summary, and platform prerequisites; dirty
  sources or local dev overrides MUST NOT produce release markers; secrets values never
  enter provenance; custom tasks participate in release only as committed config/lock (no
  local override).

## 4. Lockfile, Canonicalization, and Locked/Frozen Modes (D60/A1-A2, A5)

### 4.1 Lock content

`polyorch.lock` is deterministic canonical JSON (pretty-printed) recording resolution and
plan only; it MUST NOT contain artifact content digests (those belong to provenance and
`polyorch artifacts --json`):

```json
{
  "schemaVersion": 1,
  "polyorch": "0.1.0",
  "workspaceDigest": "sha256:...",
  "targetGraph": {
    "digest": "sha256:...",
    "targets": ["cpp_core", "py_client", "host"]
  },
  "platforms": ["linux-x64"],
  "adapters": [
    {"id": "cmake", "version": "0.1.0", "protocol": "builtin-1"}
  ],
  "providers": {
    "env": [
      {"id": "pixi", "version": "0.1.0", "lockPath": "pixi.lock", "lockDigest": "sha256:...", "hermetic": true}
    ],
    "deps": [],
    "exec": [{"id": "host"}]
  },
  "tools": [
    {"name": "pixi", "version": "0.87.0", "source": "host", "path": "/usr/bin/pixi"}
  ],
  "nativeLocks": [
    {"target": "host", "path": "crates/host/Cargo.lock", "digest": "sha256:..."}
  ],
  "environment": {
    "scriptEngine": {"name": "quickjs", "embedded": true, "version": "pinned-with-polyorch"},
    "hermetic": true,
    "snapshotDigest": "sha256:..."
  },
  "artifactPlan": [
    {"id": "host:bin/host", "kind": "binary", "target": "host"}
  ]
}
```

Actual output digests/provenance are emitted by builds/artifacts (for example
`.polyorch/artifacts.json` or `polyorch artifacts --json`); lock never stores them.
Canonical hashing/digest semantics follow RFC 8785 JCS (source: RFC 8785, 2026-12-18);
comparison for `--locked`/`--frozen` uses the canonical identity/digest of the parsed lock
plus native lock/environment identities, so whitespace-only reformatting does not fail.

### 4.2 Modes (Adjudication 1/A, 5/A)

- **default**: probes inputs, resolves providers/adapters, writes updated lock atomically,
  and may materialize environments (for example Pixi installs from `pixi.lock`).
- **`--locked`**: asserts the lock matches manifest/inputs/native locks/resolution; MUST NOT
  modify the lock; MAY materialize missing environments/download locked packages through
  providers; explicit `system`/non-hermetic providers are allowed but recorded as
  `hermetic: false`. No implicit tool-binary download.
- **`--frozen`**: implies locked behavior PLUS no network access, no downloads, no
  environment/tool installation or writes, and requires the lock to be hermetic; tools,
  interpreters, and environments MUST already be present at the locked path/version.
  Missing or non-hermetic state is a hard failure before task execution. No dev overrides.
  The embedded QuickJS engine is part of the PolyOrch binary, so `--frozen` needs no
  downloaded script interpreter; platform prerequisites are validated against the host
  before execution/import (D62/S1/S4).
- Tool discovery order (v1): explicit config/path (normal/`--locked` only, recorded) →
  managed tool store (Phase 2, only via explicit `polyorch tool install` with pinned
  version+checksum, never implicit) → host PATH (record path/version, mark host-provided).
  Provider binaries are never bundled; `--frozen` accepts only already-present locked
  tool versions. The managed store is narrow (D61/R2): initially `pixi` and optionally
  `uv` only; compilers/build tools/package managers/container engines/plugin binaries are
  not installed by it (`cmake`/`cargo`/etc. come from EnvProvider/Pixi env or system;
  Docker/Podman engines are OS-managed; third-party plugin executables follow their own
  distribution/path config). A catalog shipped with each PolyOrch release pins
  name+exact version+platform -> official upstream URL + SHA-256 (future known
  attestation optional); only explicit `polyorch tool install <name>@<version>` is
  supported, no online `latest` resolution; mirror/proxy base URL overrides are allowed
  only if the artifact matches the same built-in digest. Store path follows platform
  cache conventions (for example `~/.cache/polyorch/tools/<name>/<version>/<platform>/`);
  install downloads to a temporary path, verifies digest, then atomically extracts/moves
  under a file lock; `polyorch tool list|verify|remove` are provided; no background
  auto-update. Explicit install is allowed only in non-`--frozen` management commands;
  build commands never auto-install tools (including `--locked`); lock records
  `name/version/source(managed|host)/path/digest` (host tools also record executable
  digest); `--frozen` verifies digest and requires exact locked tools present, never
  installs. D62/S5 keeps this explicit binding and host-first order: no
  `mode = auto|managed|system|path`, no implicit adapter-default discovery, no core
  delegation to rustup/mise/proto, and no managed compiler/container-engine/plugin
  catalog or toolchain Bundle; external managers may be used inside a project
  environment/provider implementation, never as hidden core resolution.

Resolution algorithm:
1. Parse/validate manifest against JSON Schema; fail with stable config diagnostics.
2. Probe selected adapters/providers (pure discovery; no mutation under `--frozen`).
3. Build canonical target graph/platform expansion; compute digests with canonical JSON.
4. Collect native lock paths/digests or provider snapshot digests; mark missing/non-lock
   providers as non-hermetic.
5. Under default, write lock atomically; under `--locked`/`--frozen`, compare canonical
   identity to committed lock and fail on mismatch without modifying files.
6. Under `--locked` (not `--frozen`), materialize environments through providers as
   needed; under `--frozen`, require them pre-provisioned.
7. Artifact output digests/provenance are written only by actual builds; dirty sources
   produce dev provenance and MUST NOT be labeled release.

## 5. Built-in Extension Contracts

### 5.1 BuildAdapter (Rust trait; first-party)

Required operations: `probe`, `graph`, `plan`, `build`, `test`, `pack`, `clean`,
`artifacts` (capability-gated where not applicable). Capability record:

```rust
struct AdapterCapabilities {
    owns_dependencies: bool,
    verbs: Vec<Verb>,          // build, test, pack, clean, run...
    event_schema: String,
    config_schema_hint: Option<String>,
}
```

- **CMake adapter**: reads `CMakePresets.json` / CMake File API / `compile_commands.json`
  when available; discovers targets, presets, tests, install surface, and C/C++
  compilation metadata; invokes native CMake/build tool through core; never writes into
  bridged source directories. CMake itself keeps its native parallelism (source:
  cmake(1) `--parallel`, 2026-12-18).
- **Cargo adapter**: reads `cargo metadata` and lockfile identity; invokes native cargo
  verbs; reports targets/artifacts; `owns_dependencies = true` (Cargo owns Cargo.toml and
  Cargo.lock); Cargo keeps native `-j` parallelism (source: Cargo Book `cargo-build`,
  2026-12-18).
- **Process adapter**: explicit external-process description for miscellaneous tools;
  unified plan/execute/event/artifact model.
- Future adapters (Python PEP 517/uv, Node/pnpm, dotnet, Gradle/Android, Flutter, Colcon,
  LuaRocks) follow the same trait/capability rules; no per-language plugin surface.

### 5.2 Toolchain/EnvironmentProvider

Operations: `probe`, `resolve` (toolchain/interpreter paths/versions + explicit env delta),
`lock_identity`, `materialize` (locked environment install in default/`--locked`, never
under `--frozen`), `metadata`. Pixi v1 reads workspace `pixi.toml`/`pixi.lock` (native
manifests remain truth), never rewrites them, returns exact executable paths/variables;
core injects PATH changes into command plans, never prepends globally. `system` provider
is explicit and marks `hermetic: false`.

### 5.3 DependencyProvider

Operations: `probe`, `resolve`/`materialize`, `lock_identity`, `explain`. vcpkg and Conan
keep `vcpkg.json` + baseline/overrides and `conan.lock` + profiles authoritative; PolyOrch
never rewrites their resolution. Optional future Xrepo is a provider, not the core
registry.

### 5.4 ExecutionProvider

Operations: `probe`, `run` (command plan + environment + cwd + mounts + streaming events),
`cancel`. Host is v1; Docker/Podman share the contract later with digest locking, explicit
UID/mount/network/platform settings, and stdout/stderr isolation. Container image
packaging is an artifact-producing task, not an execution-provider run.

### 5.5 Built-in operation registry and embedded script runtime (D62/S1)

- One Rust operation implementation per built-in atomic operation (initially `fs.copy`
  and `fs.link`), with shared schema/validation/diagnostics/conflict rules; exposed as
  TOML tasks, leaf CLI commands, and embedded JS host bindings generated from the same
  schema (including `.d.ts`). No second PolyOrch-maintained implementation in a script
  language.
- Packaging formats/archives/compiler/linker operations are not built-in operations;
  adapters (`pack`/`install`) or `exec` command tasks invoke native tools/packagers, while
  JS scripts may generate layouts/manifests via workspace-confined host fs bindings.
- The embedded QuickJS engine runs script tasks in a self-spawned same-binary isolated
  runner subprocess with captured logs/exit, cancellation/process-tree cleanup, and
  resource limits; the JS host surface in v1 exposes workspace-confined fs/task context
  only and no arbitrary shell/child-process binding. CacheBackend and BundleStore
  extension faces are not v1 extension points (D62/S2).

## 6. External Process Protocol (Phase 2 gate; D60/A7, D62/S1)

Phase 1 keeps an internal adapter/provider seam plus fake-adapter contract fixtures and
does NOT expose external processes. Phase 2 entry gate: protocol specification frozen and
contract tests passing.

Transport: UTF-8 JSON-RPC 2.0 (source: JSON-RPC 2.0 spec, 2026-12-18), newline-delimited
messages (no embedded newlines); stdout contains protocol messages only, stderr logs.
**Batch requests are rejected**; `params` follow JSON-RPC object rules. JSON-RPC standard
error codes (-32700/-32600/-32601/-32602/-32603) and reserved -32768..-32000 are used per
spec; PolyOrch application diagnostics live in `error.data` with stable
`{code, message, detail, related}` and custom codes outside the reserved range.

Mandatory flow: `initialize` request (client info, `protocolVersion`, capabilities) →
result (capabilities/methods/version) → `initialized` notification. Version mismatch
returns an application error and terminates the process; no other requests accepted
before initialize.

Requests (capability-gated): `probe`, `graph`, `plan`, `run` (verb build/test/pack/
clean/custom), `artifacts`, `doctor`, `explain`, `shutdown`. `$/cancelRequest`
notification with `{id}` is defined by PolyOrch (inspired by LSP, source: LSP 3.18
specification, 2026-12-18); a cancelled request MUST still return a response (partial
result or `RequestCancelled` error) and never hang. Reverse requests are forbidden in
protocol v1 (respond `MethodNotFound`); future versions may add capability-negotiated
allowlists. `exit`/stdout EOF must terminate; `shutdown` then `exit` is the clean order.

Limits/lifecycle: configurable maximum line/message size (default 16 MiB; oversize is an
error), per-request timeout (core-configured; on timeout send cancel and fail with error),
events carry monotonic `seq` and `taskId`; process crash/EOF maps all pending requests to
stable errors, kills child process tree, surfaces diagnostics; bounded event/log queue
with backpressure/coalescing (no unbounded memory). DAP/LSP/BSP/BEP/MCP inform patterns
only; their envelopes are not copied.

## 7. CLI, JSON, Events, Diagnostics, Exit Codes (D60/A8)

CLI surface:

```text
polyorch graph --json
polyorch list --json
polyorch describe <target> --json
polyorch plan <task> [--json]          # dry-run by definition; never executes
polyorch build <target> [--dry-run]
polyorch test <target> [--dry-run]
polyorch pack [--dry-run]
polyorch run [--dry-run]
polyorch doctor
polyorch env show <target>
polyorch env install --locked          # explicit locked provisioning helper (Phase 1)
polyorch artifacts --json
polyorch explain <target>
polyorch schema --json
polyorch fs copy ...                     # leaf built-in op shared with TOML/JS host API
polyorch fs link ...                     # symlink/hardlink leaf built-in op
```

Flags: `--json`, `--locked`, `--frozen`, `--platform`, `--manifest <path>`, `--dry-run`
(execution commands print resolved plan; alias of plan inspection), `--no-color`, dev
override flags (`--source <path>`, env `POLYORCH_DEV_SOURCE`). The leaf `fs` commands share
the operation registry with declarative tasks and JS host bindings and do not acquire the
scheduler lock or emit orchestration events; `why`/`explain` cover graph/dependency/plan/
blocking reasons only, not cache-miss explanation in v1 (D62/S2/S6). v1 has no TUI/Web/IDE
client; TUI is a Phase 2 thin client after contract stability, MCP precedes a dedicated
IDE plugin, and a future Web serve defaults to loopback/read-only with explicit token/auth
for writes (D62/S3).

**Scheduling (v1):** deterministic topological order, one action/task node at a time
(sequential core execution); native tools keep their own internal parallelism.
Plan/list/graph output ordered by topological + lexicographic tie-break.

**Parallel scheduler (Phase 2, D61/R4):** Phase 2 adds explicit `--jobs N` (default 1;
values >1 rejected before Phase 2 with clear error/exit 2). Rules:
- concurrency budget counts core action/task nodes; ready queue ordered by topological
  level + stable lexicographic tie-break; event stream assigns global monotonic `seq` so
  repeated runs with same inputs have deterministic plan/event order (excluding wall
  timestamps);
- before parallel execution, declared `outputs` paths are checked for overlap/nesting;
  conflicting nodes are serialized deterministically with a diagnostic (plan may surface
  warnings); tasks may set `exclusive = true` to never run alongside any other task;
  undeclared/unknown outputs produce diagnostic guidance to adapter/task declarations;
- default fail-fast: first failure/timeout/cancel stops scheduling new ready nodes, sends
  cancellation to running tasks, kills process trees, drains events, and emits final
  `runFinished` with matching non-zero exit code; explicit `--keep-going` continues
  independent nodes, marks dependents of failed nodes skipped with stable diagnostics;
  Ctrl-C/signal cancellation uses the same path and cleans process trees;
- adapter/provider capability `supports_job_hint`: core passes
  `jobs_hint = max(1, floor(N / active_core_jobs))` (or more conservative 1); capable
  adapters translate to native `-j`/`--parallel`; adapters without hint keep native
  defaults (documented as not strictly bounded by core budget; users control native
  budgets via environment provider configs);
- each task's stdout/stderr is captured independently to log files/queues; NDJSON events
  carry global `seq`/`taskId`/`type` without interleaving; human mode prefixes
  `[taskId]` or supports `--output=group` (task-completion grouping like `make
  --output-sync`); bounded queues/coalescing prevent memory growth; stdout stays
  structured output/events, logs go to files.
- tests: overlapping output serialization, `exclusive`, fail-fast sibling cancellation and
  process-tree cleanup, `--keep-going` independent continuation/dependent skip,
  deterministic event ordering, `jobs_hint` forwarding, log non-interleaving, signal
  cancellation.

**Machine contract evolution and diagnostics (D61/R5):**
- Diagnostic codes are immutable ASCII strings `POLYORCH_<AREA>_<SLUG>` with fixed AREA
  set (CONFIG, LOCK, FROZEN, TOOL, PLATFORM, ADAPTER, PROVIDER, TASK, PROVENANCE,
  RELEASE, USAGE, INTERNAL); codes are never renamed/reused; deprecated codes remain
  registered with `deprecated`/`replacement`. Single registry file
  `schemas/diagnostics.json` records `{code, severity, area, summary, explanation,
  replacement?}`; docs and diagnostic objects are generated/validated from it. CI gate:
  every code emitted by code/tests exists in registry, every registered code has a test
  or explanation, no ad-hoc string codes.
- Diagnostic object: `{code, severity: error|warning|note|help, message, target?, task?,
  related?, detail?}`; `message` is human text and may change; `code` is the machine
  contract; secret values never appear.
- Schema versioning: tool version uses SemVer 2.0; machine contracts use four independent
  integer versions: `polyorch.toml` `schema`, `polyorch.lock` `schemaVersion`, CLI
  query JSON and event/diagnostic `schemaVersion` (included in every document/event);
  schema JSON files are exported via `polyorch schema --json`.
- Evolution: same major version allows additive changes only — new optional fields, new
  event types, new diagnostic codes, new enum values (consumers MUST ignore unknown
  fields/events and treat unknown enum values as unknown). Forbidden within same major:
  removing fields, renaming, changing types, adding required fields, changing field
  semantics. Breaking changes require major/`schemaVersion` bump + migration notes;
  event protocol may dual-emit old+new via `--event-schema-version` (or capability
  negotiation) for at least one release cycle before removal; config/lock schema bumps
  require explicit `polyorch migrate`, never silent file edits.

**Machine output:**
- Query commands with `--json`: stdout is a single JSON document
  `{schemaVersion, command, data, diagnostics}`; diagnostics in the document, not mixed
  into stdout/stderr noise; human mode writes progress/diagnostics to stderr.
- Execution commands with `--json`: stdout is NDJSON; every line has
  `{schemaVersion, seq, type, taskId?, ...payload}`; `seq` monotonically increases.
  Event types: `runStarted`, `taskStarted`, `taskLog`, `taskDiagnostic`, `taskArtifact`,
  `taskFinished`, `runFinished`. `runFinished` carries `status` and `exitCode` matching
  process exit. Logs go to files; stdout reserved for structured output/events.
- Diagnostic object: `{code, severity, message, target?, task?, related?, detail?}`;
  stable categories: config/schema, lock/locked/frozen, missing-tool/runtime,
  platform/host, adapter/provider, task execution, provenance/release, usage. Secret
  values are never emitted; secret names may appear.
- Exit codes: `0` success; `1` build/test/task execution failure (including failed gates;
  internal panic/crash maps here with internal diagnostic code); `2` usage/config/schema/
  lock/frozen/tool-missing/platform validation failure; `3` explicit capability
  SKIP/unsupported with no task executed (never silent). `runFinished.exitCode` matches.
- Human mode streams output with `[taskId]` prefixes or lines; deterministic plan output;
  `plan`/`--dry-run` shows resolved command, cwd, redacted env names/values policy,
  inputs/outputs, bindings, and platform without executing.

## 8. Release, Wrapper, Versioning (D60/A6)

- v1 release: GitHub Releases, Linux x64 archive
  `polyorch-v0.1.0-x86_64-unknown-linux-gnu.tar.gz` + `.sha256`; license files
  `LICENSE-APACHE`/`LICENSE-MIT`, `Cargo.toml` `license = "MIT OR Apache-2.0"`. SHA-256
  is integrity/corruption checking only; documentation MUST NOT claim it authenticates
  publisher identity (source: cargo-dist checksums docs, 2026-12-18; Headlamp verify
  releases docs, 2026-12-18). No release from dirty tree. The release binary statically
  links vendored QuickJS (D62/S1); end users need no external Python/Node/Lua runtime or
  C compiler for orchestration scripts. Release metadata records the CI-measured Linux
  compatibility baseline (for example glibc/libstdc++ minimums from the build container)
  and release smoke runs on an old-glibc baseline image; do not bundle glibc (D62/S4).
- Phase 2 trust (D61/R3): enable GitHub Immutable Releases; generate GitHub Artifact
  Attestations (Sigstore/OIDC, SLSA Build L2, `gh attestation verify` online or with
  offline bundle/trusted root) for release archives, checksum manifest, and release
  metadata; wrapper Phase 2 provides optional verification (invoke/detect verifier or
  print the verification command) without hard-blocking environments lacking `gh`;
  docs state attestation does not guarantee safety. Docker images use `docker buildx`
  provenance/attestations and digest pinning. cosign/minisign/self-managed keys are not
  a Phase 2 prerequisite; add only when non-GitHub mirror/offline distribution requires
  it (Phase 3 or explicit trigger).
- Phase 2 channels (D61/R3): 2a = GitHub Releases + attestations + optional Docker image
  (digest); 2b = one channel at a time on real demand — Homebrew tap (own tap required;
  homebrew/core does not accept third-party prebuilt binaries), Scoop/winget,
  Pixi/conda-forge (if accepted), apt/deb, cargo/npm/PyPI wrappers only after clear role.
  Every channel requires documented maintainer/credential ownership, least-privilege
  tokens/backup notes, clean-tag automated release, and rollback steps; single
  maintainer does not launch a broad channel matrix at once.
- `.polyorch-version` contains exact `X.Y.Z` only (no ranges/latest). Wrapper
  `tools/polyorch` downloads exact platform archive from GitHub Releases, verifies
  SHA-256, extracts atomically into `~/.cache/polyorch/<version>/<platform>/` (or
  platform equivalent) with a lock to prevent concurrent corruption; cached installs
  work offline; checksum/network failures produce actionable diagnostics and never execute
  unverified bytes; never downloads under `--frozen`.
- Dev override: `.polyorch.local.toml` (gitignored recommendation) with `source = "../polyorch"`
  (path relative to workspace root); precedence: CLI `--source` > `POLYORCH_DEV_SOURCE` >
  `.polyorch.local.toml` > `.polyorch-version` locked release. `--locked`/`--frozen`
  reject all dev overrides with stable error; dev artifacts carry `dev` provenance with
  commit/dirty; local override never modifies manifest/lock.
- Version compatibility: `polyorch` in `polyorch.toml` is a semver requirement
  (e.g. `">=0.1,<0.2"`, shorthand `"0.1"` means `>=0.1.0,<0.2.0`); CLI checks before
  running and fails with exit 2 if unsatisfied; `schema` is integer exact-match; v1 has no
  auto-migration (future explicit `polyorch migrate`); lock records actual CLI/schema
  versions. Wrapper also checks `.polyorch-version` satisfies workspace requirement.

## 9. Verification and Test Design

- **Unit**: schema parsing/validation, canonical JSON digests (RFC 8785 behavior),
  topological/lexicographic planning, platform mapping, typed-ref parser/cycle detection,
  lock comparison (reformat-invariant), copy path/symlink/conflict rules, env precedence/
  secret redaction, exit-code mapping, version-range checks, diagnostic registry
  coverage/forbidden ad-hoc codes, additive schema compatibility/unknown-field tolerance,
  tool catalog digest/mirror mismatch, managed cache atomicity/verify/remove, operation
  registry parity across TOML/CLI/JS host, embedded QuickJS runner limits/isolation,
  workspace-confined host fs, Linux prerequisite comparison (glibc tuple, libstdc++
  symbol version, static/musl, optional distro/kernel) and ELF prerequisite derivation.
- **Contract fixtures**: fake in-process adapter (Phase 1) and fake external JSON-RPC
  provider (Phase 2) covering initialize/capabilities, plan/run events, explicit
  cancellation response, reverse-request rejection, batch rejection, malformed/oversize
  messages, protocol mismatch, timeout, crash/EOF, backpressure; no heavyweight tools.
- **Parallel scheduler (Phase 2)**: overlapping/nested output serialization, `exclusive`
  mutual exclusion, fail-fast cancellation + process-tree cleanup, `--keep-going`
  independent continuation/skipped dependents, deterministic event order, `jobs_hint`
  forwarding, log non-interleaving, signal cancellation. Managed tool store tests:
  pinned catalog digest verification, mirror base URL mismatch rejection, atomic
  concurrent install lock, offline cache verify, `--frozen` never installs.
- **Operation/script tests (D62/S1):** TOML/leaf-CLI/JS-host parity for
  `fs.copy`/`fs.link`; copy/link workspace escape, symlink/hardlink confinement,
  cross-device/permission diagnostics, atomic replace/permissions; embedded QuickJS build
  and host API golden tests; runner subprocess isolation, stdout/stderr capture,
  cancellation/process-tree cleanup, time/instruction/memory limits; no arbitrary shell/
  child-process host binding; native packager run as separate graph task.
- **Linux compatibility tests (D62/S4):** `(major,minor)` glibc comparison, libstdc++
  symbol-version checks, static/musl rules, optional kernel/distro predicates, ELF
  inspection/declared-raise behavior, stable PLATFORM-domain diagnostics before
  execution/import; Phase 2c uses cross-version containers to calibrate.
- **Integration fixture**: CMake (C/C++) + Cargo (Rust) + embedded JS script task + Pixi
  env: verify explicit bindings/typed refs/canonical platforms, graph/plan JSON single
  document, execution NDJSON event order/final exitCode, `env install --locked`
  provisioning, `--locked`/`--frozen` pass/fail (planted drift/non-hermetic/missing tool),
  dry-run no execution + redaction, copy/link/exec security tests, dirty dev provenance/
  release guard, artifact platform prerequisite metadata.
- **Golden snapshots**: JSON schemas (config/lock/events/diagnostics), CLI query JSON and
  event envelopes; changes require schema version bump and review.
- **Release smoke**: Linux x64 clean download + checksum + cache/offline + wrapper
  exact-version + frozen rejection + dev override rejection; release only from tagged
  clean commit; if declared, run on the old-glibc baseline container and record measured
  glibc/libstdc++ prerequisites from the build baseline in release metadata.
- **Negative-proof discipline**: each gate/test must be observed failing on a planted
  violation before being trusted (C0/C2).

## 10. Phase Mapping and Deferred Items

Phase 1 implements sections 1-5, 7, 9 for Linux x64 + Pixi: built-in Cargo/CMake/process,
Pixi env, locked/frozen modes, task security, built-in `copy`/`link` operations and
embedded QuickJS JS script runtime (single operation registry, leaf CLI/JS host API,
isolated runner/limits), sequential scheduler, full CLI/event/diagnostic/exit contract,
diagnostic registry/schema-version rules, host PATH tool discovery, release
integrity/wrapper, Linux compatibility baseline metadata, branch topology per PLAN Phase
0. Section 6 stays internal seam + fake fixtures until Phase 2 protocol freeze gate.
Phase 2 splits: 2a core/trust (external protocol + contract tests, vcpkg/Conan,
Docker/Podman, narrow managed tool store `pixi`/`uv`, parallel `--jobs`, attestations +
first demanded channel); 2b language adapters in evidence-backed order (Python -> Node ->
dotnet -> Gradle -> Flutter -> SwiftPM -> Colcon; LuaRocks only real rockspec; xrepo only
real demand), each with real fixture + contract tests; 2c platforms Linux arm64 -> macOS
-> Windows only with CI runner verification plus structured platform prerequisite
probe/validation. Cross-cutting Phase 2: MCP server adapter first, TUI thin prototype
after machine contract stability; Web deferred (future local read-only loopback with token
for writes); no DAP/LSP/full Docker UI. Phase 3 requires measured triggers (PLAN §7):
cache/affected/remote/WASM/offline mirrors/Bundle+CAS/SBOM/Starlark/Bazel evaluation only
on evidence; Bundle/CAS is a separate Phase 3 candidate with independent schema/trust/
prerequisite/licensing/GC design, never part of `polyorch.lock`; benchmark harness for
100/1,000/10,000 targets before setting performance targets. Deferred: working branch
name finalization, concrete diagnostic code values, benchmark target numbers, concrete
QuickJS pinned version/host API binding flags, Linux prerequisite probe/ELF scanner
implementation, Phase 3 trigger rulings, historical current-line open items.

## 11. Evidence Notes (C2)

External claims used in this design, checked 2026-12-18 via live web research
(search-returned page bodies unless noted); re-verify before implementation:

- JSON-RPC 2.0 specification — https://www.jsonrpc.org/specification (error codes,
  request/response/notification rules; batch allowed by spec, restricted here).
- LSP 3.18 specification — https://microsoft.github.io/language-server-protocol/specifications/specification-current (`$/cancelRequest`, cancelled requests still respond, `$/` semantics, progress).
- RFC 8785 JSON Canonicalization Scheme — https://www.rfc-editor.org/rfc/rfc8785.html.
- Cargo Book `cargo-build`/config — https://doc.rust-lang.org/cargo/commands/cargo-build.html,
  https://doc.rust-lang.org/cargo/reference/config.html (`--jobs` default logical CPUs,
  `--keep-going`, `--locked`/`--frozen` semantics).
- Pixi lockfile/tasks/installation — https://pixi.sh/latest/workspace/lockfile,
  https://pixi.prefix.dev/latest/workspace/advanced_tasks,
  https://pixi.sh/latest/installation (`--frozen`/`--locked` semantics, tasks/env, install
  channels).
- CMake `cmake(1)` — https://cmake.org/cmake/help/latest/manual/cmake.1.html (`--parallel`).
- PEP 723 inline script metadata and uv scripts — https://peps.python.org/pep-0723/,
  https://packaging.python.org/en/latest/specifications/inline-script-metadata/,
  https://docs.astral.sh/uv/guides/scripts (inline deps, `uv run`, `uv lock --script`).
- GitHub Artifact Attestations / Immutable releases — https://docs.github.com/en/actions/concepts/security/artifact-attestations,
  https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases.
- cargo-dist checksums — https://axodotdev.github.io/cargo-dist/book/artifacts/checksums.html
  (unsigned checksums catch corruption, minimal security benefit).
- Headlamp verify releases — https://headlamp.dev/docs/latest/installation/verify-releases
  (unsigned checksums do not authenticate; signed manifest pattern).
- Bazel toolchains/platforms/sandboxing — https://bazel.build/docs/toolchains,
  https://bazel.build/docs/platforms, https://bazel.build/docs/sandboxing.
- Nx config/tasks/parallelism — https://nx.dev/docs/concepts/types-of-configuration,
  https://nx.dev/docs/features/run-tasks, https://nx.dev/docs/kb/run-tasks-in-parallel.
- vcpkg manifest/versioning — https://vcpkg.io/en/docs/concepts/manifest-mode,
  https://vcpkg.io/en/docs/users/versioning; Conan lockfiles/profiles —
  https://docs.conan.io/2/tutorial/versioning/lockfiles.html,
  https://docs.conan.io/2/reference/config_files/profiles.html.
- Xmake/Xrepo boundary: repository history `docs/architecture.md:1-10` (D16) plus whitepaper.
- Ecosystem behavior claims (Flutter, Android/iOS/Xcode, Colcon, LuaRocks, Docker/Podman)
  are design assumptions to verify in their adapter/provider implementation phases;
  treat as TBD until primary-source checks are recorded there.
- Managed tool patterns: mise.lock/`mise install --locked` and checksum/provenance
  handling (https://mise.jdx.dev/dev-tools/mise-lock.html), aqua checksum verification
  and `aqua-checksums.json` (https://aquaproj.github.io/docs/reference/config/checksum,
  https://aquaproj.github.io/docs/reference/security/checksum), Bazelisk/Pixi/uv docs
  from earlier checks (2026-12-18).
- Release/channel practices: GitHub Artifact Attestations and immutable releases
  (https://docs.github.com/en/actions/concepts/security/artifact-attestations,
  https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases,
  offline verification guide), cargo-dist GitHub Attestations/Homebrew/Checksums docs
  (https://axodotdev.github.io/cargo-dist/book/supplychain-security/attestations/github.html,
  https://axodotdev.github.io/cargo-dist/book/installers/homebrew.html,
  https://axodotdev.github.io/cargo-dist/book/artifacts/checksums.html), Homebrew
  Taps/Bottles docs (https://docs.brew.sh/Taps, https://docs.brew.sh/Bottles.html).
- Diagnostics/schema evolution: Rust diagnostics/error codes/JSON output
  (rustc-dev-guide diagnostics/error-codes, rustc JSON docs), JSON-RPC/LSP specs,
  SemVer 2.0.0 (https://semver.org/spec/v2.0.0), OpenTelemetry versioning and stability
  (https://opentelemetry.io/docs/specs/otel/versioning-and-stability,
  https://opentelemetry.io/docs/specs/semconv/configuration/version-selection).
- Parallelism/output: GNU Make Parallel Output and `--output-sync` (https://www.gnu.org/software/make/manual/html_node/Parallel-Output.html),
  Nx parallel/affected/caching/remote-cache docs, Bazel Remote Execution/Caching docs
  (https://bazel.build/remote, https://bazel.build/remote/caching), moonrepo language
  tiers, colcon design/extension points (earlier checks, 2026-12-18).
- Branch/rewrite topology: Git glossary/git-checkout official docs
  (https://git-scm.com/docs/gitglossary, https://git-scm.com/docs/git-checkout) plus
  community Q&A (StackExchange/StackOverflow) treated as weaker community opinion only.
- D62 script/embedding evidence (checked 2026-12-21): QuickJS official site
  https://bellard.org/quickjs/ (small embeddable C engine, ES2025 near-complete,
  Test262 near-full); Boa repository README https://github.com/boa-dev/boa
  (self-described experimental, >90% ES coverage, no Node APIs); embedding-practice
  sources: Starlark language https://github.com/bazelbuild/starlark,
  Bazel BUILD files https://bazel.build/concepts/build-files, Buck2 docs
  https://buck2.build/docs and https://buck2.build/docs/concepts/architecture, Meson
  https://mesonbuild.com/Use-of-Python.html / FAQ / External-commands, Cargo build scripts
  https://doc.rust-lang.org/cargo/reference/build-scripts.html, Nx configuration
  https://nx.dev/docs/concepts/types-of-configuration, Turborepo configuration
  https://turborepo.dev/docs/reference/configuration, PEP 723
  https://peps.python.org/pep-0723/ and uv scripts https://docs.astral.sh/uv/guides/scripts
  (project-native Python still exists; PolyOrch orchestration scripts use embedded JS).
- D62 cache/Bundle/client evidence (checked 2026-12-21): Nx caching/remote-cache docs
  https://nx.dev/docs/getting-started/tutorials/caching and
  https://nx.dev/docs/features/ci-features/remote-cache; Turborepo caching/remote-caching
  https://turborepo.dev/docs/crafting-your-repository/caching and
  https://turborepo.dev/docs/core-concepts/remote-caching; Bazel remote-apis
  https://github.com/bazelbuild/remote-apis and https://bazel.build/remote/caching;
  Nix content-addressed paths https://github.com/NixOS/nix/blob/master/src/nix/make-content-addressed.md
  and binary cache https://nix.dev/tutorials/nixos/binary-cache-setup; ORAS
  https://oras.land/docs and https://oras.land/docs/concepts/artifact; client surfaces:
  Turborepo `--ui` https://turborepo.dev/docs/reference/configuration and
  https://turborepo.dev/docs/reference/run, Nx terminal UI
  https://nx.dev/docs/kb/terminal-ui, Nx MCP https://nx.dev/docs/reference/nx-mcp, Bazel
  BEP https://bazel.build/remote/bep, Buck2 consoles
  https://buck2.build/docs/users/build_observability/interactive_console.
- D62 platform/toolchain/dependency evidence (checked 2026-12-21): Rust platform support
  https://doc.rust-lang.org/stable/rustc/platform-support.html and rustup cross-compilation
  https://rust-lang.github.io/rustup/devel/cross-compilation.html; Nix system type
  https://nix.dev/manual/nix/development/development/building; Pixi multi-platform
  https://pixi.prefix.dev/latest/workspace/multi_platform_configuration, conda ecosystem
  https://pixi.prefix.dev/latest/conda_ecosystem, system requirements
  https://pixi.prefix.dev/latest/workspace/system_requirements; PEP 600
  https://peps.python.org/pep-0600/ and auditwheel https://github.com/pypa/auditwheel;
  uv Python install/versions/settings https://docs.astral.sh/uv/guides/install-python,
  https://docs.astral.sh/uv/concepts/python-versions, https://docs.astral.sh/uv/reference/settings;
  mise lock https://mise.jdx.dev/dev-tools/mise-lock.html and settings
  https://mise.jdx.dev/configuration/settings.html; rustup overrides
  https://github.com/rust-lang/rustup/blob/main/doc/user-guide/src/overrides.md and
  https://github.com/rust-lang/rustup/issues/4264; Bazel toolchains
  https://bazel.build/extending/toolchains and platforms https://bazel.build/concepts/platforms;
  dependency authority: Bazel https://bazel.build/concepts/dependencies, Nx inferred tasks
  https://nx.dev/docs/concepts/inferred-tasks and multi-language
  https://nx.dev/docs/features/multi-language-support, Cargo workspaces
  https://doc.rust-lang.org/cargo/reference/workspaces.html, CMake buildsystem
  https://cmake.org/cmake/help/latest/manual/cmake-buildsystem.7.html and
  target_link_libraries https://cmake.org/cmake/help/latest/command/target_link_libraries.html.
