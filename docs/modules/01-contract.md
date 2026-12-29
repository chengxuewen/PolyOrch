# The PolyOrch Contract

> Part of the [module reference](./00-overview.md). Target contracts for the next-generation
> implementation (D56-D65); Phase 0a foundation/draft contracts are in progress on `next`
> and implementation starts after G0b freeze. Normative requirements live in
> [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md).

## Authority Boundary

- **Native manifests own native configuration and internal dependencies.** Cargo.toml/
  Cargo.lock, CMakeLists/CMakePresets, pyproject.toml/uv.lock, package.json/pnpm-lock,
  vcpkg.json/baseline, conan.lock/profiles remain authoritative. PolyOrch never transcribes
  compiler flags, dependency versions, link options, package resolution rules into
  `polyorch.toml`.
- **PolyOrch owns orchestration facts.** Closed static TOML schema v1: targets mapped to
  native manifests, primary adapters + typed adapter selectors (native preset/package/
  profile/features names only), single-provider `env`/`deps`/`exec` bindings or defaults,
  typed `needs`, inline `platforms` or `platform_set`, `requires_host`, tasks, and
  `[plugins.<id>]`. No free-form `metadata` bag.
- **Cross-target edges and artifact handoff are explicit.** Ref grammar: `target:<id>`
  (default verb build), `target:<id>#<verb>` (adapter-declared build/test/pack/clean/run),
  `task:<id>`, `artifact:<target>/<artifact-id>` (canonical artifact ref everywhere;
  `<artifact-id>` validated adapter key grammar). Producer declares locator; consumer
  declares explicit artifact need/binding; no implicit manifest inference/path guessing/
  `$VAR` interpolation; adapters never auto-infer cross-target edges (D62/S6, D64 #3).
- **Static config only (D64 #4):** no `[workspace] members`, singular `[target.*]`,
  untyped mixed `deps`, target outputs, free-form metadata, provider fallback lists, TOML
  conditions/interpolation; `[platform_sets.<id>]` is pure named platform list only.
  Unknown keys/absolute paths/commands outside task/process descriptors/cycles/duplicates/
  ambiguous bare ids fail validation.

## Task and Operation Contract

| Task kind | Contract |
|---|---|
| `native` | `target` + `verb` forward to adapter; no duplicated build semantics |
| `group` | `needs` only aggregation/gate (no command/outputs) |
| `copy` | `from`/`to`/`exclude`/`replace`; `to` is declared output; fd-relative confinement (openat2/dirfd fallback), reject special/multi-link sources, symlink inside-workspace rule, fixed glob dialect, no directory merge, non-empty destination fails, `replace` atomic only file/symlink/empty dir via same-parent temp+rename, exec bits preserved/setuid-stripped, no owner/xattr/ACL copy |
| `link` | `mode = symlink|hardlink`, `from`/`to`/`replace`; workspace-confined, symlink target normalized inside workspace, hardlink same-filesystem regular file only, atomic replace rules as copy, explicit permission/cross-device diagnostics, never silently copied |
| `exec` command | Argument array no implicit shell/`$`/glob expansion; workspace-confined cwd; optional ExecutionProvider; outputs under declared paths |
| `exec` script | Workspace-relative JS/ES module with `runtime = "js"`, optional literal `args`; embedded official QuickJS 2026-06-04 isolated runner; no arbitrary shell/child-process/network binding |

- **Single operation registry:** one Rust implementation/schema/diagnostics for `fs.copy`
  and `fs.link`, exposed uniformly as TOML task, leaf CLI (`polyorch fs copy|link`), and
  embedded JS host binding (`polyorch.fs.*`, generated `.d.ts`); parity tests across entry
  points. Host fs primitives (`readFile`/writeFile only declared outputs/`mkdir`/`readDir`/
  `stat`/`remove`/`rename`) share the same core fd-relative file layer and diagnostics.
- **Packaging/archive formats and compiler/linker steps are not built-in operations.**
  Adapters (`pack`/`install`) or `exec`/process manifests invoke native packagers; JS
  scripts generate layouts/manifests; no tar/zip/wheel/container implementation in core.
- **Environment/security (D64 #10):** default clean provider env + literal `env`; host
  vars only `pass_env` (missing fails hard); secrets only `secrets` (missing fails);
  precedence `task.env` > `secrets` > `pass_env` > provider env > platform defaults; no
  implicit hooks; multi-line shell text not embedded in TOML. Streaming literal redaction
  of declared secret values in textual logs/events/diagnostics/errors before persistence/
  emission with bounded overlap buffer `<redacted:NAME>`; documented limits: encoded/
  transformed/binary output and task-written artifacts not guaranteed (rotate on leak);
  secret names only in provenance, values never in lock/config/provenance/events.
- **Inputs/outputs/cache readiness:** declared for audit/provenance and frozen action-
  descriptor/cache-key-version fields; v1 does not implement task-result caching or cache-
  miss explanation; `explain`/`dependents` cover graph/dependency/planning/blocking/
  reverse graph. Dirty/untracked/submodule sources and dev overrides are allowed for
  normal execution with warning diagnostics and provenance origin `dev`; only a clean
  exact-tagged commit with matching lock produces a `release` marker (git porcelain-v2
  checks at start/end plus tracked config/lock/scripts; custom tasks participate in
  release only as committed config/lock).

## Script Runtime and Host API (D64 #6/#7)

- Single stack: pinned official Bellard QuickJS `2026-06-04` snapshot, vendored with
  digest/LICENSE/patches, statically linked in `polyorch` (build-time C compiler only;
  release self-contained/offline). Bytecode and `std`/`os` modules disabled; no external
  Python/Node/Lua runtime; Boa rejected; Starlark backlog.
- Runner: self-spawned same-binary subprocess; captured logs/exit; cancellation/process-
  tree cleanup; default limits time 60 s (task `timeout` overrides), memory 256 MiB, C
  stack 1 MiB, interrupt-tick quota documented, log/event buffer 16 MiB; sync host fs API;
  deterministic profile fixed UTC/locale + controlled clock/seeded PRNG; non-zero/throw/
  rejection maps to exit 1 + stable diagnostic; redacted logs/errors; runner is resource/
  fault isolation not OS security sandbox.
- Modules: ES `.js`/`.mjs` only, relative workspace imports only (reject bare/
  node_modules/absolute/`..`/escaping symlink); dynamic import same rules; per-task
  runtime/module cache.
- Host API: `polyorch.fs.copy/link` (shared registry) + minimal read/write/mkdir/readDir/
  stat/remove/rename with workspace read and writes ONLY under declared outputs; read-only
  `polyorch.task` context (id/kind/cwd/platform/inputs/outputs/args/authorized env+secret
  names/values); `polyorch.log`/console; `polyorch.d.ts` generated from interface schema
  and checked.
- Provenance records script path/digest, QuickJS/PolyOrch version, env snapshot, canonical
  input/output digests, platform prerequisites, secret names only.

## Extension Faces and Plugin Contract (D64 #3/#5/#12)

- **BuildAdapter:** capability card (`verbs`, `readonly_probe`, `probe_requires_configure`,
  `supports_job_hint`, cancel/events/limits/secrets, contribution kinds, declares_outputs,
  network_required, contract version); operations probe_readonly/configure/graph/plan/
  build/test/pack/clean/run/artifacts. CMake out-of-tree enforced/source-tree binaryDir
  rejected/File API configure explicit/native selectors/artifact locators/pack staging;
  Cargo package/profile/features native validation/`--locked`/`--offline` mapping/stable
  JSON messages; process manifest reuses task schema subset. Phase 2b adapter order Python
  PEP 517/uv -> Node/pnpm -> dotnet/NuGet -> Gradle/Android -> Flutter/Dart -> SwiftPM/
  xcodebuild -> Colcon/ROS 2; LuaRocks real rockspec; Xrepo Phase 2b only on recorded real demand.
- **Toolchain/EnvironmentProvider:** single provider binding; Pixi typed `manifest`/
  `lockfile`/`environment` (native manifests/locks truth, never rewritten); host-first
  discovery recorded; explicit `system` (`locked: false`, non-hermetic, frozen-rejected);
  narrow Phase 2a-2 managed store pixi/optional uv (explicit, pinned catalog URL+SHA-256,
  atomic locked cache, verify/remove, frozen verify-only, no implicit downloads/plugin
  binaries); provider contribution protocol; no mode selector/implicit adapter default/
  rustup-mise-proto delegation/managed compilers/toolchain Bundle.
- **DependencyProvider:** v1 none; Phase 2a-2 vcpkg/Conan native manifests/locks truth,
  typed contributions (env/toolchain/prefix/lock identity) with conflict diagnostics, no
  second package lock; Xrepo Phase 2b only on recorded real demand (not Phase 2a-2).
- **ExecutionProvider:** host v1; Phase 2a-2 Docker/Podman digest image/mount/UID/network/
  platform; copy/link/host fs primitives always host-side; container sees mounted workspace;
  image packaging separate artifact task.
- **Third-party plugins (Phase 2a-1 gate):** `[plugins.<id>]` explicit command array (no
  shell/PATH/download), clean env + explicit pass_env/secrets; lock/provenance logical
  identity + local executable digest verification; trust equal to project code (no host
  sandbox); core recomputes metadata/digests/owns authoritative events/diagnostics/exit;
  four-face JSON-RPC 2.0/stdio spec (lifecycle/version/capability, methods `adapter/*`/
  `env/*`/`dep/*`/`exec/*`, `$/event` notifications, `$/cancelRequest` response/race,
  fixed errors + diagnostic mapping, limits, no batch/reverse requests) frozen only after
  four-face fake fixtures/negative tests pass. No dynamic-library ABI in v1; CacheBackend/
  BundleStore not v1/Phase 2 extension faces.

## Platform and Linux Compatibility Contract

- Canonical `os-arch` IDs (`linux-x64`, `linux-arm64`, `macos-x64`, `macos-arm64`,
  `windows-x64`, `android-arm64`, `ios-arm64`) map to Rust triples/Pixi subdirs/CMake
  names at boundaries; v1 validates `linux-x64`; Phase 2c order Linux arm64 -> macOS ->
  Windows with named CI runner ownership/evidence; unsupported valid capability SKIP exit
  3; unknown platform exit 2; prerequisites unmet exit 2; `requires_host` enforced; no
  arch-first rename, no loongarch64/riscv64 claims without CI.
- Optional additive structured prerequisites beside ID: `libc: glibc|musl|static`,
  `glibc_min`, `libstdcxx` symbol-version floors for independent GLIBCXX/CXXABI families,
  optional `linux_kernel_min`, `distro_constraint` (default None; os-release), later
  macOS/MSVC minimums. Distribution/package names never in platform IDs.
- Phase 2c/3 checks: glibc `(major,minor)` PEP 600 comparison, host libstdc++ symbol
  versions, static/musl rules, optional kernel/distro, ELF inspection (`PT_INTERP`/
  `DT_NEEDED`/`.gnu.version_r`/e_machine/class) or explicit declarations (raise not
  lower), stable PLATFORM diagnostics before execution/import; release measured baseline +
  unconditional pinned old-glibc smoke; no glibc bundling.

## Lock, Modes, Provenance, Schemas, Diagnostics (D64 #1/#2/#10/#11)

- `polyorch.lock` portable per-platform resolution/plan only (schemaVersion, informational
  generatedBy excluded from identity, explicit input digests, per-platform graph digest/
  adapter contract ids/provider lock identities/logical tool identities/env snapshot incl.
  concrete QuickJS version+snapshot/artifact plan); no output content digests, no host
  paths/executable digests (local state/provenance); JCS canonical/reformat-invariant;
  host A validates on host B; patch upgrades no churn.
- Modes: default read-only probe/resolve/write lock/materialize; `--locked` lock immutable,
  may materialize locked env via `materializeLocked`; `--frozen` locked + no PolyOrch
  network/download/install/environment/lock writes + all providers locked/verified;
  `system` explicit/not silent under default/`--locked`, rejected (with all non-hermetic
  providers) under `--frozen`; dev overrides rejected; allowed writes outputs/logs/
  provenance under `.polyorch/`; host not claimed OS-hermetic; plan/dry-run read-only
  probes only; `hermetic` reserved for sandboxed execution.
- Four independent integer versions: config `schema`, lock `schemaVersion`, machine
  interface (query/event/diagnostic) `schemaVersion`, provenance/artifact `schemaVersion`;
  schema files `polyorch.schema.json`, `polyorch-lock.schema.json`, `query.schema.json`,
  `events.schema.json`, `diagnostics.json` + `diagnostics.schema.json`,
  `provenance.schema.json`; `polyorch schema --json` exports all. Config strict unknown
  keys/additive optional only with raised PolyOrch requirement; machine contracts ignore
  unknown fields/events/enum values; breaking bumps + migration/dual-emit; explicit
  `polyorch migrate`.
- Diagnostics: immutable `POLYORCH_<AREA>_<SLUG>` fixed AREA set, registry/`help`/CI
  coverage gate, messages/help editable, codes immutable, secrets never emitted; object
  `{code,severity,message,help?,target?,task?,related?,detail?}`.
- Exit/status matrix: 0 success (partial SKIP after task = success_with_skips); 1 task/
  failure/timeout/cancel/panic failure (Phase 2 keep-going); 2 usage/config/schema/lock/frozen/
  missing tool/plugin/prerequisite invalid; 3 valid unsupported capability no task run;
  unknown platform 2; runFinished matches exit; failure/validation beats skip.
- Scheduler/workspace: deterministic plan; task timeout/exclusive; cancel TERM-
  grace/KILL + process group/subreaper(+optional cgroup); D101 parallel budget:
  `--jobs` default `auto` 2/3 effective CPUs, `--workers <= jobs` outer cap; shared FIFO
  tokens are `jobs - workers` for Make/Ninja implicit-slot clients, equal-budget targets
  use fixed 1, sequential single target uses fixed `jobs`; non-cooperative/unknown outputs
  exclusive/fixed; memory admission guard `max(512 MiB, total/3)` on Linux, unavailable
  elsewhere; output/resource conflict serialization; deterministic plan/per-task event
  order only; NDJSON ends runFinished; bounded stdout backpressure coalesces taskLog only,
  lifecycle/diagnostics never drop; workspace single-writer lock fail-fast exit 2; private
  `.polyorch/runs/<run-id>/` 0700/logs 0600; queries lock-free.
- Provenance/artifacts: core-computed canonical tree SHA-256 (sorted paths/type/exec bit/
  content/symlink target; no timestamps/owner; special/multi-link rejected), core
  recomputes adapter/plugin metadata, dedicated schema/version, local provenance not
  signed; Phase 2a-2 attestations for publisher trust.

## Related Documents

- [`./00-overview.md`](./00-overview.md)
- [`./03-error-model.md`](./03-error-model.md)
- [`./06-thirdparty-face.md`](./06-thirdparty-face.md)
- [`../architecture.md`](../architecture.md)
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §2-§11

## External Source Notes (C2)

- JSON-RPC 2.0 — https://www.jsonrpc.org/specification; LSP base/cancellation — https://microsoft.github.io/language-server-protocol/specifications/specification-current (2026-12-18/21)
- RFC 8785 JSON Canonicalization Scheme — https://www.rfc-editor.org/rfc/rfc8785.html
- PEP 600 glibc tags / auditwheel — https://peps.python.org/pep-0600/, https://github.com/pypa/auditwheel (2026-12-21)
- QuickJS (official 2026-06-04, MIT) / quickjs-ng security — https://bellard.org/quickjs/, https://github.com/quickjs-ng/quickjs/blob/master/SECURITY.md (2026-12-21)
- openat2/cap-std/tarfile filters — https://man7.org/linux/man-pages/man2/openat2.2.html, https://docs.rs/cap-std/latest/cap_std/fs/index.html, https://docs.python.org/3/library/tarfile.html (2026-12-21)
