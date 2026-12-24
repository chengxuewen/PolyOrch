# C/C++ Dependency Provider Example (vcpkg + Conan)

This example workspace demonstrates both built-in DependencyProviders with real native
manifests and CMake consumers. The native tools remain authoritative; `polyorch.toml`
only binds targets to `[deps.<id>]` providers.

## Prerequisites

Expose these tools on `PATH` (the example uses the explicit `system` environment
provider):

- `vcpkg` with its ports registry (manifest mode; first run may download/build ports)
- `conan` 2.x with a configured `conancenter` remote (first run may download packages)
- `cmake`, `ninja`, and host C/C++ compilers

The committed Conan profile pins the settings used to resolve the fixture lock; adjust
`conan-profile` if your host compiler version differs. PolyOrch materializes dependencies
under `.polyorch/deps/` but does not download or install the `vcpkg` or `conan`
executables themselves (v1 keeps provider tools host-provided; the managed tool store is
limited to `pixi`/optional `uv`). Both the CLI and full-screen TUI inherit the shell
`PATH`, so export a `PATH` containing `vcpkg`, `conan`, `cmake`, `ninja`, and a C/C++
compiler before launching them. For example, when host `g++` is absent, reuse the
tutorial Pixi toolchain:

```bash
export PATH="$PWD/examples/tutorial/.pixi/envs/default/bin:/path/to/vcpkg:/path/to/conan/bin:$PATH"
```

If a provider tool is missing, the run fails closed with
`POLYORCH_TOOL_MISSING: provider `<name>` requires executable `<name>` on PATH`; if the
C++ compiler is missing, `doctor`/TUI reports `missing C++ compiler in env system`.

## Commands

From the repository root:

```bash
./polyorch.sh cli --manifest examples/cpp-deps/polyorch.toml build target:cpp_vcpkg
./polyorch.sh cli --manifest examples/cpp-deps/polyorch.toml build target:cpp_conan
./polyorch.sh cli --manifest examples/cpp-deps/polyorch.toml build target:cpp_vcpkg --locked
./polyorch.sh cli --manifest examples/cpp-deps/polyorch.toml build target:cpp_conan --locked
./polyorch.sh tui examples/cpp-deps
```

The first default-mode run materializes:

- `.polyorch/deps/vcpkg/fmt/x64-linux/` (vcpkg installed tree; `fmt` headers/libs)
- `.polyorch/deps/conan/zlib/` (Conan generator output including `conan_toolchain.cmake`)

Each binding has its own local prefix under `.polyorch/deps/<provider>/<binding-id>/`,
so multiple vcpkg or Conan bindings never share installed state. vcpkg's CMake prefix
contribution points at the effective triplet directory (`<prefix>/<triplet>`), while
`VCPKG_INSTALLED_DIR` remains the binding root. Conan contributes its toolchain and output
prefix directly to CMake.

The example intentionally uses `provider = "system"` so it can exercise host-installed
package managers; `--frozen` is rejected for the system provider by design. The adapter
and provider contract tests cover locked/frozen behavior with deterministic fake tools.
A full local smoke runner can reuse this workspace via `scripts/ci/test-deps-real.sh`.
