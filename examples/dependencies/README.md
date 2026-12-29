# Dependency Provider Example (managed vcpkg + Conan, default Pixi toolchain)

> Note: this directory was formerly `examples/cpp-deps`; commands now use `examples/dependencies/` and targets `vcpkg_smoke`/`conan_smoke`.

This example workspace demonstrates both built-in DependencyProviders with real native
manifests and CMake consumers. The native tools remain authoritative; `polyorch.toml`
only binds targets to `[deps.<id>]` providers and selects the toolchain environment.

## Prerequisites

The default configuration uses the shared `pixi` environment/toolchain environment for
CMake, Ninja, C/C++ compilers, and Conan. The committed `pixi.toml`/`pixi.lock` declare
that environment; materialize it with `pixi install --locked` or let default-mode
`deps install`/execution materialize it:

- `pixi` on PATH (or the bundled released pixi)
- `fmt` uses PolyOrch's managed pinned vcpkg bundle (`tool = "managed"`,
  `tool_version = "2026-11-30"`). Install it once in default mode (or let default
  execution auto-ensure it from the pinned catalog):

```bash
./polyorch.sh cli tool install vcpkg@2026-11-30
```

The explicit `system` toolchain environment stays available for host-tool compatibility
with `--env system --toolchain system` (config switch: change `defaults.env`/`defaults.toolchain`
and each `deps.<id>.toolchain` to `"system"`). The managed vcpkg executable stays in the
private tool cache; only the toolchain environment (compiler/CMake/Conan) switches. The
default Pixi environment includes Conan 2.x; its first run may download packages from the
configured remote. The committed Conan profile pins the settings used to resolve the
fixture lock; adjust `conan-profile` if your compiler version differs.

PolyOrch materializes dependencies under
`.polyorch/deps/<provider>/<binding-id>/<toolchain-id>` and Conan state under the
workspace-local home `.polyorch/conan-home/<binding-id>/<toolchain-id>` (explicit
`conan_home` is a base resolving to `<conan_home>/<toolchain-id>`), never reading ambient
`~/.conan2` implicitly. In the TUI, select an Environments node and press `a`
(`Activate`) to switch the session to `pixi` or `system` with linked env+toolchain;
`d` (`Reset`) returns to the startup default without editing `polyorch.toml`. `VCPKG_ROOT` is derived from the managed
bundle root; for a host-provided vcpkg (`tool = "system"`) set `VCPKG_ROOT` to a
directory containing `.vcpkg-root` or expose vcpkg under `<prefix>/bin` with
`<prefix>/share/vcpkg`.

## Commands

From the repository root:

```bash
./polyorch.sh cli --manifest examples/dependencies/polyorch.toml deps install --json
./polyorch.sh cli --manifest examples/dependencies/polyorch.toml build target:vcpkg_smoke
./polyorch.sh cli --manifest examples/dependencies/polyorch.toml build target:conan_smoke
./polyorch.sh cli --manifest examples/dependencies/polyorch.toml build target:vcpkg_smoke --locked
./polyorch.sh cli --manifest examples/dependencies/polyorch.toml build target:conan_smoke --locked
./polyorch.sh cli --manifest examples/dependencies/polyorch.toml build target:conan_smoke --frozen
./polyorch.sh cli --manifest examples/dependencies/polyorch.toml install target:vcpkg_smoke
./polyorch.sh cli --manifest examples/dependencies/polyorch.toml install target:conan_smoke
./polyorch.sh cli --manifest examples/dependencies/polyorch.toml pack bundle:dependencies
./polyorch.sh cli --manifest examples/dependencies/polyorch.toml install bundle:dependencies --prefix dist/install/dependencies
./polyorch.sh cli --manifest examples/dependencies/polyorch.toml doctor --json
./polyorch.sh tui examples/dependencies              # use a inside Environments to switch
# Explicit system toolchain override (host-tool/non-hermetic path):
./polyorch.sh cli --manifest examples/dependencies/polyorch.toml build target:vcpkg_smoke --env system --toolchain system
./polyorch.sh cli --manifest examples/dependencies/polyorch.toml build target:conan_smoke --env system --toolchain system
```

Both targets configure default managed install prefixes (`dist/install/vcpkg_smoke` and
`dist/install/conan_smoke`), so `install target:<id>` works without `--prefix`; an owned
unchanged prefix repeats transactionally, while foreign/modified destinations prompt in
an interactive terminal or require `--replace` in non-interactive runs. Explicit
`--prefix` still overrides the configured destination.

`[bundles.dependencies]` combines both targets with `layout = "isolated"` for multi-target
export. `pack bundle:dependencies` stages both member SDK trees, and bundle install uses
the shared managed lifecycle with an explicit prefix such as
`install bundle:dependencies --prefix dist/install/dependencies`; each member lands in
its isolated directory (`vcpkg_smoke/`, `conan_smoke/`) so the differing native `LICENSE`
files do not collide.

Both native projects produce a complete relocatable SDK for `pack`/`install`:
a small library plus header, CMake package config/export, pkg-config `.pc`, license,
and CTest smoke test. The Conan recipe copies the resolver package `include/`/`lib/`
payload into the provider output prefix and uses PolyOrch's `CMAKE_PREFIX_PATH`/
`CMAKE_TOOLCHAIN_FILE` rather than Conan CMakeDeps absolute package-folder metadata, so
the exported SDK stays relocatable and leak-free. The vcpkg target builds a static
library and executable linked to the provider's `fmt`.

The first default-mode run materializes:

- `.polyorch/deps/vcpkg/fmt/pixi/x64-linux/` (vcpkg installed tree; `fmt` headers/libs)
- `.polyorch/deps/conan/zlib/pixi/` (Conan generator output including `conan_toolchain.cmake`)
- `.polyorch/conan-home/zlib/pixi/` (workspace-local Conan home/profile state)
- `.polyorch/cache/vcpkg/fmt/pixi/` (downloads/binary cache/buildtrees/packages)

Each binding+toolchain has its own local prefix under
`.polyorch/deps/<provider>/<binding-id>/<toolchain-id>/`, so multiple vcpkg/Conan
bindings and `system`/`pixi` toolchains never share installed state. Old
single-toolchain directories under `.polyorch/deps/<provider>/<binding-id>/` or
`.polyorch/conan-home/<binding-id>/` are legacy state and are not reused; remove them
manually after stopping active runs when cleaning up (v1 has no `deps clean` command).

> **D96 local-state semantics (implemented 2026-12-25):** each dependency/env state
> path has an ownership/completion marker under `.polyorch/state/` and is reused or
> verified only when its fingerprint and required outputs are complete. Do not delete
> parent directories that contain current `<toolchain-id>` children; legacy/unmarked
> leaves are refused untouched and reported by `polyorch doctor` for manual move/rename
> (v1 has no clean/GC command). State paths are symlink-confined, rebuilds are
> journaled with startup recovery, and legacy cleanup rules are in
> [`../../docs/plans/local-state-architecture/DESIGN.md`](../../docs/plans/local-state-architecture/DESIGN.md).

vcpkg's CMake prefix
contribution points at the effective triplet directory (`<prefix>/<triplet>`), while
`VCPKG_INSTALLED_DIR` remains the binding root. Conan contributes its toolchain and output
prefix directly to CMake.

The default `pixi` toolchain resolves provider tools strictly from the selected Pixi
environment (no host PATH fallback); default `--frozen` verifies existing
env/tool/prefix/profile state without tool invocation or network. The explicit `system`
toolchain override keeps host-tool compatibility and is rejected by `--frozen` because
that env is non-hermetic. A full local smoke runner reuses this workspace via
`scripts/ci/test-deps-real.sh [vcpkg|conan|all]` (default Pixi paths plus explicit system
override).
