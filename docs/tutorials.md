# PolyOrch Tutorials

> **Target workflow guide — not executable yet.** These tutorials describe the planned
> Phase 1 (v0.1.0) workflows and contracts from D56-D62. The next-generation
> implementation has not started; the old CMake helper surface on this branch is
> maintenance-only (D61/R1), and its historical tutorial content is retained in git
> history/old line. Commands and examples below are target contracts, not claims of
> shipped behavior.

## Who This Is For

Contributors and early adopters who want to understand how the replacement `polyorch` CLI
is intended to be configured, invoked, and verified on Linux x64 + Pixi before
implementation begins. Exact behavior is normative in
[`./plans/next-gen-orchestrator/DESIGN.md`](./plans/next-gen-orchestrator/DESIGN.md) and
[`./plans/next-gen-orchestrator/PLAN.md`](./plans/next-gen-orchestrator/PLAN.md).

## 1. Model in One Minute

- Native tools keep authority: CMake/Cargo/... build, link, package, and resolve their own
  internal dependencies and native locks.
- `polyorch.toml` holds static orchestration/connection facts only: targets mapped to
  native manifests, primary adapter, explicit `env`/`deps`/`exec` bindings, typed `needs`,
  platform filters, and tasks.
- Cross-target edges are explicit typed `needs` (`target:`, `task:`, `artifact:`); no
  implicit manifest inference or TOML condition language.
- Built-in deterministic tasks are `copy` and filesystem `link`; packaging formats stay
  with native tools/adapters.
- Orchestration scripts are JS/ES modules (`runtime = "js"`) executed by embedded QuickJS
  in an isolated same-binary runner; no external Python/Node/Lua orchestration runtime.
- One Rust operation registry exposes `copy`/`link` as TOML tasks, leaf CLI commands
  (`polyorch fs copy`/`fs link`), and JS host bindings (`polyorch.fs.*`).

## 2. A Minimal Workspace (Target Contract)

```text
acme/
├── polyorch.toml
├── native/CMakePresets.json          # native CMake project (authoritative)
├── crates/host/Cargo.toml            # native cargo project (authoritative)
├── web/package.json                  # future/Phase 2b adapter target (illustrative)
├── tools/gen_bindings.js             # embedded QuickJS task script
└── idl/
```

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
platforms = ["linux-x64"]

[targets.host]
adapter = "cargo"
manifest = "crates/host/Cargo.toml"
needs = ["target:cpp_core"]

[env.dev]
providers = ["pixi"]

[exec.host]
provider = "host"

[matrix.default]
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

[tasks.copy_assets]
kind = "copy"
from = ["web/dist/"]
to = "out/www/"
needs = ["target:host#build"]
platforms = ["linux-x64"]

[tasks.link_lib]
kind = "link"
mode = "symlink"
from = "build/libengine.so.1"
to = "out/lib/libengine.so"
needs = ["target:cpp_core#build"]
platforms = ["linux-x64"]
```

Validation fails on unknown keys, absolute/escaping paths, build-semantic fields outside
tasks, duplicate/missing ids, unknown refs, bad bindings, and cycles.

## 3. Query, Plan, and Build (Target CLI)

```bash
polyorch graph --json
polyorch list --json
polyorch describe cpp_core --json
polyorch plan build --json
polyorch build host --dry-run
polyorch build host --json
polyorch test host --json
polyorch doctor
polyorch explain host
```

- Query commands with `--json` emit a single JSON envelope
  `{schemaVersion, command, data, diagnostics}`.
- Execution commands with `--json` emit NDJSON events (`runStarted`, `taskStarted`,
  `taskLog`, `taskDiagnostic`, `taskArtifact`, `taskFinished`, `runFinished`) with monotonic
  `seq` and `taskId`; logs go to files, stdout is structured only.
- `plan` and `--dry-run` show the resolved plan (commands, cwd, redacted env policy,
  inputs/outputs, bindings, platform) without executing.
- v1 scheduler is deterministic sequential topological execution; native tools keep their
  own internal parallelism; `--jobs` >1 is rejected until Phase 2.

## 4. Locked and Frozen Reproducibility

The default command may resolve providers, write `polyorch.lock`, and materialize
environments through providers. For CI and reproducibility:

```bash
polyorch env install --locked     # explicit locked provisioning
polyorch build host --locked      # lock must match; never writes lock
polyorch build host --frozen      # locked + no network/download/install/writes; hermetic only
```

- `polyorch.lock` records resolution/plan only: graph/platform digests, adapter/provider
  versions and native lock hashes, environment snapshots (including embedded QuickJS
  version), tool source/path/digest, artifact plan. It never stores build-output digests.
- `--locked`/`--frozen` reject dev overrides (`--source`, `POLYORCH_DEV_SOURCE`,
  `.polyorch.local.toml`); `system` fallback is `non-hermetic` and rejected under
  `--frozen`; missing locked tools/environments fail before task execution.
- Canonical JSON digests use RFC 8785 JCS; lock comparison is reformat-invariant.

## 5. Built-in Operations and JS Scripts (Target Contract)

Copy/link atomics are exposed three ways from one Rust implementation:

```bash
polyorch fs copy --from build/libengine.a --to stage/lib/libengine.a
polyorch fs link --mode symlink --from build/libengine.so.1 --to out/lib/libengine.so
```

A task script (`runtime = "js"`) runs in the embedded QuickJS runner:

```js
// tools/gen_bindings.js — target host API example (not implemented yet)
const ctx = polyorch.task.context(); // read-only task context
polyorch.fs.copy({ from: "idl/schema.idl", to: "generated/schema.idl" });
// write outputs under declared paths; return nonzero/throw for failure
```

Security rules: scripts are workspace-confined via host fs/task context; no arbitrary
shell/child-process host binding in v1; no `$VAR` expansion in task fields; default clean
provider env + literal `env`, host vars only via `pass_env`, secrets only via `secrets`
(missing fails, values redacted, names recorded); precedence `task.env` > `secrets`/
`pass_env` > provider env > platform defaults; time/instruction/memory limits and process
tree cancellation; host scripts are not an OS-level sandbox (Docker/Podman ExecutionProvider
is Phase 2). Packaging/archive formats are done by adapter `pack`/native tool tasks, not by
built-in archive formats.

## 6. Diagnostics and Platform Prerequisites (Target Contract)

Exit codes: `0` success; `1` task/build failure; `2` usage/config/schema/lock/frozen/tool/
platform validation; `3` explicit SKIP. Diagnostic codes are immutable
`POLYORCH_<AREA>_<SLUG>` strings governed by `schemas/diagnostics.json`; messages are
human-readable and may change; secret values never appear.

Linux compatibility metadata is structured beside canonical platform IDs (for example
`linux-x64`): `libc: glibc|musl|static`, `glibc_min`, `libstdcxx_min` (symbol version
such as `GLIBCXX_3.4.19`), optional kernel/distro constraints. Phase 2c/3 checks compare
glibc `(major, minor)` with PEP 600 semantics, verify host `libstdc++` symbol versions,
skip libc checks for static artifacts, check musl loader rules, and fail before
execution/import with required-vs-found diagnostics (D62/S4). v1 records release/artifact
baseline prerequisites; no glibc bundling.

## 7. Dev Override and Release Pinning (Target Contract)

- Released CLI is pinned by `.polyorch-version` (exact `X.Y.Z`) and wrapper
  `tools/polyorch` (SHA-256 verify, atomic platform/version cache, offline from cache,
  no frozen download).
- Local development may use `.polyorch.local.toml` `source = "../polyorch"` (gitignored)
  or `--source`/`POLYORCH_DEV_SOURCE`; rejected under locked/frozen; provenance marked
  `dev` with commit/dirty state and never labeled release.
- v1 release trust: GitHub Releases Linux x64 archive + `.sha256` (integrity only, not
  publisher authentication); Phase 2 adds Immutable Releases, GitHub Artifact Attestations,
  and demand-driven package channels.

## 8. Where to Go Next

- [`./architecture.md`](./architecture.md) — architecture baseline and diagrams
- [`./derived/cli.md`](./derived/cli.md) — CLI/config/task reference
- [`./derived/environment.md`](./derived/environment.md) — script runtime, platforms, Linux compatibility
- [`./derived/outline.md`](./derived/outline.md) — goals, non-goals, roadmap summary
- [`./plans/next-gen-orchestrator/PLAN.md`](./plans/next-gen-orchestrator/PLAN.md) — Phase 0-3 acceptance and open items
- [`./plans/next-gen-orchestrator/DESIGN.md`](./plans/next-gen-orchestrator/DESIGN.md) — normative schemas/contracts
- [`./plans/next-gen-orchestrator/WHITEPAPER.md`](./plans/next-gen-orchestrator/WHITEPAPER.md) — decisions D56-D62 and history

## External Source Notes (C2)

- QuickJS — https://bellard.org/quickjs/ (2026-12-21)
- RFC 8785 JCS — https://www.rfc-editor.org/rfc/rfc8785.html; JSON-RPC 2.0 — https://www.jsonrpc.org/specification
- PEP 600 glibc compatibility tags — https://peps.python.org/pep-0600/ (2026-12-21)
- Pixi environment/lock docs — https://pixi.sh/latest/workspace/lockfile, https://pixi.prefix.dev/latest/workspace/multi_platform_configuration (2026-12-21)
