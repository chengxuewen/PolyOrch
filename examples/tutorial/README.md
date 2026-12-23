# Polyglot Tutorial Workspace

This public example workspace demonstrates PolyOrch's first-phase core five stacks in one
repository: C/C++ (CMake), Rust (Cargo), C# (.NET), Python (uv), and JavaScript/TypeScript
(pnpm). Native manifests stay authoritative; `polyorch.toml` only connects adapters,
bindings, and explicit typed `needs`.

## Prerequisites

Install the native toolchains for the stacks you invoke: CMake with a generator/Ninja and
a C/C++ compiler, Cargo/Rust, the .NET 8 SDK, uv, and Node.js with pnpm. `env.dev` uses the
explicit non-hermetic `system` provider, so tools come from the host environment; this
workspace is not a locked/frozen or hermetic build claim.

## Read-Only Queries

From the repository root:

```bash
./polyorch.sh cli --manifest examples/tutorial/polyorch.toml list --json
./polyorch.sh cli --manifest examples/tutorial/polyorch.toml describe target:cpp --json
./polyorch.sh cli --manifest examples/tutorial/polyorch.toml plan target:rust --json
./polyorch.sh tui examples/tutorial
./polyorch.sh tui --manifest examples/tutorial/polyorch.toml
```

On an interactive TTY with execution gates passing, `./polyorch.sh tui` opens the
full-screen Workspace Outline TUI (Targets and Tasks, Needs/Used by references, mouse
and scrollbar drag, Action Palette; `?` shows `Keybindings`; `--plain` or
non-TTY/CI/TERM/dry-run keeps the line-oriented snapshot/REPL). `./polyorch.sh cli -h` and
`./polyorch.sh tui -h` show static wrapper help; released binary users can replace
`./polyorch.sh cli` with `polyorch` and pass the same `--manifest` arguments.

## Build and Test

Run normal-mode commands per target from the repository root (configure/build outputs
land under `.polyorch/build/` inside the example workspace):

```bash
polyorch --manifest examples/tutorial/polyorch.toml build target:cpp
polyorch --manifest examples/tutorial/polyorch.toml test target:cpp
polyorch --manifest examples/tutorial/polyorch.toml build target:rust
polyorch --manifest examples/tutorial/polyorch.toml test target:rust
polyorch --manifest examples/tutorial/polyorch.toml build target:dotnet
polyorch --manifest examples/tutorial/polyorch.toml test target:dotnet
polyorch --manifest examples/tutorial/polyorch.toml build target:python
polyorch --manifest examples/tutorial/polyorch.toml test target:python
polyorch --manifest examples/tutorial/polyorch.toml build target:node_js
polyorch --manifest examples/tutorial/polyorch.toml test target:node_js
polyorch --manifest examples/tutorial/polyorch.toml build target:node_ts
polyorch --manifest examples/tutorial/polyorch.toml test target:node_ts
```

Native toolchains may not be installed on every development or CI host. Automated contract
tests validate schema/query/plan behavior and use fake-tool boundaries for the Python,
Node, and dotnet command paths; real native build verification depends on the host tools.
Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild, and Colcon/ROS 2 public examples are
deferred to later scope; their adapters remain covered by existing language fixtures.
