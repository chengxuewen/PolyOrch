# Target Surface Inventory (Planned)

> Part of the [module reference](./00-overview.md). **Planned next-generation contract
> surface** (D56-D65); nothing here is implemented yet. Old-line CMake helper inventory is
> historical (git history/old branch); new core exposes no CMake compatibility APIs.

## CLI Commands and Flags (v1 target; D64 #11/#13)

| Surface | Detail |
|---|---|
| Query commands | `graph`, `list`, `describe <selector>`, `plan <selector>`, `doctor`, `env show <target\|env-id>`, `artifacts`, `explain <selector>`, `dependents <selector>`, `schema` — `--json` always emits single JSON `{schemaVersion, command, data, diagnostics}` (failures `data:null` + diagnostics + matching exit) |
| Execution commands | `build <target-selector>`, `test <target-selector>`, `pack <target-selector>`, `run <target-or-task-selector>`, `clean <target-selector>`, `env install [--locked\|--frozen] [env-id...]`, `init` — `--json` always emits NDJSON ending `runFinished` (pre-run failure emits terminal `runFinished` only); `--dry-run` read-only plan alias |
| Leaf built-in ops | `polyorch fs copy --from <path>... --to <path> [--exclude <glob>...] [--replace] [--json]`; `polyorch fs link --mode symlink\|hardlink --from <path> --to <path> [--replace] [--json]` — same core registry/locking, single JSON envelope, validation exit 2/runtime I/O exit 1 |
| Selectors | `target:<id>`, `target:<id>#<verb>` (build/test/pack/clean/run; default build), `task:<id>`, `artifact:<target>/<artifact-id>`; bare `<id>` only when unique |
| Global flags | `--json`, `--locked`, `--frozen` (mutually exclusive; frozen implies locked), `--platform <canonical-id>`, `--manifest <path>` (config path), `--dry-run`, `--plain` (TUI line-mode fallback), `--no-mouse` (TUI-only mouse capture off, no-op CLI/line), `--no-color` (TUI-only color off; non-empty `NO_COLOR`; no-op CLI/line), `--verbose`/log level, dev override `--source <path>`/`POLYORCH_DEV_SOURCE`; `--jobs <auto|1..=256>` (total CPU budget; default auto 2/3 effective CPUs), `--workers <auto|1..=jobs>` (outer active wrapper cap; default auto = jobs), `--keep-going`, `--event-schema-version` phase-marked/rejected in v1 when unsupported |
| Non-v1 surfaces | Original v1 boundary: no TUI/Web/IDE crate; MCP server adapter Phase 2a-2 after contract stability; TUI thin frontend Phase 2b (D78 executable line/streaming + D80 full-screen UI + D81 responsive Workspace Outline Targets+Tasks with Needs/Used by, mouse/SGR scrollbar drag, log wrap/follow, Action Palette via `ratatui`/crossterm in the terminal alternate screen and `--plain`/disabled line fallback; no duplicate engine/credentials); IDE thin CLI/JSON adapter Phase 2c; Web deferred (loopback/read-only + token for writes); no DAP/LSP/full Docker UI; no cache-miss explain before cache exists; no managed `tool`/`migrate` in v1 (Phase 2a-2/ future) |
| Output/exit contract | Query/leaf JSON single doc; execution NDJSON event types/payload fields fixed in `events.schema.json` (runStarted/taskStarted/taskLog/taskDiagnostic/taskArtifact/taskFinished/runFinished), bounded stdout backpressure coalesces taskLog only, lifecycle/diagnostic never dropped; exit/status matrix 0 success/partial-SKIP-success, 1 task/timeout/cancel/panic failure (Phase 2 keep-going), 2 usage/config/schema/lock/frozen/tool-missing/platform prerequisite/plugin invalid (unknown platform 2), 3 valid unsupported capability no task run |

## `polyorch.toml` Surface (Schema v1, closed per D64 #4)

Top-level tables: `[workspace]`, `[defaults]`, `[parallel]`, `[targets.<id>]`, `[env.<id>]`,
`[deps.<id>]`, `[exec.<id>]`, `[platform_sets.<id>]`, `[tasks.<id>]`, `[plugins.<id>]`.

| Element | Fields / contract |
|---|---|
| Workspace | `name`, `schema` (integer 1), `polyorch` semver requirement, optional `version` |
| Target | key id, `adapter` (one primary), `manifest` path, typed adapter selectors (CMake preset/native_target; Cargo package/profile/features native names), single `env`/`exec` binding ids and optional `deps`, `needs` typed refs, `platforms` list or `platform_set`, optional `requires_host`, typed `description`/`labels` (no free-form metadata); no compiler flags/dependency versions |
| Bindings | `[env.<id>] provider = "pixi"` + `manifest`/`lockfile`/`environment` fields, or explicit `provider = "system"`; `[exec.<id>] provider = "host"`; `[deps.<id>] provider = "vcpkg"` Phase 2a-2; one provider per binding, no fallback lists |
| Platform sets | `[platform_sets.<id>] platforms = ["linux-x64", ...]` pure named list; target/task `platform_set = "<id>"`; no template/condition/interpolation |
| Plugins | `[plugins.<id>] kind = adapter\|environment\|dependency\|execution`, explicit `command` array (no shell/PATH/download), optional `env`/`pass_env`/`secrets`; lock/provenance identity + local digest verification (D64 #12) |
| Typed `needs` | `target:<id>` (default build), `target:<id>#<verb>`, `task:<id>`, `artifact:<target>/<artifact-id>`; canonical artifact ref grammar; no auto cross-target inference |
| Task kinds | `native` (`target`+`verb`); `group` (`needs` only); `copy` (`from`/`to`/`exclude`/`replace`; `to` output; fd-relative confinement, fixed glob dialect, atomic only file/symlink/empty dir); `link` (`mode`/`from`/`to`/`replace`; symlink/hardlink rules, never silent copy); `exec` command array XOR JS/ES module `runtime = "js"` + literal `args`; common: `inputs`/`outputs`/`cwd`/literal `env`/`pass_env`/`secrets`/`platforms`/`platform_set`/`needs`/`timeout`/`exclusive`/`limits` |
| Rejected in v1 | Unknown keys, absolute/escaping paths, build-semantic fields outside allowed tables, multiple primary adapters, duplicate ids/edges/refs/cycles/ambiguous bare ids, free-form `metadata`, `[workspace] members`, singular `[target.*]`, untyped mixed `deps`, target outputs, TOML conditions/interpolation, matrix/template expressions |

See [`../derived/cli.md`](../derived/cli.md) for illustrative v1-valid example.

## Lockfile, Schemas, Diagnostics

| Artifact | Content / version |
|---|---|
| `polyorch.lock` (`schemaVersion`) | Portable deterministic per-platform resolution/plan only: informational `generatedBy` (excluded identity), explicit input digests, per-platform target graph digest/adapter contract ids/provider lock identities/logical tool identities/env snapshot incl. QuickJS 2026-06-04+snapshot/artifact plan; no output content digests, no host paths/digests; JCS canonical/reformat-invariant; host A validates host B; patch upgrades no churn |
| `polyorch.schema.json` | Config JSON Schema (`schema` integer, strict unknown keys; additive optional fields only with raised `polyorch` requirement; breaking bumps schema/migrate) |
| `polyorch-lock.schema.json` | Lock JSON Schema (`schemaVersion`; additive non-semantic only; semantic changes bump) |
| `query.schema.json` | Query envelope + per-command `data` shapes |
| `events.schema.json` | NDJSON event envelopes/payloads/status enums (`runStarted`, `taskStarted`, `taskLog`, `taskDiagnostic`, `taskArtifact`, `taskFinished`, `runFinished`; seq monotonic; timestamps; timestamps ignored in deterministic tests) |
| `diagnostics.json` + `diagnostics.schema.json` | Immutable registry `{schemaVersion:1, codes:[{code,severity,area,summary,explanation,help?,replacement?}]}` (98 initial codes) + schema; emitted object `{code,severity,message,help?,target?,task?,related?,detail?}`; fixed AREA set; CI coverage gate |
| `provenance.schema.json` | Provenance + artifact records schema/version; core-computed canonical tree SHA-256; secret names only; release/dev/unverified markers; per-run private dir |
| Evolution | Four independent integer versions (config `schema`, lock `schemaVersion`, machine interface query/event/diagnostic `schemaVersion`, provenance/artifact `schemaVersion`); machine readers ignore unknown fields/events/enums; breaking bumps + migration/dual-emit; `polyorch schema --json` exports all |

## Embedded JS Host Surface (v1 target; D64 #7)

- `runtime = "js"` selects embedded official QuickJS `2026-06-04` snapshot; JS/ES modules
  in self-spawned same-binary isolated runner subprocess with logs/exit/cancellation/
  process-tree cleanup; default limits 60 s/256 MiB/1 MiB stack/interrupt ticks/16 MiB
  buffer overridable via task `timeout`/`limits`; deterministic UTC/locale/clock/PRNG.
- Host API `polyorch.fs`: `copy`/`link` (shared registry) + `readFile`/`writeFile`
  (workspace read; write only under declared outputs, atomic temp+rename)/`mkdir`/
  `readDir`/`stat`/`remove`/`rename`; read-only `polyorch.task` context + `polyorch.log`;
  generated `polyorch.d.ts` from same interface schema and checked. Runner is resource/
  fault isolation not OS sandbox.
- Module resolution: relative workspace ES modules only; reject bare/node_modules/absolute/
  `..`/escaping symlink; dynamic import same rules; per-task cache.
- **Not exposed in v1:** arbitrary shell/child-process/network, `std`/`os` modules,
  bytecode, host env/credentials beyond explicit task allowlists, OS sandbox guarantees.
- QuickJS security: snapshot digest/LICENSE/patches/fuzz/ASan/UBSan/CVE/update ownership
  and third-party notices (D64 #6).

## Built-in Operations and Extension Faces

| Surface | v1 | Later |
|---|---|---|
| Built-in ops | `fs.copy`, `fs.link` single Rust registry on fd-relative layer; TOML/leaf CLI/JS host + `.d.ts`; host fs primitives share layer; secure archive extraction/tool-store/wrapper rules | Further atomics only via explicit ruling/registry |
| BuildAdapter | `cmake`, `cargo`, `process` with capability cards/readonly-config probes/native selectors | Phase 2b: Python PEP 517/uv -> Node/pnpm -> dotnet/NuGet -> Gradle/Android -> Flutter/Dart -> SwiftPM/xcodebuild -> Colcon/ROS 2; LuaRocks real rockspec |
| EnvironmentProvider | `pixi` typed fields + explicit `system` (`locked:false`, non-hermetic); host-first discovery; no provider fallback lists | Phase 2a-2 narrow managed store `pixi`/optional `uv`/pinned `vcpkg` bundle + conda provider; SDK later |
| DependencyProvider | none | Phase 2a-2 vcpkg/Conan via contribution protocol (env/toolchain/prefix/lock identity, conflict diagnostics); Xrepo Phase 2b only on recorded real demand |
| ExecutionProvider | host | Phase 2a-2 Docker/Podman digest/image/mount/UID/platform; host-side copy/link; image packaging separate task |
| Third-party protocol/plugins | internal seam + fake fixtures only; `[plugins.<id>]` schema/prep | Phase 2a-1 four-face JSON-RPC 2.0/stdio spec freeze gate + fake external fixtures/negative tests; explicit command/clean env/secrets, lock/local digest verify, trust=project code, core recompute metadata |
| Reserved extension faces | none | CacheBackend/BundleStore only if Phase 3 Bundle/CAS trigger fires + new ruling |

## Related Documents

- [`./00-overview.md`](./00-overview.md)
- [`./01-contract.md`](./01-contract.md)
- [`./03-error-model.md`](./03-error-model.md)
- [`../derived/cli.md`](../derived/cli.md)
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §3, §4, §7
- [`../plans/next-gen-orchestrator/PLAN.md`](../plans/next-gen-orchestrator/PLAN.md) §10
