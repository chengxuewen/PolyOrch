# Environment, Platforms, and Dependencies

> **Authoritative for the environment, platform, and dependency product surface** of the
> next-generation replacement (D56-D65); Phases 0a-2b passed locally on branch `next`
> and Phase 2c local prerequisite/ELF + IDE scope landed; named platform CI runners
> remain deferred. The frozen v1.0 record's Xmake/Pixi narrative is historical; old CMake
> helpers live on the old line, maintenance-only (D61/R1).

## Script Runtime: Embedded QuickJS (D62/S1, D64 #6/#7)

- **Single stack:** official Bellard QuickJS pinned to release `2026-06-04`, vendored with
  snapshot digest, LICENSE, patch series, statically linked into `polyorch` (C compiler
  only at build time; release binary self-contained/offline for scripts). Script tasks are
  JS/ES modules (`.js`/`.mjs`, explicit `runtime = "js"`).
- **Security/trust:** bytecode (`JS_ReadObject`/qjsc) and `std`/`os` modules disabled;
  parser/module/host bridge fuzz targets + ASan/UBSan CI; update/CVE watch (upstream
  changelog/CVE plus quickjs-ng advisories as cross-check); third-party MIT notices shipped
  in source/releases and checked; runner subprocess is resource/fault containment, NOT an
  OS security sandbox (project scripts are trusted repo code; Docker/Podman Execution
  Provider Phase 2a-2 provides real isolation).
- **Isolation/limits:** same-binary isolated runner subprocess, captured logs/exit,
  cancellation/process-tree cleanup, default limits time 60 s (task `timeout` overrides),
  heap 256 MiB, C stack 1 MiB, interrupt-tick quota documented for pinned engine,
  log/event buffer 16 MiB; async/Atomics blocking disabled; deterministic profile fixed
  UTC/locale, controlled clock/seeded PRNG (recorded if configurable).
- **Host API (D64 #7):** workspace-confined `polyorch.fs.copy`/`link` (same Rust registry
  as TOML/CLI) plus minimal `readFile`/writeFile (writes ONLY under declared task outputs,
  atomic temp+rename)/`mkdir`/`readDir`/`stat`/`remove`/`rename`; read-only
  `polyorch.task` context (id/kind/cwd/platform/inputs/outputs/args/authorized env+secret
  values only); `polyorch.log`/console bounded redacted; throw/rejection/`polyorch.fail`
  maps to exit 1 + stable diagnostic; `.d.ts` generated from interface schema and checked.
- **Modules:** only relative workspace ES modules; reject bare/node_modules/absolute/`..`/
  escaping symlinks; dynamic import same rules; per-task runtime/module cache.
- **No external orchestration runtime:** no bundled/required Python/Node/Lua interpreters;
  Boa rejected; Starlark backlog-only; project-native toolchains remain provided by
  environment for native adapters (Phase 2b).
- **Packaging:** archive/package formats and compiler/linker steps stay with native tools;
  adapter `pack`/`install` or `exec` tasks invoke them; JS scripts generate layouts/
  manifests via host fs API.

## EnvironmentProvider and Tool Discovery (D64 #2/#5)

`[env.*]` binding has ONE `provider` (never a fallback list): v1 `provider = "pixi"` with
typed fields `manifest` (workspace-relative, default `pixi.toml`), `lockfile` (default
`pixi.lock`), `environment` (Pixi `[environments]` name, default `default`); or explicit
`provider = "system"` (`locked: false`, non-hermetic, rejected under `--frozen`). Native
`pixi.toml`/`pixi.lock` remain authoritative and are never rewritten. Read-only probe
reads them; `--locked` may call `materializeLocked` (Pixi `pixi install --locked`);
`--frozen` only `verifyLocked`/already-present activation (never use Pixi's weaker
`--frozen` in place of PolyOrch's freshness check).

- **v1 discovery:** explicit config/path (normal/`--locked` only, recorded) -> host PATH
  (record path/version as host-provided); provider returns exact executable paths and
  explicit environment deltas; PATH injection is recorded, never globally prepended.
- **Narrow managed store (implemented):** Linux x64 entries for `pixi` 0.87.0,
  optional `uv` 0.14.0, and the pinned `vcpkg` 2026-11-30 bundle. Single-executable
  entries carry an official GitHub release URL + SHA-256 (pixi/uv checksum files checked
  2026-12-22). The vcpkg bundle pins the upstream repository snapshot at commit
  `4a8137c3f270e790e83bf168ca4e7ddd3833e27e` (archive SHA-256
  `94c9cb0a8c20ba1b94525b0115654e6e242b14a5f50e264f747772f9b4f2fe24`) and the
  official `vcpkg-glibc` release executable from tag `2026-11-30` (SHA-256
  `3a5511d35669995261b4e9befe2a947d0f30633b5cd7f316cdbe27d21aff7d81`, tool version
  `2026-11-30-43a535d19973ad34883828ded8ccac274e6905ed`); the extracted root contains
  ports/scripts/triplets/versions plus `.vcpkg-root`, with `vcpkg` staged inside that root.
  Explicit `polyorch tool install <name>@<version>` only (no online `latest`);
  `POLYORCH_TOOL_MIRROR` rewrite must match the same catalog digests; private 0700 cache
  (`POLYORCH_CACHE_DIR`/XDG cache), temp downloads, digest verification of both bundle
  artifacts, allowlist tar.gz extraction (regular files/dirs only; symlink/hardlink/
  escape/setuid/size rejected through core archive), atomic move under flock with
  stale-lock recovery; `polyorch tool list|verify|remove`; `verify` is offline and
  checks cached executable digests plus the bundle root marker, and is allowed under
  `--locked`/`--frozen`; install/remove are explicit default-mode only and rejected
  locked/frozen; no background auto-update; the managed cache is an explicit CLI
  management surface not auto-selected by env providers in this slice; project tools
  are provisioned through declared pixi/conda environment materialization
  (default/`--locked`). Catalog update automation owner: PolyOrch maintainers via
  explicit reviewed catalog-bump PR verified against upstream checksum metadata (no
  background updater in v1).
- **No automatic breadth:** no `mode = auto|managed|system|path`, no implicit
  adapter-default discovery, no core delegation to rustup/mise/proto, no managed
  compilers/container engines/plugin binaries, no toolchain Bundle. External managers may
  live inside a project environment/future provider implementation only.
- The lock model records logical tool identity (`name`, exact `version`, `source:
  managed|host`; managed archive digest is catalog-pinned); host path/executable digest
  lives in `.polyorch/local-state.json`/provenance (D64 #1). In Phase 2a-2 the managed
  cache is managed explicitly via `polyorch tool`; env/exec providers do not
  auto-select managed tool entries. Non-system env providers run target/task children in
  their clean provider environment delta, while explicit `system` keeps host
  PATH/`CARGO_HOME`/`RUSTUP_HOME` behavior. Host-provided tool digests still recorded in
  provenance; `--frozen` verifies exact version and local digest if recorded.
- **Fresh-CI onboarding:** release archives bundle the pinned `pixi` executable beside
  `polyorch` (sibling wins over host PATH; host PATH remains a dev-tree fallback), and
  project environments provision tools on demand from committed `pixi.toml`/`pixi.lock`
  into pixi's shared cache/`.pixi/envs` during default/`--locked` materialization;
  `plan`/`--dry-run`/`--frozen` stay read-only (no download/install/writes) and
  `polyorch env install` prewarms. Root and `examples/tutorial` default to pixi bindings;
  `--env <binding-id>` switches between declared static bindings for an invocation
  (lock identity still records all declared env providers). Target and task children get
  the selected provider's clean environment delta: provider `PATH` plus only
  provider-prefix activation PATH entries (for example dotnet `lib/dotnet`), and safe
  activation variables (`CC`/`CXX`/compiler flags/`CMAKE_*`/`CONDA_*`/`DOTNET_*`/
  `CARGO_TARGET_*_LINKER`), never host PATH/CARGO_HOME/RUSTUP_HOME; `system` is the
  explicit host fallback. Activation environment is cached privately under
  `.polyorch/env-activation` by materialization; `--frozen` verifies/uses the cache or
  static delta without invoking pixi/conda. Docs/`doctor` report bundled/host pixi status
  and check tools/compilers inside the bound env, including in-prefix activation PATH
  entries such as dotnet's `lib/dotnet`. Development trees/CI may install `pixi` via the
  official setup-pixi action pinned by a 40-hex SHA; release archives use the bundled
  pinned pixi, and CMake/Cargo/etc. come from declared project environments (C2 sources
  in DESIGN §11).

## Repository Bootstrap and Contributor Onboarding (D65)

End users of released `polyorch` binaries need no Rust, C compiler, Python/Node/Lua, or
repository bootstrap. `polyorch init` generates a project template and `polyorch doctor`
checks project prerequisites; neither is repository setup. The old-line governance
`bootstrap.sh` is not carried; the new-line root `bootstrap.sh` exists on `next`.

- **Single entry:** new-line repo-root `bootstrap.sh` is the sole contributor entry for
  v1 Linux x64 (no `.bat`/`.ps1` until Windows CI in Phase 2c). It checks Linux x64,
  probes/installs the C compiler, sets up rustup/toolchain, runs `cargo build --locked`
  (debug default; `--release` optional), prints the binary path/next steps, and is
  idempotent on rerun.
- **Help/exit contract:** `-h`/`--help` is side-effect-free (no network, no tool checks),
  prints English usage including side effects/env/exit codes, exits 0; unknown arguments
  exit 2; prerequisite/build failure exits 1. Flags: `--mirror cn`, `--release`,
  `--install-compiler`, `--no-install-compiler`, `-h`/`--help`.
- **A+ system compiler:** honor explicit `CC` then `cc`/`gcc`/`clang`; verify with a
  compile+link probe (not just `command -v`). Existing virtual environments
  (Dev Container/Nix/Pixi/...) are detected via `CC`/PATH and skip install. Missing
  compiler: print exact OS package-manager command (Debian/Ubuntu `build-essential`,
  Fedora/RHEL `gcc`, Arch `gcc`, Alpine `build-base`, SUSE `gcc`), prompt `[Y/n]` default
  yes interactively, run via root/sudo, re-probe. Non-interactive defaults to no system
  mutation + hint + exit 1; `--install-compiler` allows unattended install;
  `--no-install-compiler` forbids all system package writes. Only install the missing
  compiler package: no system upgrade, no shell rc/PATH/Cargo-config writes, no
  overwrite/removal of existing tools, no `curl|sh` compiler download. Optional Dev
  Container docs are the zero-host-change route; built-in Zig/Pixi/Nix compiler
  downloaders are not v1 defaults (future Zig private compiler requires explicit option +
  new ruling).
- **Rust and lockfiles:** commit `rust-toolchain.toml` (exact stable pin + rustfmt/clippy
  + minimal profile; concrete version in Phase 0a), committed `Cargo.lock`, workspace
  `rust-version` MSRV with CI MSRV job. Bootstrap downloads a pinned `rustup-init` version
  + SHA-256 from `RUSTUP_UPDATE_ROOT` (official or mirror), verifies before execution,
  runs `-y --no-modify-path --profile minimal --default-toolchain none`, then installs the
  `rust-toolchain.toml` toolchain; no shell rc edits; product build needs no
  npm/pip/Pixi/Python.
- **Mirror/egress:** default official sources; `--mirror cn` is opt-in and
  invocation-scoped (rustup TUNA `RUSTUP_DIST_SERVER`/`RUSTUP_UPDATE_ROOT` + crates
  RsProxy sparse via temporary Cargo config), never overwrites `~/.cargo/config.toml` or
  shell config; OS package mirrors remain system-owned; no auto geo-detection/default
  mirror. Rustup's own auto-install is standard rustup behavior, not PolyOrch runtime
  behavior. Repository bootstrap is dev tooling only and does not change runtime
  `--frozen`/D62-S5 no-implicit-download guarantees. Full evidence in DESIGN §11 (D65).

## Platforms and Linux Binary Compatibility (D62/S4, D64 #9)

Canonical platform IDs are short `os-arch` names; adapters/providers translate at the
boundary (table in [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §3.1):

`linux-x64`, `linux-arm64`, `macos-x64`, `macos-arm64`, `windows-x64`, `android-arm64`,
`ios-arm64`.

v1 validates only `linux-x64`. Phase 2c adds Linux arm64 -> macOS (per available runner)
-> Windows x64 only after CI runner verification; unsupported valid platform capability =
SKIP exit 3 (no task executed); unknown platform id = error exit 2; platform prerequisite
unmet = validation failure exit 2. No arch-first rename, no loongarch64/riscv64 claims
without CI evidence; musl/new architecture additions require later additive schema/CI
decisions. Targets support `requires_host` (e.g., macOS/iOS host requirements).

**Structured prerequisites** are optional additive fields beside platform ID, never inside
it: `libc: "glibc"|"musl"|"static"`, `glibc_min` ("2.17", only with glibc), `libstdcxx`
symbol-version floors covering independent `GLIBCXX_*`/`CXXABI_*` families, optional
`linux_kernel_min`, optional `distro_constraint` (default None; os-release predicate),
later `macos_min_version`/`msvc_runtime_min`. Distribution names never enter platform
IDs; package names (Debian/Ubuntu libc6/libstdc++6, RPM glibc/libstdc++, Alpine
musl/libstdc++) are diagnostic hints only.

Phase 2c foundation implemented locally: `HostPlatform::probe_host()` probes the running
Linux host (libc family, glibc version, libstdc++ GLIBCXX/CXXABI version-definition
maxima, kernel prefix, os-release id/version); `PlatformPrereqs::inspect_binary` combines
declared prerequisites with in-tree ELF64 inspection (class/machine, `PT_INTERP`,
`PT_DYNAMIC`/`verneed` GLIBC/GLIBCXX/CXXABI, non-ELF policy; explicit declarations may
raise but not lower detected requirements; static artifacts skip libc checks while still
checking dynamic C++ runtime families). Targets/tasks accept optional closed
`prerequisites` tables; active nodes are checked against the probed host before lock/
provider/execution work, with `POLYORCH_PLATFORM_PREREQUISITE_UNSATISFIED` exit 2,
`requires_host` or unsupported host platform slices exit 3 with
`POLYORCH_PLATFORM_UNSUPPORTED_CAPABILITY`, unknown platforms exit 2, and `doctor` surfaces
host probe facts and target prerequisite failures. Produced ELF artifacts are validated
before import into run events/provenance: `PlatformPrereqs::inspect_binary` derives
artifact `prerequisites` from ELF64 inspection (e_machine, interpreter/libc, GLIBC/
GLIBCXX/CXXABI version floors), records them on the artifact, and fails the run with
`POLYORCH_PLATFORM_PREREQUISITE_UNSATISFIED` (or `POLYORCH_PLATFORM_NON_ELF_REJECTED` for
malformed ELF images) without emitting `taskArtifact` when the host cannot satisfy them;
non-ELF artifacts without declared ELF prerequisites are accepted and not probed. Linux
arm64/macOS/Windows CI runner evidence remains deferred pending named runner ownership/
cost (see PLAN/decisions).

Linux binary compatibility flow (Phase 2c/3 before execution/import):

1. Match canonical platform + libc/linkage/ABI rule; static artifacts skip libc checks
   (dynamic C++ runtime checks still apply); dynamic glibc compare `(host major,minor) >=
   required` (PEP 600 semantics).
2. C++ dynamic artifacts check host `libstdc++.so.6` for highest required `GLIBCXX_*`/
   `CXXABI_*` symbol versions (independent families) instead of GCC version guess.
3. musl dynamic artifacts require musl loader; optional kernel/distro predicates use host
   probe/`/etc/os-release`.
4. Prerequisites may be explicitly declared or derived from ELF inspection (`PT_INTERP`,
   `DT_NEEDED`, `.gnu.version_r`, `e_machine`/ELF class); explicit declarations may raise
   not lower detected requirements; non-ELF/static declared policy documented; failures
   produce stable PLATFORM diagnostics with required vs found before launch/import.
5. Release/artifact CI records measured glibc/libstdc++ baseline and runs unconditional
   old-glibc pinned-image smoke; never bundles glibc.

## DependencyProvider (Phase 2a-2)

Built-in vcpkg and Conan DependencyProviders use `[deps.<id>]` typed bindings
(`provider`, optional `manifest`/`lockfile`/`profile`, native `triplet`, plus the
toolchain/tool fields above); native `vcpkg.json`/baseline and Conan
manifest/lockfile/profile remain authoritative; no transcription into `polyorch.toml`,
no second package lock. Provider executable source is explicit (`system` host PATH,
`toolchain` selected env PATH, or `managed` pinned private bundle; Conan rejects
`managed`); missing tools fail `POLYORCH_TOOL_MISSING` without host fallback.
Materialization uses a clean tool environment and locked/frozen modes match env-provider
rules (frozen verify-only, no tool invocation/network). `polyorch deps install [--locked|--frozen] [deps-id...]` prewarms selected toolchain
envs and providers with `deps-install` NDJSON/provenance events. Default mode
auto-ensures a configured managed vcpkg bundle from the pinned catalog;
`--locked`/`--frozen` never download or install it and fail `POLYORCH_TOOL_MISSING` with
a `polyorch tool install` hint when absent. Providers return typed contributions (env deltas/toolchain
files/prefixes/lock identity) consumed by adapters/tasks; independent namespaces and
conflict diagnostics, never raw flags in TOML. Dependency materialization is scoped by
binding and effective toolchain at `.polyorch/deps/<provider>/<binding-id>/<toolchain-id>`;
vcpkg exposes the effective triplet directory as its CMake prefix while keeping
`VCPKG_INSTALLED_DIR` at the binding+toolchain root, resolves `VCPKG_ROOT` from explicit
toolchain env then nearest `.vcpkg-root` ancestor of the resolved executable then
`<env-prefix>/share/vcpkg` (missing root fails `POLYORCH_PROVIDER_VCPKG_ROOT_MISSING`),
and maps downloads, binary cache, buildtrees, and packages to
`.polyorch/cache/vcpkg/<binding-id>/<toolchain-id>/` unless supplied by the selected env;
vcpkg runs with explicit `--x-buildtrees-root`/`--x-packages-root` so managed tool roots
stay immutable. Conan uses a workspace-local home per binding+toolchain (default
`.polyorch/conan-home/<binding-id>/<toolchain-id>`; optional workspace-relative
`conan_home` is a base path resolving to `<conan_home>/<toolchain-id>`; ambient
`~/.conan2` is never read); when `profile` is omitted, default materialization runs
`conan profile detect --force` once into that home and records the generated profile
digest plus toolchain context in `.polyorch/local-state.json` (`conanProfiles`),
`--locked` requires the recorded unchanged profile, and `--frozen` verifies
home/profile digest/prefix/toolchain without invoking Conan. Dependency state records in
local-state are keyed by `(provider, binding-id, toolchain-id)` with local-only
fingerprints; default materialization reuses complete state or rebuilds stale state
through journaled backup/restore without modifying the lock or downloading managed tools
while preserving old state on failure, and `--frozen` verifies completion markers,
required outputs, and fingerprints without writes or provider tool calls.
> **D96 local-state hardening (implemented 2026-12-25):** local state uses
> per-entry ownership/completion markers (`.polyorch/state/deps/...` and
> `.polyorch/state/env/...`), managed install ownership ledgers/journals
> (`.polyorch/state/installs/...` with per-file digests and journaled prefix
> replacement), required-output verification, journaled rebuild and
> crash recovery, selected-env activation fingerprints, symlink confinement,
> legacy refusal without deletion, workspace-local system-toolchain caches, and
> read-only doctor observability; see
> [`../governance/local-state-architecture-evidence.md`](../governance/local-state-architecture-evidence.md).
Execution commands materialize only dependency bindings referenced by active plan nodes
(and only their toolchain envs); `polyorch deps install` without ids prewarms all
configured deps; ownership-scoped `clean` skips dependency/provider materialization
entirely. Target `pack` exports dependency provider state prefixes into the SDK under
`deps/<provider>/<id>/`, validates relocatable metadata (no workspace/`.polyorch`/cache
absolute path leaks), and fails closed when a bound dependency prefix is missing or
unverifiable; under `--frozen` only already-verified state/pure copy is allowed (no
provider tool or network invocation). Provider-local bookkeeping such as vcpkg's
`vcpkg/` metadata directory is excluded from SDK export while consumer triplet payloads
remain exported. Conan exposes its output prefix plus
`conan_toolchain.cmake` and `CONAN_HOME`. A real dual-provider CMake example is
documented in `examples/dependencies/README.md`. Conda is an EnvironmentProvider (`[env.<id>] provider = "conda"`, default manifest
`environment.yml`, optional native lockfile, prefix `.polyorch/envs/conda/<env>`) with
read-only probe, clean-env native materialization, frozen verify-only, and snapshot
mutation detection; no second package lock. Xrepo is Phase 2b on-demand only (recorded
real demand).
Cross-target artifact handoff uses
canonical `artifact:<target>/<artifact-id>` locators + explicit consumer bindings; no
implicit path guessing. Container execution (Docker/Podman) is an ExecutionProvider capability, not a dependency
provider: typed digest-pinned image, explicit UID/GID/network/mounts, clean runtime env,
UID/owner mismatch diagnostics, frozen inspect-without-pull verification, and workspace
mount at same absolute path with protected read-only paths; built-in copy/link always
execute host-side; image packaging is a separate artifact task.

## Lock, Frozen, and Reproducibility (D64 #1/#2/#10)

- `polyorch.lock` records portable per-platform resolution/plan only: schemaVersion,
  informational PolyOrch/adapter versions excluded from identity, explicit input digests,
  per-platform target graph digest/adapter contract ids/provider lock identities/logical
  tool identities/environment snapshot including concrete QuickJS `2026-06-04`+snapshot/
  artifact plan. It never stores output content digests or host paths/digests (those in
  local state/provenance).
- Modes: default may read-only probe/resolve/write lock/materialize env; `--locked` never
  modifies lock but may materialize locked environments (Pixi `--locked`); `--frozen` =
  locked + no PolyOrch network/downloads/install/environment/lock writes + all providers
  locked/verified; `system`/non-hermetic fails; dev overrides rejected; allowed writes are
  task outputs/logs/events/provenance under `.polyorch/`. Host execution is not claimed
  OS-hermetic; adapters pass offline flags where defined (Cargo `--locked --offline`).
- `plan`/`--dry-run` use only read-only probes; explicit configure separate.
- Canonical hashing uses RFC 8785 JCS; comparison reformat-invariant; host A lock validates
  on host B; patch upgrades no churn.
- Provenance/artifacts: dedicated schema/version, core-computed canonical tree SHA-256
  (sorted paths/type/exec bit/content/symlink target; no timestamps/owner), secret names
  only, streaming literal redaction with documented limits, adapter/plugin metadata
  recomputed by core, release guard git cleanliness warnings downgrade origin to `dev`
  (dirty/dev override runs are allowed; only a clean exact-tagged commit + matching lock
  yields `release`); local provenance not signed.

## Related Docs

- [`../architecture.md`](../architecture.md)
- [`./adapters.md`](./adapters.md)
- [`./cli.md`](./cli.md)
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §3.1, §4, §5, §11 (C2 sources)
- [`../plans/next-gen-orchestrator/PLAN.md`](../plans/next-gen-orchestrator/PLAN.md) Phase 1/2a-2/2c/3

## External Source Notes (C2)

- QuickJS — https://bellard.org/quickjs/ (official 2026-06-04, MIT; 2026-12-21)
- QuickJS security cross-check — https://github.com/quickjs-ng/quickjs/blob/master/SECURITY.md (2026-12-21)
- Boa — https://github.com/boa-dev/boa (self-described experimental, no Node APIs; 2026-12-21)
- PEP 600 glibc tags / auditwheel — https://peps.python.org/pep-0600/, https://github.com/pypa/auditwheel (2026-12-21)
- Pixi multi-platform / conda ecosystem / system requirements — https://pixi.prefix.dev/latest/workspace/multi_platform_configuration, https://pixi.prefix.dev/latest/conda_ecosystem, https://pixi.prefix.dev/latest/workspace/system_requirements (2026-12-21)
- Pixi GitHub Actions / setup-pixi — https://pixi.sh/latest/integration/ci/github_actions, https://github.com/prefix-dev/setup-pixi (2026-12-21)
- uv managed Python / settings — https://docs.astral.sh/uv/guides/install-python, https://docs.astral.sh/uv/reference/settings (2026-12-21)
- mise lockfile/settings — https://mise.jdx.dev/dev-tools/mise-lock.html, https://mise.jdx.dev/configuration/settings.html (2026-12-21)
- rustup overrides — https://github.com/rust-lang/rustup/blob/main/doc/user-guide/src/overrides.md (2026-12-21)
- Bazel toolchains/platforms — https://bazel.build/extending/toolchains, https://bazel.build/concepts/platforms (2026-12-21)
- CMake File API/FetchContent — https://cmake.org/cmake/help/latest/manual/cmake-file-api.7.html, https://cmake.org/cmake/help/latest/module/FetchContent.html (2026-12-21)
- Contributor bootstrap (D65) — vcpkg bootstrap https://raw.githubusercontent.com/microsoft/vcpkg/master/scripts/bootstrap.sh, uv CONTRIBUTING https://raw.githubusercontent.com/astral-sh/uv/main/CONTRIBUTING.md, cc-rs https://docs.rs/cc/latest/cc/, Rust installation https://doc.rust-lang.org/book/ch01-01-installation.html, rustup overrides/environment https://rust-lang.github.io/rustup/overrides.html + https://rust-lang.github.io/rustup/environment-variables.html, TUNA/RsProxy https://mirrors.tuna.tsinghua.edu.cn/help/rustup/ + https://rsproxy.cn/, Dev Containers https://code.visualstudio.com/docs/devcontainers/containers (2026-12-21)
