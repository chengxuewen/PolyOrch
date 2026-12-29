# Adapters and Providers

> **Authoritative for the adapter and provider product surface.** Describes the
> next-generation extension model (D56-D65); Phases 0a-2b passed locally on branch
> `next` and Phase 2c local prerequisite/ELF + IDE scope landed; named platform CI
> runners remain deferred. The frozen v1.0
> whitepaper's adapter table is historical; the old CMake helper surface lives on the old
> line, maintenance-only (D61/R1). Detailed contracts are in
> [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §5-§6.

## Product Principle

PolyOrch connects heterogeneous native projects through **four orthogonal extension
faces** (D57, D60; refined by D64 #3/#5/#12). Native build tools and manifests remain the
single authority for their projects; PolyOrch never reimplements compilers, package
managers, or container engines. Each target has one primary `BuildAdapter`; cross-language
composition uses explicit artifact edges/typed `needs` and explicit artifact locator
bindings.

```text
BuildAdapter        how to build/test/pack a native project
EnvProvider         where toolchains/environments come from
DepProvider         external dependencies beyond the adapter's native ecosystem
ExecProvider        where commands run (host vs container)
```

The public five-stack tutorial workspace lives at
[`../../examples/tutorial/README.md`](../../examples/tutorial/README.md) and exercises the
`cmake`, `cargo`, `dotnet`, `python`, and `node` adapters with real native manifests and a
single `polyorch.toml`. Its automated contract tests use existing fake-tool boundaries when
native tools are absent; Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild, and
Colcon/ROS 2 public examples/tutorials remain deferred (their adapters and language
fixtures stay unchanged). The bindings example at
[`../../examples/bindings/README.md`](../../examples/bindings/README.md) demonstrates a
CMake C++ utility library feeding a Cargo Rust core crate that exports a C ABI consumed
by C, C++, Python, C#, JS/TS Node, and a browser TS/JS web UI via a local Node bridge;
each target exposes an `install` action (native managed CMake install for
`cpp_util`/`c_binding`/`cpp_binding`; custom JS `packaging/install_member.js`
actions outside the managed ledger for `rust_core`/`python_binding`/`csharp_binding`/
`node_binding`/`web_ui`) with exact per-target prefixes under
`dist/install/bindings/<target>/`. Four thin group tasks (`install_native`,
`install_native_web`, `install_python_csharp`, `install_all`) alias target install
actions; build/pack/test/run/clean remain target actions only. Staging keeps
only C/C++ SDK prefixes carrying core runtime; `clean-staging-root` cleans legacy
staging entries safely; `packaging/build_release.py` produces per-ecosystem
self-contained release packages + manifest/checksums/SBOM. `describe` exposes
optional install metadata (`prefix`, `installMode`, `destructiveReset`) and TUI
Details show it before Install.

Every face exposes a normative capability card (readonly vs configure probe, verbs,
`supports_job_hint`, cancellation/events/limits/secrets, contribution/output declarations,
network requirement, contract version). First-party implementations are compiled Rust
traits inside the core; third-party implementations are external processes speaking the
normative four-face JSON-RPC 2.0/stdio protocol (Phase 2a-1 gate, specified in DESIGN §6;
`[plugins.<id>]` explicit command/clean env/secrets, lock/provenance logical identity +
local executable digest verification, trust equal to project code, no host sandbox, core
revalidates metadata/recomputes digests/owns authoritative events/diagnostics/exit). No
CacheBackend or BundleStore face in v1/Phase 2; Bundle/CAS Phase 3 trigger-gated.

## BuildAdapter

Operations (capability-gated): `probe_readonly`, `probe_configure` (explicit only,
never in `plan`/`--dry-run`/`--frozen`), `graph`, `plan`, `configure`, `build`, `test`,
`pack`, `clean`, `run`, `install`, `deploy` (if supported), `artifacts`. The capability
card declares supported verbs and typed prerequisite edges; all actions share one DAG
with declared configure/provider prerequisites, visible in plan/describe/TUI. Pack uses
a specified output directory (`--out-dir`/binding default) with fail-closed non-empty
destination protection; install materializes packed output to an explicit local prefix
(`--prefix` or config binding; describe/TUI disable install with a truthful reason when
neither is set) through the shared managed install lifecycle/ownership ledger
(transactional owned-prefix replacement, `--replace`/interactive confirmation for
foreign/modified destinations, process/JS custom installs outside the managed scope);
deploy is explicit external publish/push (confirmation, secret allowlist,
`--frozen` rejected); clean is an ownership-scoped independent inverse with no provider
materialization. JS/custom actions use `[actions.<id>]` + target bindings and the same
capability/action contract (explicit `process` permission, argv-only, clean env, bounds,
redaction). Probing returns native facts only; cross-target edges come from explicit typed
`needs` (`target:`, `target:<id>#<verb>`, `task:`, `artifact:<target>/<artifact-id>`), not
manifest inference (D62/S6). Adapters never write into bridged source directories.
D98 F2 adds explicit `BuildAdapter::run_streaming` with a default that delegates to
`run`; external command adapters (`process`/`cargo`/`cmake`/`python`/`node`/`dotnet`)
override it to forward raw byte chunks through the shared scheduler streaming seam, while
the CLI `run.rs` owns line framing, cross-chunk secret redaction, bounds/truncation,
flush/order, and `taskLog` emission. QuickJS script tasks and internal steps remain
end-of-task.

| Phase | Adapter | Notes |
|---|---|---|
| v1 | `cmake` | Parallel (D101): `configure`/`build`/`pack` jobserver-shared only when target outputs are derived and tool probe passes; `test`/clean/install/deploy exclusive-fixed with explicit `CMAKE_BUILD_PARALLEL_LEVEL`; CMakePresets + File API (explicit configure action with env-fingerprinted cache invalidation; readonly probe reads presets/pre-generated replies) + `compile_commands.json`; adapter-owned out-of-tree build root under declared output/state; rejects source-tree `binaryDir`; native `preset`/`native_target` selectors; configure/build/test/clean via native CMake; pack = native install to staging/`--out-dir` with SDK validation (headers, CMake package config, relocatable `.pc`, fail-closed non-empty destination) and `sdk-manifest.json`; dependency prefixes exported under `deps/<provider>/<id>` with absolute-path leak scan (or fail closed under frozen/missing state); install materializes packed staging to explicit prefix; run forwards `--` args verbatim; clean removes the managed build directory; native parallelism/jobserver preserved |
| v1 | `cargo` | Parallel (D101): `build`/`pack` jobserver-shared when outputs derived and probe passes; other verbs exclusive-fixed (`CARGO_BUILD_JOBS`); `cargo metadata --format-version 1` with `--locked`/`--offline` mapping; native `package`/`profile`/`features` selectors validated from metadata (no raw rustc flags); `--message-format=json` stable diagnostics/artifacts mapping; test outcome exit/log (no nightly test JSON dependence); pack default reports `.crate` outputs/artifacts/provenance (excluding `tmp-crate` scratch) while explicit `--out-dir` copies crates there; clean safely removes the adapter-owned target dir via core safe-fs without cargo metadata/clean or provider/PATH; owns Cargo.lock/deps |
| v1 | `process` | Manifest reuses task schema subset (per-verb tables with exec command/script, env/pass_env/secrets, inputs/outputs/artifacts); same validation/security; no second config language |
| Phase 2b | `python` (PEP 517/uv) -> `node`/pnpm -> `dotnet`/NuGet -> `gradle`/Android -> `flutter`/Dart -> `swiftpm`/xcodebuild -> `colcon`/ROS 2 | Order by real fixture; every adapter needs representative fixture + contract tests before mainline |
| Demand | `luarocks` | Only when a real rockspec project exists |
| Not core | Xmake/Xrepo | Reference corpus and optional package-management source only |

### Phase 2b Language Adapter Capability Cards

Each built-in language adapter publishes the same normative `CapabilityCard` shape as
the v1 adapters (`readonly_probe = true`, `probe_requires_configure = false`,
`supports_cancel = true`, `supports_events = false`, `declares_outputs = false`,
`network_required = true`, `protocol_contract = builtin-1`) with its applicable verb
subset, `owns_dependencies` flag, typed selectors, static manifest/lock probe, clean-env
native commands, bounded capture/redaction, process-tree cancellation, and
workspace-relative artifact scan. Real native fixtures and contract/negative tests live
under `tests/fixtures/languages/` and `crates/polyorch-adapters/tests/language_adapters.rs`
plus `crates/polyorch-cli/tests/t2b_adapters.rs`; the fixture projects contain authentic
native manifests/locks/sources for their mini-projects (Node workspace importers and
Gradle empty-configuration lock lines match their manifests), while cross-platform
command execution is exercised through a fake native-tool boundary when a toolchain is
absent from the host. Native lock digest changes are rejected through `polyorch.lock`
input digests under locked/frozen; Python/Node locks additionally validate project/workspace
identity structurally.

| Adapter | Typed selectors | Verbs | Native lock identity and locked/frozen behavior | Native command mapping |
|---|---|---|---|---|
| `python` (PEP 517/uv) | `package` (must match `[project].name`) | build, test, pack, clean, run | `uv.lock` must contain the package entry; locked/frozen require it; locked build/pack add `--locked --offline` and frozen adds `--frozen --offline`; test/run locked use `--locked --offline --no-sync`, frozen use `--frozen --offline --no-sync` (no sync/install or lock rewrite) | `uv build --wheel`/`--sdist --wheel --out-dir <build>/dist`; `uv run [--locked|--frozen] [--offline] [--no-sync] pytest -p no:cacheprovider`; run executes the first sorted `[project.scripts]` entry via `uv run ... <script>` (error if none); `UV_PROJECT_ENVIRONMENT` points at `<build>/venv` and `PYTHONDONTWRITEBYTECODE=1`; clean removes adapter-owned build dir |
| `node` (explicit `package_manager`, default `pnpm`) | `package` (root or discovered workspace member), `package_manager` (`pnpm`/`npm`/`yarn`; no lockfile auto-detection) | build, test, pack, clean, run | selected manager fixes lock discovery (nearest manifest-dir lock, then ancestor workspace-root fallback for nested manifests); pnpm `pnpm-lock.yaml` (importers match root/workspaces), npm `package-lock.json` or `npm-shrinkwrap.json` (numeric `lockfileVersion >= 1`, `packages` with root/member entries or `dependencies`; shrinkwrap precedence), yarn `yarn.lock` (classic `# yarn lockfile v1` with at least one entry -- classic locks omit local workspace packages -- or Berry `__metadata:` entries with workspace members); locked/frozen require selected lock and reject bad/mismatched locks; no install command generated; `pnpm-workspace.yaml` is read only for pnpm | pnpm: `pnpm [--filter <pkg>] run build`, `pnpm [--filter <pkg>] test`, `pnpm [--filter <pkg>] run start`, `pnpm [--filter <pkg>] pack --pack-destination <build>`; npm: `npm [--workspace <pkg>] run build|test|start`, `npm [--workspace <pkg>] pack --pack-destination <build>`; yarn: `yarn [workspace <pkg>] run build|test|start`, pack `--filename <build>/<safe-name>.tgz` for classic v1 and `--out ...` for Berry; run uses the package `start` script; clean removes adapter-owned build dir |
| `dotnet` (NuGet) | `profile` (`Debug`/`Release`, default `Release`), `native_target` (declared target framework) | build, test, pack, clean, run | `packages.lock.json` must be JSON with version/dependencies; locked/frozen pass `--no-restore` | `.csproj` MSBuild project manifests only (`.sln` solutions are not parsed); `dotnet build/test/pack` with `-c <profile>`, `-f <tfm>`, `--artifacts-path <build>` (plus `<build>/out` for build and `<build>/pack` for pack) so `bin`/`obj` stay out of the source tree; run executes build then `dotnet exec <build>/out/<AssemblyName>.dll`; clean removes adapter-owned build dir |
| `gradle` (Gradle/Android) | `package` (included subproject) | build, test, pack, clean | `gradle.lockfile` must contain non-comment locked dependency lines and/or `empty=<configurations>` lines; locked/frozen also verify its digest through `polyorch.lock` and pass `--offline` | `./gradlew` when present else `gradle`; tasks `build`, `test`, `assemble`, `clean` (subproject prefixed); passes `-PpolyorchBuildDir=<build>` and private project cache dir |
| `flutter` (Flutter/Dart) | `package` (matches pubspec name), `profile` (`debug`/`profile`/`release`, default `release`), `native_target` (default `web`) | build, test, clean, run | `pubspec.lock` must have a `packages:` section; locked/frozen pass `--no-pub` | `flutter build <target>` (`web`/`aar` redirect via `--output <build>/<target>`; other targets use the native project build dir), `flutter test`, `flutter clean`, `flutter run` |
| `swiftpm` (SwiftPM/xcodebuild) | `package` (matches `Package.swift` name), `profile` (`debug`/`release`, default `release`), `native_target` (declared target) | build, test, clean, run | `Package.resolved` must be JSON with a pins array; locked/frozen pass `--force-resolved-versions --skip-update` before any executable/target positional | `swift build/test/run -c <profile> --scratch-path <build>` with optional target/product; clean removes adapter-owned scratch dir |
| `colcon` (ROS 2) | `package` (matches `package.xml` name), `profile` (`debug`/`release`/`relwithdebinfo`) | build, test, clean | No native lockfile in Colcon; manifest digest is the lock identity and locked/frozen still forbid install commands | `colcon --log-base <build>/log build/test --base-paths . --build-base <build>/build --install-base <build>/install` with optional `--packages-select`; build adds `--cmake-args -DCMAKE_BUILD_TYPE=<type>`; clean removes adapter-owned build tree |

T2B-8 on-demand LuaRocks/Xrepo and T2B-10 demand-backed release channels have no
demand records and are explicitly deferred by user LR7 ruling (recorded in
[`../governance/lr7-deferrals.md`](../governance/lr7-deferrals.md)); no speculative
adapter or channel surface is added.

`Plan`/`--dry-run`/read-only probes never execute the native tool or write `.polyorch`;
`probe_configure` is the read-only alias for these adapters. `run`/`build`/`test`/`pack`/
`clean` execute with the resolved provider environment delta plus only host `HOME`/
`TMPDIR` defaults when absent; programs resolve against that clean env PATH (never host
PATH/CARGO_HOME/RUSTUP_HOME for non-system providers; `system` supplies host PATH/
CARGO_HOME/RUSTUP_HOME); ambient credentials are not copied, allowlisted secrets are
redacted from logs, and cancellation/timeout terminates the native process tree. Python
stays uv + `uv.lock` (no separate pip/requirements env provider); PyPI-style packages
belong in project metadata or pixi pypi-dependencies. Native lockfile changes are recorded in `polyorch.lock` input digests
and rejected under `--locked`/`--frozen` with `POLYORCH_LOCK_INPUT_DIGEST_MISMATCH`.
Artifact locators are workspace-relative, cached by `artifacts()`, and emitted as
core-computed provenance records.

Coupled suites (Cargo, dotnet/NuGet, pnpm/npm workspaces, Flutter/pub, Gradle/Maven,
Python PEP 517 frontends) own internal dependency resolution/native locks inside adapter;
not forced through an orthogonal `DependencyProvider`. Language labels are typed
non-build metadata only.

### SDK Export, Install/Deploy, and Bundles

Single-target pack output is a standard prefix (`include/`, `lib/`, `bin/`,
`lib/cmake/<pkg>/`, `lib/pkgconfig/*.pc`, dependency `deps/<provider>/<id>/`, and
`sdk-manifest.json`). Metadata is scanned for workspace/`.polyorch`/provider-prefix
absolute path leaks and fails closed; CMake `pack` requires installed headers,
`install(EXPORT)` package config, and `.pc` metadata. Provider dependency payloads are
produced from verified provider state/prefixes (no provider tool invocation under
`--frozen`; missing state fails closed). `install` copies a packed prefix to an explicit
local prefix (capability-disabled with reason when no CLI/config prefix exists) through
the transactional managed lifecycle: owned unchanged prefixes are replaced automatically
with stale owned files removed, foreign or modified non-empty destinations require
interactive confirmation or `--replace` (fail closed with
`POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED` in non-interactive contexts), old
prefixes are preserved/recoverable on failure, and bundle install uses the same lifecycle;
process/JS custom installs remain outside the managed ledger; `deploy` requires explicit confirmation
and allowlisted secrets and is always rejected under `--frozen`. Bundle declarations
`[bundles.<id>]` compose member target pack outputs with `merged` (collision check:
identical content dedupe, differing content fails `POLYORCH_ADAPTER_BUNDLE_COLLISION`), `isolated`
(per-member slot/dest), or `auto` layout; the manifest records effective layouts,
member env/provider/external honesty (system env marked external), and root CMake
wrapper entry points for merged bundles. JS action bindings can provide custom pack
behavior under the same action contract.

## Toolchain / EnvironmentProvider

Supplies build tools, toolchains, project interpreters, environment packages.
`[env.<id>] provider = "pixi"` with typed `manifest` (default `pixi.toml`), `lockfile`
(default `pixi.lock`), `environment` (Pixi environment name, default `default`);
Phase 2a-2 adds `provider = "conda"` with typed `manifest` (default `environment.yml`),
optional native `lockfile`, and `environment` name (prefix
`.polyorch/envs/conda/<environment>`, native `conda env create --file` with clean tool env,
no second package lock; frozen verify-only); or explicit `provider = "system"`
(`locked: false`, non-hermetic, rejected under frozen).
No provider lists or silent fallback. Native pixi manifests/locks remain authority and are
never rewritten. `--locked` may call `materializeLocked` (`pixi install --locked`);
`--frozen` only `verifyLocked`/already-present activation (never Pixi's weaker `--frozen`
as substitute for PolyOrch freshness check).

- Host-first discovery records path/version; explicit `system` fallback non-hermetic;
  host tool path/digest lives in local state/provenance, portable lock keeps logical
  identity (D64 #1).
- Narrow managed store implemented: `pixi`, optional `uv`, and the pinned `vcpkg`
  2026-11-30 bundle (linux-x64); built-in catalog pins official URL(s) + SHA-256;
  explicit `polyorch tool install <name>@<version>` only; mirror must match digests;
  private 0700 cache/secure allowlist extraction/atomic move/flock; `tool
  list|verify|remove`; offline `verify` allowed under locked/frozen, install/remove
  default-only; offline `tool verify` rechecks cached executable digests and the vcpkg
  root tree/marker; managed entries are not auto-selected by env providers in this slice
  (explicit cache surface only); only explicit `[deps.<id>] tool = "managed"` triggers
  default-mode auto-ensure via `polyorch deps install`/execution.
- No `mode = auto|managed|system|path`, no implicit adapter-default discovery, no core
  delegation to rustup/mise/proto, no managed compilers/container engines/plugin binaries,
  no toolchain bundling.
- PolyOrch orchestration scripts use embedded official QuickJS `2026-06-04`, not a
  provider-resolved interpreter; project Python/Node/Lua runtimes remain available to
  native adapters through normal environment manifests.

## DependencyProvider

Supplies orthogonal external dependencies without copying dependency configuration into
`polyorch.toml`; native manifests/locks remain authoritative. Phase 2a-2 provides built-in
`vcpkg` and `conan` providers via typed `[deps.<id>]` bindings (`provider`, optional
workspace-relative `manifest`/`lockfile`/`profile`, native `triplet`, plus
`toolchain`/`tool`/`tool_version`/`conan_home`; provider-specific unsupported fields fail
validation). vcpkg keeps `vcpkg.json` + `builtin-baseline` authoritative and rejects a
second lockfile; Conan keeps `conanfile.*`, `conan.lock`, and optional profile
authoritative. Probe/plan reads native files only; materialization invokes the native tool
with a clean environment (ambient credentials excluded) and fails `POLYORCH_TOOL_MISSING`
without fallback; native files are snapshotted and rejected if mutated. Tool source is
explicit: `system` resolves on host PATH, `toolchain` resolves on the selected env delta
PATH, and `managed` resolves the pinned private vcpkg bundle (default auto-ensure via
`polyorch deps install` or execution; locked/frozen missing fails `POLYORCH_TOOL_MISSING`
with an install hint). `polyorch deps install` prewarms selected envs/providers and emits
`deps-install` events/provenance. `--locked` reuses complete state or rebuilds stale
dependency state through journaled backup/restore while preserving the lock and old
state on failure; `--frozen` verifies existing markers/required outputs/fingerprints
without invoking tools or network.
> **D96 local-state hardening (implemented 2026-12-25):** dependency state reuse,
> frozen completion checks, journaled rebuild/crash recovery, symlink confinement,
> legacy-not-overwritten behavior, system-toolchain cache isolation, and doctor
> observability follow
> [`../plans/local-state-architecture/DESIGN.md`](../plans/local-state-architecture/DESIGN.md);
> evidence is in
> [`../governance/local-state-architecture-evidence.md`](../governance/local-state-architecture-evidence.md). Local materialization is
scoped by binding and effective toolchain under
`.polyorch/deps/<provider>/<binding-id>/<toolchain-id>` so multiple bindings or
toolchains of the same provider never share installed state. vcpkg's CMake prefix
contribution points at the effective triplet directory (`<prefix>/<triplet>`), while
`VCPKG_INSTALLED_DIR` remains the binding+toolchain root; vcpkg resolves `VCPKG_ROOT`
from explicit env, executable ancestors, or `<env-prefix>/share/vcpkg` (missing root
fails `POLYORCH_PROVIDER_VCPKG_ROOT_MISSING`) and uses
`.polyorch/cache/vcpkg/<binding-id>/<toolchain-id>/` for downloads, binary cache,
buildtrees, and packages unless env supplies them. Conan contributes its output prefix,
generated toolchain file, and workspace-local `CONAN_HOME` (default
`.polyorch/conan-home/<binding-id>/<toolchain-id>`; explicit `conan_home` base resolves
to `<conan_home>/<toolchain-id>`; ambient `~/.conan2` never read implicitly); omitted
`profile` runs `conan profile detect --force` once on default materialization, records
the digest and toolchain context in local-state `conanProfiles`, is required unchanged
under `--locked`, and is verified without Conan invocation under `--frozen`. Providers return typed namespaced contributions (env deltas, toolchain file
paths, prefixes, lock snapshot identity) consumed by adapters/tasks; multiple
contributions to same key match or produce `POLYORCH_PROVIDER_CONTRIBUTION_CONFLICT`
(never silent overwrite). Lock records logical provider identity plus native
manifest/lock digest; host paths and executable/generated-profile digests stay out of the
portable lock. No raw flags in `polyorch.toml`. Real vcpkg and Conan CMake examples live in
`examples/dependencies/README.md` with optional smoke `scripts/ci/test-deps-real.sh`. Xrepo is
on-demand only in Phase 2b with a recorded demand record; rosdep/system later candidates.

## ExecutionProvider

Controls where commands run. `host` remains explicit default. Phase 2a-2 adds built-in
`docker` and `podman` bindings (`[exec.<id>]` typed `image`, required `sha256:<64 hex>`
`digest`, explicit `uid`/`gid`, optional `network = "none"|"host"|"bridge"` default
`none`, workspace-relative `mounts` excluding root/`.git`/`.polyorch`). Container exec
tasks mount the workspace at the same absolute path, keep `.git`/`.polyorch` and extra
mounts read-only, pass only explicit task/provider env keys (`-e KEY`) into clean runtime
environment, and reject UID/GID/workspace-owner mismatch with a stable diagnostic.
`--locked`/default use `--pull=missing`; `--frozen` verifies the digest-pinned image with
read-only `image inspect` (no pull/network) and runs with `--pull=never`. Container image
packaging is a separate target/artifact task. Built-in `copy`/`link`/host fs primitives
always execute host-side (workspace staging/atomic/permissions) even when a task uses a
container exec binding; no silent fallback.

## Packaging, Artifacts, and Built-in Operations Boundary

Compiler/linker steps, archive formats (tar/zip/wheel/deb/rpm/OCI), package-manager
semantics stay native tools or explicit graph tasks. PolyOrch provides built-in
deterministic filesystem atomics `copy` and `link` (single Rust registry, TOML/leaf CLI/JS
host `polyorch.fs.*` + generated `.d.ts`) plus minimal JS host fs primitives sharing the
fd-relative confinement layer (workspace read, writes only declared outputs). Artifacts
use canonical ref `artifact:<target>/<artifact-id>` with workspace-relative locator;
consumer declares explicit binding; no implicit path guessing or TOML interpolation;
core computes/verifies canonical tree SHA-256 digests in provenance, never lock.

## Plugin Configuration and Protocol Summary

- `[plugins.<id>]`: `kind` (`adapter`|`environment`|`dependency`|`execution`), explicit
  `command` argument array (no shell/no implicit PATH/no download), optional
  `env`/`pass_env`/`secrets` allowlist. Lock/provenance record logical identity and local
  executable digest; `--locked`/`--frozen` verify without downloading; release guard covers
  plugin executable. Plugin binaries are not in managed store.
- External protocol (frozen at G2a1/T2A1-1): UTF-8 newline-delimited JSON-RPC 2.0 over stdio, stdout
  protocol-only, stderr logs; batch rejected; reverse requests forbidden (notifications
  allowed); `initialize`/`initialized`/`shutdown`/`exit` with protocol version negotiation
  and capability card; methods `adapter/*`, `env/*`, `dep/*`, `exec/*`; `$/event`
  notifications correlated by requestId and stored as internal plugin-reported records
  with per-client `seq` (the core event sink alone emits authoritative NDJSON/global
  `seq` when plugin task dispatch is wired); `$/cancelRequest` (must still respond once;
  races/late cancel rules; kills child tree); fixed application error codes +
  `error.data` diagnostic/pluginCode mapping; default 16 MiB bounded line/timeout/event-
  buffer/stderr backpressure/crash/EOF rules. Four-face fake plugins + negative fixtures
  pass and close the protocol freeze item; plan/`--dry-run` surfaces the plugin
  code-execution boundary without launching plugins.

## References

- [`../architecture.md`](../architecture.md) — architecture baseline and diagrams
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §5-§6 — adapter/provider/plugin contracts and external protocol
- [`../plans/next-gen-orchestrator/PLAN.md`](../plans/next-gen-orchestrator/PLAN.md) — phase ordering 0a/0b/1a/1b/2a-1/2a-2/2b/2c/3
- [`./environment.md`](./environment.md) — environment, platforms, Linux compatibility
- [`../modules/06-thirdparty-face.md`](../modules/06-thirdparty-face.md) — plugin/provider face details

## External Source Notes (C2)

- JSON-RPC 2.0 — https://www.jsonrpc.org/specification; LSP cancellation pattern — https://microsoft.github.io/language-server-protocol/specifications/specification-current (2026-12-18/21)
- MCP stdio/versioning — https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio (2026-12-21)
- BSP specification — https://build-server-protocol.github.io/docs/specification (2026-12-21)
- Bazel toolchains/platforms/dependencies — https://bazel.build/extending/toolchains, https://bazel.build/concepts/platforms, https://bazel.build/concepts/dependencies (2026-12-21)
- vcpkg CMake integration/chainload — https://learn.microsoft.com/en-us/vcpkg/users/buildsystems/cmake-integration, https://learn.microsoft.com/en-us/vcpkg/users/triplets (2026-12-21)
- Conan CMake — https://docs.conan.io/2/integrations/cmake.html, https://docs.conan.io/2/reference/tools/cmake/cmakedeps.html (2026-12-21)
- Cargo workspaces/features/external JSON — https://doc.rust-lang.org/cargo/reference/workspaces.html, https://doc.rust-lang.org/cargo/reference/features.html, https://doc.rust-lang.org/stable/cargo/reference/external-tools.html (2026-12-21)
- CMake out-of-source/presets — https://cmake.org/cmake/help/book/mastering-cmake/chapter/Getting%20Started.html, https://cmake.org/cmake/help/latest/manual/cmake-presets.7.html (2026-12-21)
