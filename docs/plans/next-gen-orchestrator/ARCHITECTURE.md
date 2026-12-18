# PolyOrch Next-Generation Architecture

| Field | Value |
|---|---|
| Status | Target architecture for the replacement implementation; proposal, not implemented |
| Date | 2026-12-18 |
| Decision basis | D56, D57, D58; adjudications recorded in [WHITEPAPER.md](./WHITEPAPER.md) |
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
| gates - provenance                                                  |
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
- Resolve environment providers, check the lockfile, and enforce `--frozen`.
- Plan, print, and schedule commands through execution providers.
- Stream structured events, diagnostics, and artifact records with stable JSON schemas.
- Record provenance and expose graph/plan/explain/doctor/artifacts views.

### 2.2 Extension faces (four, orthogonal)

1. **BuildAdapter**: discovers targets and tasks from native manifests and invokes native
   build tools (`probe`, `graph`, `plan`, `build`, `test`, `pack`, `clean`, `artifacts`).
   Coupled suites (Cargo, dotnet/NuGet, pnpm/npm workspaces, Flutter/pub, Gradle/Maven,
   Python PEP 517 frontends) own their native dependency resolution and lockfiles inside
   the adapter; they are not forced through an external `DependencyProvider`.
2. **Toolchain/EnvironmentProvider**: supplies tools, toolchains, and script interpreters
   (Pixi in v1; conda/system/SDKs later). PATH and environment injection are explicit and
   recorded, following the D51 injection-contract lesson.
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
target-to-native-project mapping, adapter choice, dependencies/needs, platform matrix,
provider references, execution selection, and task wiring/gates. Compiler flags,
dependency versions, link options, and test/build semantics stay in native manifests.
Configuration is static TOML with deterministic matrix/template expansion and exported
JSON Schema; dynamic discovery comes from adapter `probe`/`graph` JSON, cached and
auditable.

### 3.2 Tasks and occasional extensions

Native tasks are preferred (`cargo test`, `dotnet test`, package scripts, CMake targets,
`colcon test`). Extra operations are explicit task nodes on the graph, never implicit
global hooks:

- `copy`: built-in deterministic file-copy action with globs/exclude and inputs/outputs;
- `exec`: either a command argument array (no implicit shell) or a repository script file
  reference with inputs/outputs/platforms/needs; multi-line shell logic is not embedded in
  TOML;
- `native`: alias/forwarding to an adapter task or native verb.

Script runtime policy (D58): interpreters are environment parts, never bundled with
PolyOrch and never repository-vendored as a general mechanism. Tasks declare a runtime
name; the active EnvironmentProvider resolves exact path/version (Pixi in v1). Explicit
`provider = "system"` is allowed but marked `non-hermetic`; Docker/Podman may supply the
interpreter from a digest-pinned image later. `polyorch.lock` records interpreter version,
provider identity, and environment snapshot/digest; `--frozen` rejects implicit downloads
and fallback. Missing interpreters fail hard (optional tasks may SKIP only by explicit
capability rule). Python 3 is the default repository glue-script language (stdlib first;
third-party deps through the project environment or PEP 723 inline metadata with
`uv lock --script`). Lua is allowed only when the project's own ecosystem already uses
Lua, with interpreter supplied by its environment provider. Shell is limited to
platform-specific or container tasks. v1 and v2 have no embedded orchestration/config
scripting language; Starlark is deferred to backlog as a candidate (not scheduled), and
Pkl/CUE/Jsonnet/Nix are not adopted.

### 3.3 Config sketch

Illustrative only; the full schema is in [DESIGN.md](./DESIGN.md):

```toml
[workspace]
name = "acme"
schema = 1

[targets.cpp_core]
adapter = "cmake"
manifest = "native/CMakePresets.json"
preset = "release"

[targets.py_client]
adapter = "python"
manifest = "python/pyproject.toml"
needs = ["cpp_core"]

[targets.host]
adapter = "cargo"
manifest = "crates/host/Cargo.toml"

[targets.web]
adapter = "node"
manifest = "web/package.json"

[targets.service]
adapter = "cargo"
manifest = "server/Cargo.toml"

[env.linux-x64]
providers = ["pixi"]

[deps.cpp]
providers = ["vcpkg"]

[exec.linux-x64]
provider = "host"

[matrix.default]
platforms = ["linux-x64"]

[tasks.copy_web_assets]
kind = "copy"
from = ["web/dist/"]
to = "out/www/"
needs = ["web:build"]

[tasks.gen_bindings]
kind = "exec"
script = "tools/gen_bindings.py"
runtime = "python"
inputs = ["idl/"]
outputs = ["generated/"]
needs = ["cpp_core:build"]
```

## 4. Environment, Platform, and Lock Model

### 4.1 Platforms

Canonical platform IDs combine OS, architecture, libc/ABI, and target triple when needed.
Targets declare `platforms` and `requires_host` (for example iOS/macOS builds require a
macOS host). Matrix expansion is static. Runtime capability checks produce explicit SKIP
or failure with diagnostics. v1 ships and validates Linux x64 only; macOS, Windows, and
other architectures are added only with real CI matrix verification.

### 4.2 Environments

Environment providers resolve toolchains/interpreters; dependency providers resolve
external packages; execution providers wrap the command process. Providers are composed
orthogonally: a Pixi environment can execute on the host or inside a locked container,
and C/C++ dependencies from vcpkg/Conan can be consumed under that environment without
mutating each other's files. In v1, EnvironmentProvider is Pixi only (plus explicit
`system` fallback if selected); vcpkg/Conan/Docker/Podman are v2 built-in providers on the
same contracts unless scope is reopened by explicit ruling.

### 4.3 Lock and frozen semantics

`polyorch.lock` records orchestration-level resolution: schema/version, selected
adapter/provider versions and protocol versions, platform matrix expansion, canonical
target graph digest, paths and content hashes of native lockfiles, environment snapshots
(provider lock hash, toolchain/interpreter versions, image digest when applicable), and
artifact plan. It must not duplicate every package version into a second package lock.
Providers without a native lock must emit a verifiable snapshot digest or be marked
`non-hermetic`. `--frozen` refuses downloads, installs, environment mutation, missing
locks, and implicit system fallback; mismatches are hard failures with stable diagnostic
codes.

### 4.4 Provenance

Every artifact record contains: PolyOrch version/protocol version, source commit and dirty
state (dev vs release marker), target/adapter identity, resolved command and cwd, toolchain
and interpreter version/path/provider, environment snapshot digest, input/output digests,
and test/gate outcome. Release artifacts must not originate from dirty sources or
unmarked local overrides.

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
  (3) Resolve EnvProvider/DepProvider; verify polyorch.lock + --frozen
                             v
  (4) Build action plan; plan/doctor/explain inspect commands and reasons
                             v
  (5) ExecProvider runs commands via BuildAdapters under resolved environment
      Structured events: progress/log/diagnostic/artifact/exit code
                             v
  (6) Artifacts + provenance recorded; lock identity refreshed only when permitted
```

## 6. External Protocol and Machine Interface

External adapters/providers are separate processes using JSON-RPC 2.0 over stdio,
newline-delimited messages (UTF-8; stdout contains protocol messages only, logs go to
stderr). `initialize` negotiates protocol version and capabilities; `probe`/`graph`/
`plan`/`run`/`artifacts` plus doctor/clean/explain are capability-gated; progress/log/
diagnostic/artifact events are notifications; cancellation follows JSON-RPC conventions.
DAP, LSP, BSP, BEP, and MCP inform the interaction model (capability negotiation, event
streams, request/response/notification split, authoritative finish/exit) but their
envelopes are not copied. The CLI supports stable JSON on stdout, diagnostics on stderr,
logs to files, stable exit/diagnostic codes, `schema --json`, and a thin MCP adapter over
the same API. VS Code/TUI/Web are thin clients of the graph/events API; VS Code
integration does not implement DAP.

## 7. Security and Trust Boundaries

- No implicit code execution during resolution/installation in `--frozen` mode; tasks and
  adapters are code-execution boundaries and are shown by `plan`/`--dry-run`.
- External scripts/providers operate inside resolved environments; secrets are opt-in per
  task/step, never globally inherited.
- PATH/environment injection is explicit and logged; no silent fallback to ambient tools.
- Tool provider executables (`pixi`, `uv`, `cmake`, `cargo`, `docker`, `podman`) are
  discovered/pinned or reported missing; they are not bundled into the PolyOrch binary.
- Distribution signing/attestation, SBOM, and offline mirrors are later-phase security
  features; v1 ships SHA-256 checksums and version-pinned wrappers.

## 8. Related Documents

- [WHITEPAPER.md](./WHITEPAPER.md): history, rationales, adjudication record D56-D58.
- [DESIGN.md](./DESIGN.md): schemas, contracts, protocol, CLI, tests, release design.
- [PLAN.md](./PLAN.md): phases, work breakdown, acceptance criteria, risks, open items.
