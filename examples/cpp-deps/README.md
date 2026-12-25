# C/C++ Dependency Provider Example (managed vcpkg + Conan toolchain switch)

This example workspace demonstrates both built-in DependencyProviders with real native
manifests and CMake consumers. The native tools remain authoritative; `polyorch.toml`
only binds targets to `[deps.<id>]` providers and selects the toolchain environment.

## Prerequisites

The default configuration uses the explicit `system` toolchain environment for the
provider commands (`--toolchain system`):

- `conan` 2.x with a configured `conancenter` remote (first run may download packages)
- `cmake`, `ninja`, and host C/C++ compilers

`fmt` uses PolyOrch's managed pinned vcpkg bundle (`tool = "managed"`,
`tool_version = "2026-11-30"`). Install it once in default mode (or let default
execution auto-ensure it from the pinned catalog):

```bash
./polyorch.sh cli tool install vcpkg@2026-11-30
```

The committed `pixi.toml`/`pixi.lock` declare a second toolchain environment with
CMake, Ninja, C/C++ compilers, and Conan. Switch to it for one invocation with
`--env pixi --toolchain pixi` (config switch: change `defaults.toolchain` and each
`deps.<id>.toolchain` to `"pixi"`). The managed vcpkg executable stays in the private
tool cache; only the toolchain environment (compiler/CMake/Conan) switches. The
committed Conan profile pins the settings used to resolve the fixture lock; adjust
`conan-profile` if your host compiler version differs.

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
./polyorch.sh cli --manifest examples/cpp-deps/polyorch.toml deps install --json
./polyorch.sh cli --manifest examples/cpp-deps/polyorch.toml build target:cpp_vcpkg
./polyorch.sh cli --manifest examples/cpp-deps/polyorch.toml build target:cpp_conan
./polyorch.sh cli --manifest examples/cpp-deps/polyorch.toml build target:cpp_vcpkg --locked
./polyorch.sh cli --manifest examples/cpp-deps/polyorch.toml build target:cpp_conan --locked
./polyorch.sh cli --manifest examples/cpp-deps/polyorch.toml build target:cpp_vcpkg --env pixi --toolchain pixi
./polyorch.sh cli --manifest examples/cpp-deps/polyorch.toml build target:cpp_conan --env pixi --toolchain pixi
./polyorch.sh cli --manifest examples/cpp-deps/polyorch.toml build target:cpp_conan --env pixi --toolchain pixi --frozen
./polyorch.sh cli --manifest examples/cpp-deps/polyorch.toml doctor --env pixi --toolchain pixi --json
./polyorch.sh tui examples/cpp-deps              # use a inside Environments to switch
./polyorch.sh tui examples/cpp-deps --env pixi --toolchain pixi
```

The first default-mode run materializes:

- `.polyorch/deps/vcpkg/fmt/system/x64-linux/` (vcpkg installed tree; `fmt` headers/libs)
- `.polyorch/deps/conan/zlib/system/` (Conan generator output including `conan_toolchain.cmake`)
- `.polyorch/conan-home/zlib/system/` (workspace-local Conan home/profile state)
- `.polyorch/cache/vcpkg/fmt/system/` (downloads/binary cache/buildtrees/packages)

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

The default `system` toolchain keeps host-tool compatibility (and is rejected by
`--frozen` because system env is non-hermetic). `--toolchain pixi` resolves provider tools
strictly from the selected Pixi environment (no host PATH fallback); with `--env pixi
--toolchain pixi`, `--frozen` verifies existing env/tool/prefix/profile state without
tool invocation or network. A full local smoke runner reuses this workspace via
`scripts/ci/test-deps-real.sh`.
