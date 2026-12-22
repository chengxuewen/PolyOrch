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

```bash
polyorch --manifest examples/tutorial/polyorch.toml list --json
polyorch --manifest examples/tutorial/polyorch.toml plan target:rust --json
```

Per-stack build/test commands and prerequisites are documented in
[the tutorial](../docs/tutorials.md) and `examples/tutorial/README.md`.

## Deferred Public Examples

Gradle/Android, Flutter/Dart, SwiftPM/xcodebuild, and Colcon/ROS 2 adapters already exist
and remain covered by language-adapter fixtures, but their dedicated public examples and
tutorials are later scope.
