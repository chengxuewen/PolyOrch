# PolyOrch Examples

This directory holds tracked public example workspaces that use the next-generation
`polyorch` CLI with existing adapters and closed TOML configuration. Examples are real
polyglot workspaces, not fixtures or test stubs; they are also exercised by deterministic
contract tests that avoid requiring every native toolchain on the host.

## Core Five-Stack Example

| Stack | Adapter | Example path |
| :--- | :--- | :--- |
| C/C++ (CMake) | `cmake` | `examples/tutorial/cpp/` |
| Rust (Cargo) | `cargo` | `examples/tutorial/rust/` |
| C# (.NET) | `dotnet` | `examples/tutorial/dotnet/` |
| Python (uv) | `python` | `examples/tutorial/python/` |
| JavaScript/TypeScript (pnpm) | `node` | `examples/tutorial/js-ts/` |

The workspace manifest is `examples/tutorial/polyorch.toml`. Start with read-only
queries:

From the repository root after `./bootstrap.sh`:

```bash
./polyorch.sh cli --manifest examples/tutorial/polyorch.toml list --json
./polyorch.sh cli --manifest examples/tutorial/polyorch.toml plan target:rust --json
./polyorch.sh tui examples/tutorial
./polyorch.sh tui --manifest examples/tutorial/polyorch.toml
```

On an interactive TTY with execution gates passing, `./polyorch.sh tui` opens the
full-screen Workspace Outline TUI (Targets and Tasks plus read-only Environments/
Dependencies/Execution nodes, Needs/Used by references, resolved env/deps/exec and tool
hints, mouse/scrollbar drag, clickable contextual footer actions and context-aware
Action Palette; `--env` selects a declared binding; use `?` for `Keybindings`; `--plain`
keeps the line-oriented snapshot/REPL). With a released/standalone binary, use
`polyorch --manifest examples/tutorial/polyorch.toml ...` directly;
`./polyorch.sh cli -h` and `./polyorch.sh tui -h` show the static wrapper help.

Per-stack build/test commands and prerequisites are documented in
[the tutorial](../docs/tutorials.md) and `examples/tutorial/README.md`.

## Dependency Provider Example

`examples/dependencies/` is one shared workspace (`dependencies-example`) demonstrating
the built-in `vcpkg` and `conan` dependency providers together. It has two targets,
`vcpkg_smoke` and `conan_smoke`, with one shared `polyorch.toml`/`polyorch.lock` and one
shared `pixi.toml`/`pixi.lock` toolchain environment (the default `pixi` env/toolchain,
with explicit `system` override); `vcpkg/` and `conan/` remain
provider source subdirectories. Both targets have default managed install prefixes
(`dist/install/vcpkg_smoke`, `dist/install/conan_smoke`), and the explicit
`bundle:dependencies` (`isolated` layout) example stages/installs both targets together.
See [`dependencies/README.md`](./dependencies/README.md) for commands and prerequisites,
and `scripts/ci/test-deps-real.sh [vcpkg|conan|all]` for the optional real-tool smoke.

## Rust-Core Bindings and Web UI Example

`examples/bindings/` is one workspace (`bindings-example`) demonstrating a Rust core
crate (`rust_core`) that links the CMake C++ utility library `cpp_util`, exports a C
ABI, and is consumed by C, C++, Python, C#, and JS/TS Node bindings plus a browser
web UI through a local Node HTTP bridge over the Node binding. It uses explicit typed
`needs`, generated native locks, and the shared Pixi environment; every target
has an `install` action (native managed CMake install for C/C++ targets; custom
JS actions for Rust/Python/C#/Node/Web) with per-target prefixes under
`dist/install/bindings/<target>/`, and four thin group tasks
(`install_native`, `install_native_web`, `install_python_csharp`,
`install_all`) compose subsets or all. `clean-staging-root` explicitly cleans
known legacy staging entries; `packaging/build_release.py` builds/verifies
per-ecosystem self-contained release packages + manifest/checksums/SBOM. See
[`bindings/README.md`](./bindings/README.md) for the directory tree, architecture,
diagrams, commands, and honest limits; optional real smoke is
`scripts/ci/test-examples-real.sh bindings`.

## Deferred Public Examples

Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild, and Colcon/ROS 2 adapters already exist
and remain covered by language-adapter fixtures, but their dedicated public examples and
tutorials are later scope.
