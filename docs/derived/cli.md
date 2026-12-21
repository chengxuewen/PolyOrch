# CLI and Configuration

> **Authoritative for the CLI/configuration product surface** of the next-generation
> replacement (D56-D62). The Rust CLI is not implemented yet; Phase 1 (v0.1.0) delivers
> the surface below for Linux x64 + Pixi. The frozen v1.0 record's CLI examples remain
> historical; the old CMake helper surface on this branch is maintenance-only (D61/R1).

## Command Surface (Target v1)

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
polyorch env install --locked          # explicit locked provisioning helper
polyorch artifacts --json
polyorch explain <target>
polyorch schema --json
polyorch fs copy ...                   # leaf built-in operation (same Rust impl as task/JS host)
polyorch fs link ...                   # symlink/hardlink leaf operation
```

Flags: `--json`, `--locked`, `--frozen`, `--platform`, `--manifest <path>`, `--dry-run`,
`--no-color`, dev override flags (`--source <path>`, env `POLYORCH_DEV_SOURCE`).

Machine output: query commands emit one JSON document
`{schemaVersion, command, data, diagnostics}`; execution commands emit NDJSON events
(`runStarted`, `taskStarted`, `taskLog`, `taskDiagnostic`, `taskArtifact`, `taskFinished`,
`runFinished`) with monotonic `seq` and `taskId`; stdout is reserved for structured output/
events and logs go to files. Exit codes: `0` success; `1` build/task failure; `2`
usage/config/schema/lock/frozen/tool/platform validation failure; `3` explicit capability
SKIP.

v1 clients are CLI/JSON/events only: no TUI/Web/IDE crate in v1 (D62/S3). TUI is a Phase 2
thin client after the machine contract is stable; MCP server adapter precedes a dedicated
IDE plugin; Web is deferred (future loopback/read-only serve with token/auth for writes);
no DAP/LSP/debugger/full Docker-management UI. `why`/`explain` cover graph/dependency/plan/
blocking reasons, not cache-miss explanation before cache exists (D62/S2/S6).

## `polyorch.toml` Schema v1 (Draft)

Top-level tables: `[workspace]`, `[defaults]` (optional), `[targets.<id>]`, `[env.<id>]`,
`[deps.<id>]`, `[exec.<id>]`, `[matrix.<id>]`, `[tasks.<id>]`. Unknown keys, absolute
paths, build flags/dependency versions/commands in non-task tables, multiple primary
adapters, duplicate ids, unknown references, and cycles fail validation with stable
diagnostics.

Rules (D60/A3, D62/S5/S6):

- Static TOML + deterministic matrix/template expansion only; no `[workspace] members`,
  singular `[target.*]`, untyped mixed `deps` lists, target-level `outputs`, or TOML
  condition/variable interpolation in v1.
- Targets resolve `env` and `exec` explicitly from their own fields or `[defaults]`;
  `deps` is optional and applies only when declared. No implicit filename/platform
  matching.
- Cross-target dependencies use typed `needs`: `target:<id>`, `target:<id>#<verb>`,
  `task:<id>`, `artifact:<target>/<artifact-id>`. Adapters probe native facts but never
  auto-infer cross-target edges into the core graph.
- Native manifests own project-internal dependencies/locks; compiler flags, dependency
  versions, link options, and build semantics stay in native manifests.
- Optional structured platform prerequisites sit beside canonical platform IDs, never in
  the ID (see [`./environment.md`](./environment.md)).
- Workspace carries `schema` (integer) and `polyorch` semver requirement; `schema` mismatch
  fails; migrations are explicit `polyorch migrate` (future, never auto-edit).

Illustrative example (spans phases; v1 implements Cargo/CMake/process adapters, Pixi/
`system`, copy/link, embedded QuickJS JS exec):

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

[env.dev]
providers = ["pixi"]

[deps.cpp]
providers = ["vcpkg"]             # v2 scope unless reopened

[exec.host]
provider = "host"

[matrix.default]
platforms = ["linux-x64"]

[tasks.copy_assets]
kind = "copy"
from = ["web/dist/"]
to = "out/www/"
exclude = ["**/*.map"]
needs = ["target:host#build"]
platforms = ["linux-x64"]

[tasks.link_lib]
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
needs = ["target:host#test", "task:gen_bindings", "task:copy_assets", "task:link_lib"]
```

### Tasks and Operations

- `native`: alias/forwarding to an adapter verb; no duplicated build semantics.
- `copy`: workspace-confined file/dir copy (globs/exclude, symlink rules, atomic
  `replace`, permissions, declared outputs).
- `link`: filesystem symlink/hardlink staging (not compiler/linker); workspace-confined,
  same-filesystem hardlinks, atomic replace, explicit permission/cross-device diagnostics,
  never silently copied.
- `exec`: command argument array (no shell/`$` expansion, optional ExecProvider) or
  workspace scripts with `runtime = "js"` (embedded QuickJS, optional literal `args`).
  No multi-line shell text in TOML; platform shell commands are explicit command/script
  tasks with platform filters.
- Built-in operations share one Rust operation registry exposed as TOML tasks, leaf CLI
  commands (`polyorch fs copy`/`fs link`), and JS host bindings (`polyorch.fs.*`, `.d.ts`).
  No archive/package format is built-in; adapters/`exec` invoke native packagers.
- Environment/security (D60/A4): default minimal provider env + literal `env`; host vars
  only via `pass_env`; secrets only via `secrets` (missing fails; values redacted; names
  recorded); precedence `task.env` > `secrets`/`pass_env` > provider env > platform
  defaults; no implicit global hooks; inputs/outputs declared for audit/provenance (no v1
  task-result caching).

## Locked and Frozen Modes

- **default:** may resolve providers, write the lock atomically, and materialize
  environments through providers.
- **`--locked`:** lock must match manifest/inputs/native locks/resolution; never writes the
  lock; may materialize missing locked environments/download locked packages; explicit
  `system`/non-hermetic is allowed but recorded `hermetic: false`; no implicit tool
  downloads.
- **`--frozen`:** locked behavior plus no network/downloads/installs/environment writes and
  hermetic-only state; locked tools/environments must already exist; dev overrides
  rejected; embedded QuickJS needs no interpreter download.

`polyorch.lock` records resolution/plan only and never artifact content digests. See
[`../architecture.md`](../architecture.md) §6 and
[`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §4.

## Related Docs

- [`../architecture.md`](../architecture.md)
- [`./adapters.md`](./adapters.md)
- [`./environment.md`](./environment.md)
- [`./outline.md`](./outline.md)
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §3, §7

## External Source Notes (C2)

- RFC 8785 JSON Canonicalization Scheme — https://www.rfc-editor.org/rfc/rfc8785.html
- JSON-RPC 2.0 — https://www.jsonrpc.org/specification
- QuickJS (embedded JS engine) — https://bellard.org/quickjs/ (2026-12-21)
- Platform prerequisite practice (PEP 600 glibc tags; Pixi virtual packages) — https://peps.python.org/pep-0600/, https://pixi.prefix.dev/latest/workspace/system_requirements (2026-12-21)
