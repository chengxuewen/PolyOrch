# The PolyOrch Contract

> Part of the [module reference](./00-overview.md). These are the target contracts for the
> next-generation implementation (D56-D62); not implemented yet. Detailed normative
> requirements live in [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md).

## Authority Boundary

- **Native manifests own native configuration and internal dependencies.** Cargo.toml/
  Cargo.lock, CMakeFiles/CMakePresets, pyproject.toml/uv.lock, package.json/pnpm-lock,
  vcpkg.json/baseline, conan.lock/profiles remain the authoritative sources for their
  projects. PolyOrch never transcribes compiler flags, dependency versions, link options,
  or package resolution rules into `polyorch.toml`.
- **PolyOrch owns orchestration facts.** `polyorch.toml` declares targets mapped to native
  manifests, primary adapters, explicit `env`/`deps`/`exec` bindings, typed `needs`,
  platform filters, static matrix expansion, and tasks.
- **Cross-target edges are explicit.** Typed grammar: `target:<id>`,
  `target:<id>#<verb>`, `task:<id>`, `artifact:<target>/<artifact-id>`. Adapter `probe`/
  `graph` supplies native facts, not auto-inferred cross-target edges (D62/S6). No
  implicit filename/platform matching; cycles/duplicates/unknown refs fail validation.
- **Static config only (v1).** No `[workspace] members`, singular `[target.*]`, untyped
  mixed `deps` lists, target-level `outputs`, or TOML condition/variable interpolation.

## Task and Operation Contract

| Task kind | Contract |
|---|---|
| `native` | Forward to an adapter verb; no duplicated build semantics |
| `copy` | Workspace-confined deterministic copy: globs/exclude, no out-of-workspace/absolute/`..` escapes, symlinks not followed by default, atomic `replace`, executable bits preserved, setuid/setgid stripped, outputs under declared paths |
| `link` | Filesystem `symlink`/`hardlink` staging (not compiler/linker): workspace-confined source/destination/target, same-filesystem hardlink, atomic replace option, explicit permission/cross-device diagnostics, never silently downgraded to copy |
| `exec` command | Argument array with no implicit shell/`$` expansion; workspace-confined cwd; optional ExecutionProvider; outputs under declared paths |
| `exec` script | Workspace-relative JS/ES module (`.js`/`.mjs`) with explicit `runtime = "js"`, optional literal `args`; embedded QuickJS isolated runner; no arbitrary shell/child-process host binding |

- **Single operation registry:** every built-in atomic op (`fs.copy`, `fs.link`) has one
  Rust implementation/schema/diagnostics and is exposed uniformly as TOML task, leaf CLI
  command (`polyorch fs copy`/`fs link`), and embedded JS host binding (`polyorch.fs.*`,
  generated `.d.ts`). No duplicate PolyOrch-maintained script library; parity tests cover
  all entry points.
- **Packaging/archive formats and compiler/linker steps are not built-in operations.**
  Adapters (`pack`/`install`) or `exec` command tasks invoke native packagers; JS scripts
  generate layouts/manifests using workspace-confined host fs operations.
- **Environment/security:** default environment is provider-injected minimal platform
  variables + task literal `env`; host variables only via explicit `pass_env`; secrets
  only via explicit `secrets` (missing fails, values redacted everywhere, names recorded);
  precedence `task.env` > `secrets`/`pass_env` > provider env > platform defaults; no
  implicit global hooks; multi-line shell text is not embedded in TOML.
- **Inputs/outputs:** declared for audit/provenance; v1 does not promise task-result
  caching or `explain_cache_miss`; `why`/`explain` cover graph/dependency/planning/
  blocking. Dirty sources/dev overrides never produce release markers; custom tasks
  participate in release only as committed config/lock.

## Script Runtime and Host API

- Single v1 script stack: vendored, pinned, statically linked **QuickJS** in the `polyorch`
  binary (build-time C compiler only; release binary self-contained/offline for scripts).
  No external Python/Node/Lua orchestration runtime; Boa rejected; Starlark backlog only.
- Script tasks run in a self-spawned same-binary isolated runner subprocess with captured
  stdout/stderr/logs/exit, cancellation/process-tree cleanup, and time/instruction/memory
  limits; nonzero exit maps to task failure.
- JS host API v1 is workspace-confined fs/task context only; no arbitrary shell/child-
  process binding. Host scripts are not an OS-level sandbox; container execution is a
  Phase 2 ExecutionProvider.
- Provenance records script path/digest, embedded QuickJS/PolyOrch version, environment
  snapshot, inputs/outputs digests, platform prerequisites, and secret names only.

## Extension Faces

- **BuildAdapter:** `probe`, `graph`, `plan`, `build`, `test`, `pack`, `clean`,
  `artifacts` (capability-gated). v1: CMake, Cargo, process; Phase 2b order Python PEP
  517/uv → Node/pnpm → dotnet/NuGet → Gradle/Android → Flutter/Dart → SwiftPM/xcodebuild
  → Colcon/ROS 2; LuaRocks only real rockspec; Xrepo only real demand.
- **Toolchain/EnvironmentProvider:** v1 Pixi + explicit `system` (`non-hermetic`);
  host-first discovery (path/version recorded). Phase 2 narrow managed store `pixi`/
  optional `uv` only (pinned catalog URL+SHA-256, explicit install, atomic locked cache,
  verified frozen, no implicit downloads). No `mode` selector/implicit adapter default/
  external manager core delegation/managed compilers/toolchain Bundle (D62/S5).
- **DependencyProvider:** v1 none; Phase 2a vcpkg/Conan keeping native manifests/locks
  authoritative; no second package lock.
- **ExecutionProvider:** host v1; Phase 2a Docker/Podman digest/image/Uid/mount/platform;
  image packaging is a separate artifact task.
- **Third-party extensions (Phase 2):** external processes over JSON-RPC 2.0/stdio
  (newline-delimited; explicit `$/cancelRequest`; batch dropped/error; reverse requests
  forbidden in protocol v1; initialize negotiation; limits/timeout/crash/EOF/backpressure
  rules; protocol frozen before exposure). No dynamic-library ABI in v1. CacheBackend and
  BundleStore are not v1 extension faces (D62/S2).

## Platform and Linux Compatibility Contract

- Canonical `os-arch` IDs (`linux-x64`, `linux-arm64`, `macos-x64`, `macos-arm64`,
  `windows-x64`, `android-arm64`, `ios-arm64`) map to Rust triples/Pixi subdirs/CMake names
  at boundaries; v1 validates `linux-x64`; Phase 2c order Linux arm64 → macOS → Windows
  with CI evidence; unsupported combinations SKIP exit 3. No arch-first rename, no
  loongarch64/riscv64 claims without CI.
- Optional additive structured prerequisites beside ID: `libc: glibc|musl|static`,
  `glibc_min`, `libstdcxx_min` (symbol version), optional `linux_kernel_min`,
  `distro_constraint` (default None; os-release), later macOS/MSVC minimums. Distribution
  names/package names never in platform IDs. Phase 2c/3 checks: glibc `(major,minor)` PEP
  600 comparison, host libstdc++ symbol versions, static/musl rules, optional kernel/distro,
  ELF inspection (`PT_INTERP`/`DT_NEEDED`/`.gnu.version_r`) or explicit declarations (raise
  not lower), stable PLATFORM diagnostics before execution/import. Release records
  measured baseline + old-glibc smoke; no glibc bundling.

## Lock, Modes, Schemas, Diagnostics

- `polyorch.lock` records resolution/plan only (schemaVersion, PolyOrch version, graph/
  platform digests, adapter/provider versions and native lock hashes, environment snapshot
  including embedded QuickJS reference, tool source/path/digest, artifact plan). No output
  content digests; canonical JCS digests; reformat-invariant comparison.
- Modes: default may resolve/write lock/materialize env; `--locked` lock immutable but may
  materialize locked env; `--frozen` locked + no network/download/install/writes +
  hermetic-only; `system` explicit non-hermetic; dev overrides rejected under both locked/
  frozen.
- Four independent integer schema versions: `polyorch.toml` `schema`, lock
  `schemaVersion`, query/event/diagnostic `schemaVersion`; additive same-major evolution
  only (unknown tolerated); breaking changes require major bump + migration notes and
  explicit `polyorch migrate`; event dual-emit window when needed.
- Diagnostics: immutable ASCII `POLYORCH_<AREA>_<SLUG>` codes with fixed AREA set
  (CONFIG/LOCK/FROZEN/TOOL/PLATFORM/ADAPTER/PROVIDER/TASK/PROVENANCE/RELEASE/USAGE/
  INTERNAL), single registry `schemas/diagnostics.json`, generated docs/objects, CI
  coverage gate; messages editable, codes immutable, secrets never emitted.
- Exit codes: 0 success; 1 build/test/task failure; 2 usage/config/schema/lock/frozen/tool/
  platform validation; 3 explicit capability SKIP.

## Related Documents

- [`./00-overview.md`](./00-overview.md)
- [`../architecture.md`](../architecture.md)
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §2-§9

## External Source Notes (C2)

- JSON-RPC 2.0 — https://www.jsonrpc.org/specification; LSP `$/cancelRequest` — https://microsoft.github.io/language-server-protocol/specifications/specification-current (2026-12-18)
- RFC 8785 JSON Canonicalization Scheme — https://www.rfc-editor.org/rfc/rfc8785.html
- PEP 600 glibc tags / auditwheel — https://peps.python.org/pep-0600/, https://github.com/pypa/auditwheel (2026-12-21)
- QuickJS / Boa — https://bellard.org/quickjs/, https://github.com/boa-dev/boa (2026-12-21)
