# Polyglot Tutorial Workspace

This public example workspace demonstrates PolyOrch's first-phase core five stacks in one
repository: C/C++ (CMake), Rust (Cargo), C# (.NET), Python (uv), and JavaScript/TypeScript
(pnpm). Native manifests stay authoritative; `polyorch.toml` only connects adapters,
bindings, and explicit typed `needs`.

## Prerequisites

`env.dev` uses the committed `pixi.toml`/`pixi.lock` binding (`provider = "pixi"`),
which provisions CMake/Ninja, C/C++ compilers, Cargo/Rust, Python/uv, Node.js/pnpm, and
the .NET 8 SDK on demand on first execution (or via `polyorch env install`); `plan` and
`--dry-run` are read-only, while `--frozen` verifies an already-prepared environment
without network/install/writes. Official release archives include the pinned `pixi`
executable beside `polyorch`; development trees may use `pixi` on PATH. Declare
additional static `[env.*]` bindings and pass `--env <binding-id>` to switch; `system`
is available only as an explicit opt-in binding. Native manifests and locks stay
authoritative; this remains a host-kernel workspace rather than an OS-hermetic claim.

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
full-screen Workspace Outline TUI (Targets and Tasks plus read-only Environments/
Dependencies/Execution nodes, Needs/Used by references, resolved env/deps/exec and tool
hints, mouse and scrollbar drag, Action Palette; `?` shows `Keybindings`; `--plain` or
non-TTY/CI/TERM/dry-run keeps the line-oriented snapshot/REPL). `./polyorch.sh cli -h` and
`./polyorch.sh tui -h` show static wrapper help; released binary users can replace
`./polyorch.sh cli` with `polyorch` and pass the same `--manifest` arguments.

## Build and Test

Run normal-mode commands per target from the repository root (configure/build outputs
land under `.polyorch/build/` inside the example workspace):

```bash
polyorch --manifest examples/tutorial/polyorch.toml build target:cpp
polyorch --manifest examples/tutorial/polyorch.toml test target:cpp
polyorch --manifest examples/tutorial/polyorch.toml pack target:cpp
polyorch --manifest examples/tutorial/polyorch.toml install target:cpp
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
polyorch --manifest examples/tutorial/polyorch.toml pack target:python
polyorch --manifest examples/tutorial/polyorch.toml run target:python
polyorch --manifest examples/tutorial/polyorch.toml run target:dotnet
polyorch --manifest examples/tutorial/polyorch.toml clean target:dotnet
```

`target:cpp` carries a demo install prefix binding (`dist/install/cpp`) so `install`
materializes the validated CMake SDK there; without a CLI/config prefix, describe and
TUI report `install` disabled with the missing-prefix reason. Repeating `install`
replaces the owned unchanged prefix transactionally (removing stale owned files). A
foreign or modified non-empty prefix prompts in an interactive terminal (default No) and
fails closed in `--json`/non-TTY/CI contexts with
`POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED`; pass `--replace` to authorize
replacement. `clean` only removes the build tree and leaves `dist/install/cpp` in place.

Native toolchains may not be installed on every development or CI host. Automated contract
tests validate schema/query/plan behavior and use fake-tool boundaries for the Python,
Node, and dotnet command paths; real native build verification depends on the host tools.
Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild, and Colcon/ROS 2 public examples are
deferred to later scope; their adapters remain covered by existing language fixtures.
