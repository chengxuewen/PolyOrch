---
name: rust-engineering
description: "Rust engineering workflow for PolyOrch Rust helpers and examples: fmt/clippy/test gates, unsafe/C-ABI review, MSRV/edition awareness, and regression tests. Use when writing, reviewing, or debugging Rust in PolyOrch's `examples/` or `cmake/PolyOrchRust*.cmake` surfaces."
type: rust
notes: "Rust helper faces and examples; read the affected manifest and cases"
---

# Rust Engineering (this workspace)

## Overview

- PolyOrch's Rust support is the **CMake helper surface** (`cmake/PolyOrchRustHelpers.cmake`,
  `cmake/PolyOrchFindRust.cmake`) plus the Rust example projects under `examples/rust-*` and
  their cases (`tests/cases/t-rust-*.cmake`). There is no root Cargo workspace and no
  `polyorch-core` crate.
- Read the affected example's `Cargo.toml` for live edge/edition/MSRV facts; version state is
  `CMakeLists.txt`'s `project(PolyOrch VERSION ...)`. Never guess; never cite a version from
  memory.
- The toolchain may come from the system or a Pixi environment via
  `polyorch_rust_setup(FROM system|pixi)`; do not assume a root `pixi.toml`. The governance
  env `.agents/pixi.toml` is tooling only.
- This skill is the **execution workflow**. The *knowledge* (style, patterns, security, testing,
  hooks) lives in `.agents/rules/rust/*.md` -- read the relevant file(s) instead of duplicating
  them here.

## When to Use

- Writing, reviewing, or debugging Rust code in `examples/` or the Rust CMake helper modules.
- Before committing any `.rs` or example `Cargo.toml` change.
- Any change touching `unsafe`, FFI/linker boundaries, or generated bindings; run the affected
  `tests/cases/` and `scripts/gate.sh`.
- When `cargo` / clippy / fmt fails and you need a triage path.

## Process (steps + checkpoints + exit)

1. **Read the real facts** (do not assume):
   - the affected example's `Cargo.toml` -> edition, `rust-version`, package/bin/lib shape;
   - `CMakeLists.txt` -> PolyOrch version and CMake floor;
   - the affected `tests/cases/t-rust-*.cmake` -> exact assertions and `# requires:` capabilities;
   - Checkpoint: you can state the version, edition/MSRV source, and the exact case commands.
2. **Load the relevant rule file(s)** from `.agents/rules/rust/` (`coding-style.md`, `patterns.md`,
   `security.md`, `testing.md`, `hooks.md`) -- only the ones the task actually touches.
3. **Write a thin vertical slice**; keep the change reviewable. Do not add `#[allow(...)]` to
   silence warnings unless justified in a comment.
4. **Run the gates** (exact commands from this repo):
   - `cmake -P tests/cases/<affected-case>.cmake`
   - `bash tests/run.sh` (offline) and `POLYORCH_TEST_E2E=1 bash tests/run.sh` (e2e) as relevant
   - `bash scripts/check.sh --strict` -- governance gate
   - `bash scripts/gate.sh` -- product gate when `cmake/`/tests/examples changed
   - When editing a standalone example crate directly: `cargo fmt --manifest-path <example>/Cargo.toml -- --check`,
     `cargo clippy --manifest-path <example>/Cargo.toml -- -D warnings`,
     `cargo test --manifest-path <example>/Cargo.toml` (if cargo is available).
   - Checkpoint: all applicable gates green.
5. **Unsafe / C ABI / bindings**: every `unsafe` block needs a `// SAFETY:` comment stating the
   invariant; run the relevant binding example/case (for example `tests/cases/t-rust-bindings.cmake`
   or the `examples/rust-link-c` / `examples/rust-bindings` cases).
6. **Pre-commit**: run `bash scripts/check.sh --strict`; the `pre-commit` hook runs
   `agents-cli.py check --staged` (read-only). Do not bypass it with `--no-verify`, and run
   `python3 scripts/agents/agents-cli.py sync` yourself before staging when sources changed.
7. **Exit condition**: gates green **and** the evidence (command output) quoted in the change
   summary. "Looks right" is not evidence.

## Rationalizations (anti-excuse)

| Excuse | Rebuttal |
|--------|----------|
| "I'll run clippy later" | For crate changes clippy is `-D warnings`; run it now or let CI fail. |
| "`#[allow(dead_code)]` is harmless" | It hides real debt; justify it or remove the code. |
| "fmt is cosmetic" | Formatting drift is review noise; check the touched crate or file. |
| "MSRV is probably fine" | Read the affected `Cargo.toml` `rust-version`; do not guess. |
| "unsafe is obvious here" | Every `unsafe` needs `// SAFETY:` + a reviewer-visible invariant. |
| "skip the slow test" | The gate runs the affected case; a silently skipped test is a red flag. |

## Red Flags

- `#[allow(...)]` or `#[ignore]` added without a justification comment.
- `--no-verify` used to commit.
- An `unsafe` block with no `// SAFETY:`.
- Editing generated host layers directly (edit `.agents/` then sync).
- Hardcoding a version/edition instead of reading `Cargo.toml` / `CMakeLists.txt`.
- Assuming a root `pixi.toml` or root Cargo workspace.

## Verification (evidence)

- Quote the actual green output of the affected cases plus `bash scripts/gate.sh` (or the
  governance gate) and any crate-local `cargo fmt/clippy/test` runs.
- For unsafe/FFI: the `// SAFETY:` comment and the affected binding case result.

## References (progressive disclosure -- read on demand)

- `.agents/rules/rust/coding-style.md` -- naming, structure, idioms.
- `.agents/rules/rust/patterns.md` -- ownership, error handling, concurrency patterns.
- `.agents/rules/rust/security.md` -- unsafe/FFI/untrusted input.
- `.agents/rules/rust/testing.md` -- unit/integration test patterns.
- `.agents/rules/rust/hooks.md` -- Rust hooks conventions.
- `CONSTRAINTS.md` + `scripts/check.sh --list` -- gate census.
- `.agents/skills/rust-testing/SKILL.md` -- Rust testing patterns.
