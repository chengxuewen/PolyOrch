# Target Surface Inventory (Planned)

> Part of the [module reference](./00-overview.md). This is the **planned next-generation
> contract surface** (D56-D62); nothing here is implemented yet. The old-line CMake
> helper function inventory is historical and lives in git history/old branch; the new
> core does not expose the old CMake compatibility APIs.

## CLI Commands and Flags (v1 target)

| Surface | Detail |
|---|---|
| Query commands | `graph`, `list`, `describe <target>`, `plan <task>`, `doctor`, `env show <target>`, `artifacts`, `explain <target>`, `schema` — `--json` emits single JSON `{schemaVersion, command, data, diagnostics}` |
| Execution commands | `build <target>`, `test <target>`, `pack`, `run`, `env install --locked` — `--json` emits NDJSON events; `--dry-run` prints resolved plan without execution |
| Leaf built-in ops | `polyorch fs copy ...`, `polyorch fs link ...` — same Rust operation registry as TOML tasks and JS host bindings; no scheduler lock/orchestration events |
| Global flags | `--json`, `--locked`, `--frozen`, `--platform`, `--manifest <path>`, `--dry-run`, `--no-color`, dev override `--source <path>` / `POLYORCH_DEV_SOURCE` |
| Non-v1 surfaces | No TUI/Web/IDE crate in v1; MCP server adapter is Phase 2 (before dedicated IDE plugin); TUI thin client Phase 2; future Web serve loopback/read-only with token for writes; no DAP/LSP/full Docker UI; no cache-miss explain before cache exists |

## `polyorch.toml` Surface (Schema v1 draft)

Top-level tables: `[workspace]`, `[defaults]`, `[targets.<id>]`, `[env.<id>]`,
`[deps.<id>]`, `[exec.<id>]`, `[matrix.<id>]`, `[tasks.<id>]`.

| Element | Fields / contract |
|---|---|
| Workspace | `name`, `schema` (integer), `polyorch` semver requirement, optional `version` |
| Target | `id` key, `adapter` (one primary), `manifest` path, optional `preset`/`kind`, `env`/`exec`/`deps` binding ids, `needs` typed refs, `platforms`, `metadata`; no compiler flags/dependency versions |
| Typed `needs` | `target:<id>`, `target:<id>#<verb>`, `task:<id>`, `artifact:<target>/<artifact-id>`; no auto cross-target inference |
| Task kinds | `native`, `copy`, `link` (`mode = symlink|hardlink`), `exec` command array or JS/ES module with `runtime = "js"` + optional literal `args`; `inputs`/`outputs`/`cwd`/`env`/`pass_env`/`secrets`/`platforms`/`needs` |
| Rejected in v1 | Unknown keys, absolute/escaping paths, build-semantic fields outside tasks, multiple primary adapters, duplicate ids/refs/cycles, `[workspace] members`, singular `[target.*]`, untyped mixed `deps`, target-level `outputs`, TOML condition/variable interpolation |

See [`../derived/cli.md`](../derived/cli.md) for the illustrative full example.

## Lockfile and Schemas

| Artifact | Content / version |
|---|---|
| `polyorch.lock` (`schemaVersion`) | Deterministic canonical JSON resolution/plan only: PolyOrch version, workspace/target-graph digests, platform matrix, adapter/provider versions, native lock paths/digests, environment snapshots (including embedded QuickJS engine reference), tool source/path/digest, artifact plan ids/kinds/selectors; **no output content digests** |
| `polyorch.schema.json` | Config JSON Schema export (`schema` integer version) |
| `polyorch-lock.schema.json` | Lock JSON Schema export |
| `events.schema.json` | NDJSON event envelopes (`runStarted`, `taskStarted`, `taskLog`, `taskDiagnostic`, `taskArtifact`, `taskFinished`, `runFinished`; monotonic `seq`, `taskId`, final exitCode) |
| `diagnostics.json` | Immutable diagnostic code registry `{code, severity, area, summary, explanation, replacement?}`; codes `POLYORCH_<AREA>_<SLUG>`; fixed AREA set |
| Schema evolution | Four independent integer versions; same-major additive only/unknown tolerated; breaking changes require major/schemaVersion bump + migration notes; explicit `polyorch migrate` (future) |

## Embedded JS Host Surface (v1 target)

- Script token `runtime = "js"` selects embedded QuickJS (pinned/vendored/static); JS/ES
  modules are executed in a self-spawned same-binary isolated runner subprocess with
  captured logs/exit, cancellation/process-tree cleanup, and time/instruction/memory
  limits.
- Host bindings from the single operation registry: `polyorch.fs.copy`,
  `polyorch.fs.link` (workspace-confined; generated `.d.ts`). Task context is read-only.
- **Not exposed in v1:** arbitrary shell execution, arbitrary child-process spawning,
  network access, host environment/credential access beyond explicit task allowlists, OS
  sandbox guarantees.
- Native tools/packagers are invoked by separate adapter `pack`/`install` or `exec` command
  tasks, not by reimplementing packaging in JavaScript or Rust core.

## Built-in Operations and Extension Faces

| Surface | v1 | Later |
|---|---|---|
| Built-in ops | `fs.copy`, `fs.link` (single Rust registry; TOML/leaf CLI/JS host) | Further atomics only via explicit ruling/operation registry |
| BuildAdapter | `cmake`, `cargo`, `process` | Phase 2b order: Python PEP 517/uv → Node/pnpm → dotnet/NuGet → Gradle/Android → Flutter/Dart → SwiftPM/xcodebuild → Colcon/ROS 2; LuaRocks real rockspec; Xrepo real demand |
| EnvironmentProvider | `pixi` + explicit `system` fallback (`non-hermetic`); host-first discovery | Phase 2 narrow managed store `pixi`/optional `uv`; later conda/SDK providers |
| DependencyProvider | none | Phase 2a vcpkg/Conan (native manifests/locks truth); optional Xrepo real demand |
| ExecutionProvider | `host` | Phase 2a Docker/Podman (digest/image/mount/Uid/platform; image packaging separate artifact task) |
| Third-party protocol | internal seam + fake fixtures only | Phase 2 JSON-RPC 2.0/stdio freeze gate: explicit cancellation, no batch, no reverse requests, version negotiation, limits/timeouts/crash/EOF/backpressure |
| Reserved extension faces | none | CacheBackend/BundleStore only if Phase 3 Bundle/CAS trigger fires + new ruling |

## Related Documents

- [`./01-contract.md`](./01-contract.md)
- [`../derived/cli.md`](../derived/cli.md)
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §3, §4, §7
- [`../plans/next-gen-orchestrator/PLAN.md`](../plans/next-gen-orchestrator/PLAN.md) §5, §10
