# PolyOrch Next-Generation Detailed Design

| Field | Value |
|---|---|
| Status | Implementation design for the replacement line; proposal, not implemented |
| Date | 2026-12-18 |
| Basis | D56, D57, D58; [ARCHITECTURE.md](./ARCHITECTURE.md), [PLAN.md](./PLAN.md), [WHITEPAPER.md](./WHITEPAPER.md) |

This document defines the concrete contracts to implement. Normative keywords (MUST,
SHOULD, MAY) describe requirements for the new implementation; nothing here is implemented
on the current branch.

## 1. Proposed Implementation Layout

The new development line is a standalone Rust workspace; the old CMake helper surface is
not carried as a compatibility layer. Final repository topology is an open item in
[PLAN.md](./PLAN.md); the proposed layout is:

```text
Cargo.toml                       # workspace; license = "MIT OR Apache-2.0"
LICENSE-APACHE / LICENSE-MIT
crates/
  polyorch-cli/                  # binary entry point, CLI/JSON/exit codes
  polyorch-core/                 # model, graph, planner, scheduler, events, provenance
  polyorch-config/               # polyorch.toml parser + JSON schema export
  polyorch-lock/                 # lockfile schema, digest, frozen verification
  polyorch-adapters/             # built-in cargo, cmake, process adapters
  polyorch-providers/            # built-in pixi env provider (v1); later providers
schemas/
  polyorch.schema.json
  polyorch-lock.schema.json
  events.schema.json
tests/
  contract/                      # fake adapter/provider JSON-RPC fixtures
  fixtures/                      # CMake + Cargo + Pixi + Python script workspaces
  negative/                      # frozen drift, missing tools, invalid config, dirty
tools/                           # glue scripts (Python 3 default)
.github/workflows/               # CI and release (Linux x64 first)
```

Only tasks that use scripts require an interpreter; the core is a single Rust binary. No
Python/Lua/Node runtime is bundled in the binary or release archive.

## 2. Data Model

Core language-neutral types (JSON-serializable; field names stable once schema v1 ships):

- `Workspace`: `name`, `schema`, optional `version`; loaded from `polyorch.toml`.
- `Target`: `id`, `adapter` (primary BuildAdapter id), `manifest` path, optional
  `preset`/`kind`, `needs` (target ids or artifact refs), optional `platforms`,
  `metadata`. No compiler flags or dependency versions.
- `Edge`: `from`, `to`, kind (`build`, `runtime`, `test`, `tool`, `artifact`), optional
  artifact selector.
- `Artifact`: `id` (`target:group/name`), `kind` (binary/library/wheel/dist/image/...),
  path or coordinates, media type, digest, origin target/command.
- `Platform`: canonical `os-arch` plus optional libc/triple/ABI; target `requires_host`
  and provider capability records.
- `EnvironmentSnapshot`: provider identities, resolved toolchain/interpreter paths and
  versions, provider lock hashes, optional image digest, `hermetic: bool`.
- `Task`: `id`, kind (`native`, `copy`, `exec`), dependency needs, platform filter,
  `inputs`/`outputs`, `cwd`, `env`, execution override, script/runtime or command array.
- `ProvenanceRecord`: PolyOrch version, schema/protocol versions, commit + dirty state,
  `dev|release` origin marker, target/adapter, command/cwd, toolchain/interpreter,
  environment snapshot digest, inputs/outputs digests, gate/test results.

Language identifiers/language lists are target metadata for UI/filtering only; behavior is
driven by the primary adapter and capability flags. A target has one primary adapter;
multi-tool pipelines are connected by artifact edges.

## 3. `polyorch.toml` Schema v1 (Draft)

Top-level tables: `[workspace]`, `[targets.<id>]`, `[env.<id>]`, `[deps.<id>]`,
`[exec.<id>]`, `[matrix.<id>]`, `[tasks.<id>]`. Rejection rules: unknown keys, absolute
paths, build flags/dependency versions/commands embedded in non-task tables, or a target
declaring multiple primary adapters MUST fail validation.

```toml
[workspace]
name = "acme"
schema = 1
polyorch = "0.1"

[targets.cpp_core]
adapter = "cmake"
manifest = "native/CMakePresets.json"
preset = "release"
platforms = ["linux-x64"]

[targets.py_client]
adapter = "python"
manifest = "python/pyproject.toml"
needs = ["cpp_core"]
platforms = ["linux-x64"]

[targets.host]
adapter = "cargo"
manifest = "crates/host/Cargo.toml"
needs = ["cpp_core"]

[targets.web]
adapter = "node"
manifest = "web/package.json"
platforms = ["linux-x64"]

[targets.gen]
adapter = "process"
manifest = "tools/gen.toml"
platforms = ["linux-x64"]

[env.linux-x64]
providers = ["pixi"]              # Toolchain/EnvironmentProvider

[deps.cpp]
providers = ["vcpkg"]             # DependencyProvider (v2 scope unless reopened)

[exec.linux-x64]
provider = "host"                 # ExecutionProvider (host; docker/podman later)

[matrix.default]
platforms = ["linux-x64"]

[tasks.copy_web_assets]
kind = "copy"
from = ["web/dist/"]
to = "out/www/"
exclude = ["**/*.map"]
needs = ["web:build"]

[tasks.gen_bindings]
kind = "exec"
script = "tools/gen_bindings.py"
runtime = "python"
cwd = "."
inputs = ["idl/**/*.idl"]
outputs = ["generated/"]
needs = ["cpp_core:build"]
platforms = ["linux-x64"]

[tasks.check_manifest]
kind = "exec"
command = ["cargo", "run", "--bin", "check-manifest"]
cwd = "tools/check"

[tasks.release_check]
needs = ["test", "gen_bindings", "copy_web_assets"]
```

Task rules:

- `native` aliases forward to adapter/native verbs; no duplicated build semantics.
- `copy` is built-in and deterministic (glob/exclude/source/destination, platform filter,
  inputs/outputs). Output staging that belongs to a build tool SHOULD use the native
  install/staging mechanism instead.
- `exec` accepts either an argument array (`command`) with no implicit shell expansion, or
  a `script` path plus `runtime` and optional explicit interpreter options. Multi-line
  shell text in TOML is rejected; platform-specific shell scripts are external files.
- No implicit global `before_*`/`after_*` hooks in v1. Extra actions attach through
  `needs`/artifact edges. Native ecosystem hooks remain in native files.
- `inputs`/`outputs` are declared for auditability and future caching; v1 does not promise
  task-result caching.
- Scripts run with environment resolved by the active `EnvProvider`; `runtime` is a name,
  never an absolute path. Explicit `system` provider marks the environment `non-hermetic`.
  Script third-party dependencies use project environment or PEP 723 inline metadata with
  `uv lock --script`; no global installs. Python 3 is the default glue language; Lua is
  allowed only for projects whose ecosystem already uses Lua.

## 4. Lockfile and Frozen Algorithm

`polyorch.lock` is deterministic canonical JSON (pretty-printed) with:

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
    "env": [{"id": "pixi", "version": "0.1.0", "lockPath": "pixi.lock", "lockDigest": "sha256:..."}],
    "deps": [],
    "exec": [{"id": "host"}]
  },
  "nativeLocks": [
    {"target": "host", "path": "crates/host/Cargo.lock", "digest": "sha256:..."}
  ],
  "environment": {
    "interpreter": {"name": "python", "version": "3.12.x", "provider": "pixi"},
    "hermetic": true,
    "snapshotDigest": "sha256:..."
  },
  "artifacts": [
    {"id": "host:bin/host", "kind": "binary", "digest": "sha256:..."}
  ]
}
```

Resolution algorithm:

1. Parse/validate manifest against JSON Schema; fail with stable config diagnostics.
2. Probe selected adapters/providers (pure discovery; no mutation in frozen mode).
3. Build canonical target graph and platform expansion; compute `workspaceDigest` and
   `targetGraph.digest` from sorted canonical JSON.
4. For each environment/dependency provider, collect native lock paths/digests or provider
   snapshot digests; detect missing methods and mark `hermetic: false` when applicable.
5. In normal mode, write updated lock atomically; in `--frozen` mode, compare recomputed
   resolution to the committed lock byte/canonically; any difference, missing lock,
   download/install need, or implicit fallback MUST fail without modifying files.
6. Artifact plan/digests are updated only by real builds permitted by the mode; dirty
   sources produce dev provenance and MUST NOT be presented as release artifacts.

## 5. Built-in Extension Contracts

### 5.1 BuildAdapter (Rust trait; first-party)

Required operations: `probe`, `graph`, `plan`, `build`, `test`, `pack`, `clean`,
`artifacts` (capability-gated where not applicable). Common capability record:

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
  compilation metadata; invokes native `cmake`/build tool through the core; never writes
  into the bridged source directory.
- **Cargo adapter**: reads `cargo metadata` and lockfile identity; invokes native cargo
  verbs; reports targets/artifacts; `owns_dependencies = true` (Cargo owns Cargo.toml and
  Cargo.lock).
- **Process adapter**: explicit manifest/external process description for miscellaneous
  tools; still uses the unified plan/execute/event/artifact model.
- Future adapters (Python PEP 517/uv, Node/pnpm, dotnet, Gradle/Android, Flutter, Colcon,
  LuaRocks, ...) follow the same trait and capability pattern; no per-language plugin
  surface.

### 5.2 Toolchain/EnvironmentProvider

Operations: `probe`, `resolve` (return toolchain/interpreter paths/versions and explicit
environment delta), `lock_identity`, `metadata`. **Pixi v1**: reads workspace `pixi.toml`
and `pixi.lock` (native manifests remain truth), resolves environment contents without
rewriting them, returns exact executable paths and variables; PATH changes are injected by
core into command plans, never prepended globally. `system` provider is explicit and marks
`hermetic: false`; Docker/Podman execution image can supply environment later.

### 5.3 DependencyProvider

Operations: `probe`, `resolve`/`materialize`, `lock_identity`, `explain`. vcpkg and Conan
keep `vcpkg.json` + baseline/overrides and `conan.lock` + profiles as authoritative;
PolyOrch never rewrites their resolution. Optional future Xrepo is a provider, not the
core registry.

### 5.4 ExecutionProvider

Operations: `probe`, `run` (command plan + environment + cwd + mounts + streaming events),
`cancel`. Host is v1; Docker/Podman share the contract later with image digest locking,
explicit UID/mount/network/platform settings, and stdout/stderr isolation. Container image
packaging is an artifact-producing task, not an execution-provider run.

## 6. External Process Protocol (JSON-RPC 2.0 over stdio)

Transport: UTF-8 JSON-RPC 2.0, newline-delimited messages (no embedded newlines; no JSON-RPC
batch support required). The process MUST write only protocol messages to stdout; logs go
to stderr. Core manages process lifecycle and forwards termination.

Mandatory flow: `initialize` request (core client info, `protocolVersion`, capabilities) ->
result (provider/adapter capabilities, methods, version) -> `initialized` notification ->
requests/notifications.

Core-to-extension requests (capability-gated):

- `probe` -> environment/toolchain/config schema/capabilities;
- `graph` -> exposed targets/dependencies/artifacts;
- `plan` -> command plan, expected artifacts, env deltas;
- `run` -> execute a verb (`build`/`test`/`pack`/`clean`/custom), streaming notifications;
- `artifacts` -> produced artifact descriptors;
- `doctor`, `explain`, `shutdown` -> diagnostics/analysis/clean shutdown;
- `$/cancelRequest` notification for cancellation (and optional reverse request only for
  explicit operations declared in capabilities; plugins never call each other directly).

Notifications from extension: `event/taskStarted`, `event/progress`, `event/log`,
`event/diagnostic`, `event/artifact`, `event/taskFinished`; finish/exit carries
authoritative status/exit code. Error responses use JSON-RPC error objects plus stable
diagnostic fields (`code`, `message`, `detail`, `related`). DAP/LSP/BSP/BEP/MCP provide
reference patterns (capability negotiation, request/response/event separation, progress/
cancel, authoritative finish event) only.

## 7. CLI and Output Design

Required v1 surface (implemented incrementally; JSON everywhere non-interactive):

```text
polyorch graph --json
polyorch list --json
polyorch describe <target> --json
polyorch plan <task>
polyorch build <target>
polyorch test <target>
polyorch pack
polyorch run
polyorch doctor
polyorch env show <target>
polyorch artifacts --json
polyorch explain <target>
polyorch schema --json
```

Flags include `--json`, `--frozen`, `--platform`, `--manifest <path>`, `--no-color`, and
explicit dev override flags (`--source`, `POLYORCH_DEV_SOURCE`). stdout carries structured
results/events (JSON mode); stderr carries diagnostics and progress in human mode; logs go
to files. Exit codes: `0` success, `1` execution/test failure, `2` usage/config/lock
validation failure, `3` capability skip/unsupported (if emitted as process exit). Exact
diagnostic-code registry is an implementation deliverable in Phase 1 with stable
categories at minimum: config/schema, lock/frozen, missing-tool/runtime, adapter/provider
protocol, task execution, platform/host capability, provenance/release guard.

## 8. Release and Distribution Design (v1)

- First release tag `v0.1.0`, Linux x64 only; prebuilt archive on GitHub Releases named
  `polyorch-v0.1.0-x86_64-unknown-linux-gnu.tar.gz` with `.sha256` checksum file and
  machine-readable release metadata; license files MIT OR Apache-2.0, `Cargo.toml`
  `license = "MIT OR Apache-2.0"`.
- Repository pinning: `.polyorch-version` contains exact version; thin `tools/polyorch`
  wrapper resolves version, downloads only in non-frozen mode from GitHub Releases,
  verifies SHA-256 before execution, and rejects local/dev override in frozen mode.
  Dev override precedence (Phase 1 sketch): CLI `--source` > `POLYORCH_DEV_SOURCE` >
  uncommitted local config > locked release; dev artifacts marked dev/dirty.
- Signing/attestations, Homebrew/Scoop/apt/Docker/Pixi/conda/cargo/npm/PyPI channels are
  later phases; release workflow runs Linux x64 tests before publishing; no publishing
  from dirty tree.

## 9. Verification and Test Design

- **Unit tests** for schema parsing/validation, canonical digests, graph planning,
  platform expansion, task model, lock/frozen logic, provenance fields.
- **Contract fixtures**: fake Python/C/C++ external adapter/provider speaking JSON-RPC over
  stdio; test initialize/capabilities, plan/run event stream, cancel, malformed output,
  protocol version mismatch, non-zero exit/diagnostic mapping. No heavyweight toolchain
  required for these cases.
- **Integration fixture**: small workspace with CMake (C/C++), Cargo (Rust), Python script
  task, Pixi environment; verify graph/plan/build/test/artifacts JSON, lock creation,
  `--frozen` pass/fail, missing-tool diagnostic, platform skip, dirty dev provenance.
- **Golden snapshots** for exported JSON Schema and CLI JSON result shapes; update only
  with explicit schema version bumps.
- **Release smoke** in Linux x64 CI: build archive, verify checksum and wrapper pin/frozen
  behavior, run fixture build from downloaded artifact.
- **Negative-proof discipline**: every gate/check MUST be observed failing on a planted
  violation before being trusted (C0/C2 precedent).

## 10. Phase Mapping and Deferred Design Items

Phase 1 implements sections 1-5 (excluding later provider/adapters beyond Cargo, CMake,
process, Pixi), section 6 only as internal interface seam (external protocol later),
sections 7-9 for Linux x64. Phase 2 implements external JSON-RPC protocol, vcpkg/Conan/
Docker/Podman, additional adapters/platforms, signing/channels. Phase 3 implements optional
WASM plugins, cache/affected/remote execution, offline mirrors, SBOM/provenance expansion;
Starlark macros only if backlog trigger occurs. Deferred design decisions: exact branch/
repo topology, Pixi bootstrap policy (v1 expects discoverable `pixi` or explicit error),
error-code registry details, signing mechanism, cache/remote semantics, and cross-platform
packaging details (see [PLAN.md](./PLAN.md) open items).
