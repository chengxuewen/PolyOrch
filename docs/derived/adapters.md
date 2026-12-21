# Adapters and Providers

> **Authoritative for the adapter and provider product surface.** Describes the
> next-generation extension model (D56-D62); implementation has not started. The frozen
> v1.0 whitepaper's adapter table is historical record; the old CMake helper surface on
> this branch is maintenance-only (D61/R1). Detailed contracts are in
> [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §5.

## Product Principle

PolyOrch connects heterogeneous native projects through **four orthogonal extension
faces** (D57, D60; unchanged by D62). Native build tools and manifests remain the single
authority for their projects; PolyOrch never reimplements compilers, package managers, or
container engines. Each target has one primary `BuildAdapter`; cross-language composition
uses explicit artifact edges and typed `needs` references.

```text
BuildAdapter        how to build/test/pack a native project
EnvProvider         where toolchains/environments come from
DepProvider         external dependencies beyond the adapter's native ecosystem
ExecProvider        where commands run (host vs container)
```

First-party implementations are compiled Rust traits inside the core; third-party
extensions use external processes via JSON-RPC 2.0 over stdio in Phase 2 (protocol freeze
gate, explicit cancellation, no batch, no reverse requests; no dynamic-library ABI in v1).
No CacheBackend or BundleStore extension face exists in v1 (D62/S2); those are Phase 3
trigger-gated candidates.

## BuildAdapter

Operations (capability-gated): `probe`, `graph`, `plan`, `build`, `test`, `pack`, `clean`,
`artifacts`. Adapter probing returns native facts only; cross-target edges come from
explicit typed `needs` (`target:`, `target:<id>#<verb>`, `task:`, `artifact:<target>/<id>`),
not implicit manifest inference (D62/S6). Adapters never write into bridged source
directories (zero intrusion).

| Phase | Adapter | Notes |
|---|---|---|
| v1 | `cmake` | CMakePresets + CMake File API/`compile_commands.json` discovery; C/C++ target metadata; build/test/install invocation; artifact reporting; native parallelism preserved |
| v1 | `cargo` | `cargo metadata`, lockfile identity, build/test/pack invocation; owns Cargo dependency resolution and `Cargo.lock` |
| v1 | `process` | Explicit external-process description for fixture/glue targets |
| Phase 2b | `python` (PEP 517/uv) -> `node`/pnpm -> `dotnet`/NuGet -> `gradle`/Android -> `flutter`/Dart -> `swiftpm`/xcodebuild -> `colcon`/ROS 2 | Order by real fixture; every adapter needs a representative fixture + contract tests before entering mainline |
| Demand | `luarocks` | Only when a real rockspec project exists |
| Not core | Xmake/Xrepo | Reference corpus and optional package-management source only; not an engine or built-in adapter |

Coupled suites (Cargo, dotnet/NuGet, pnpm/npm workspaces, Flutter/pub, Gradle/Maven,
Python PEP 517 frontends) own their internal dependency resolution and lockfiles inside the
adapter; they are not forced through an orthogonal `DependencyProvider`. Language labels
are target metadata for UI/filtering only, not extension points.

## Toolchain / EnvironmentProvider

Supplies build tools, toolchains, project interpreters, and environment packages. v1 uses
Pixi (`pixi.toml`/`pixi.lock` remain authoritative) plus an explicit `system` fallback
marked `non-hermetic`; tools are discovered host-first (PATH path/version recorded).

- Explicit `[env.*]` bindings on targets/tasks or via `[defaults]` only; no implicit
  filename/platform matching.
- Phase 2 managed store is narrow: `pixi` and optional `uv` only; built-in pinned
  version/platform -> official URL + SHA-256 catalog; explicit
  `polyorch tool install <name>@<version>` only; mirror must match digest; atomic locked
  cache; `tool list|verify|remove`; never implicit/locked/frozen downloads; `--frozen`
  verifies and never installs.
- No `mode = auto|managed|system|path`, no implicit adapter-default discovery, no core
  delegation to rustup/mise/proto, no managed compilers/container engines/plugin binaries,
  and no toolchain bundling (D62/S5).
- PolyOrch orchestration scripts use the embedded QuickJS engine, not a provider-resolved
  interpreter (D62/S1); project Python/Node/Lua runtimes remain available to native
  adapters through their normal environment manifests.

## DependencyProvider

Supplies orthogonal external dependencies without copying dependency configuration into
`polyorch.toml`; native manifests/locks remain authoritative. v1 has no external
DependencyProvider. Phase 2a adds vcpkg and Conan (manifest mode/baseline and
`conan.lock`/profiles authoritative; independent namespaces; no second package lock;
conflicts/diagnostics reported). Xrepo is optional only on real demand; rosdep/system
providers are later candidates.

## ExecutionProvider

Controls where commands run. v1 is `host`. Phase 2a adds Docker and Podman with digest
locking, explicit UID/mount/network/platform settings, stdout/stderr isolation, and
rootless/platform diagnostics where available. Container image packaging is a separate
target/artifact task, not the same capability as executing commands inside a container.

## Packaging and Built-in Operations Boundary

Compiler/linker steps, archive formats (tar/zip/wheel/deb/rpm/OCI), and package-manager
semantics stay with native tools or explicit graph tasks. PolyOrch provides only built-in
deterministic filesystem atomics `copy` and `link`, exposed through one Rust operation
registry as TOML tasks, leaf CLI commands (`polyorch fs copy`/`fs link`), and embedded JS
host bindings (`polyorch.fs.*`). Packaging is performed by adapter `pack`/install verbs or
`exec` command tasks calling native tools; JS scripts generate layouts/manifests.

## References

- [`../architecture.md`](../architecture.md) — architecture baseline and diagrams
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §5-§6 — adapter/provider contracts and external protocol
- [`../plans/next-gen-orchestrator/PLAN.md`](../plans/next-gen-orchestrator/PLAN.md) — phase ordering and acceptance
- [`./environment.md`](./environment.md) — environment, platform, Linux compatibility details

## External Source Notes (C2)

- JSON-RPC 2.0 — https://www.jsonrpc.org/specification; LSP cancellation pattern — https://microsoft.github.io/language-server-protocol/specifications/specification-current (2026-12-18/21)
- Bazel toolchains/platforms/dependencies — https://bazel.build/extending/toolchains, https://bazel.build/concepts/platforms, https://bazel.build/concepts/dependencies (2026-12-21)
- colcon design/extension points — https://colcon.readthedocs.io/en/main/developer/design.html (2026-12-21)
- vcpkg manifest/versioning — https://vcpkg.io/en/docs/concepts/manifest-mode, https://vcpkg.io/en/docs/users/versioning; Conan lockfiles/profiles — https://docs.conan.io/2/tutorial/versioning/lockfiles.html, https://docs.conan.io/2/reference/config_files/profiles.html (2026-12-18)
