---
paths:
  - "**/*.rs"
  - "**/Cargo.toml"
---
# Rust Hooks

> This file extends [common/hooks.md](../common/hooks.md) with Rust-specific content.

## Repository hooks

PolyOrch installs git hooks with `bash scripts/install-hooks.sh` (copied into `.git/hooks`;
never `hooksPath`):

- `pre-commit` -- `python3 scripts/agents/agents-cli.py check --staged` (read-only staged-index
  validation through AgentsKit plus PolyOrch hubs; run `sync` yourself after editing `.agents/`).
- `commit-msg` -- C9 commit-shape enforcement.

## Rust verification after edits

- Run the affected CMake case: `cmake -P tests/cases/t-rust-<name>.cmake`.
- Run the offline suite: `bash tests/run.sh`; e2e when relevant:
  `POLYORCH_TEST_E2E=1 bash tests/run.sh`.
- Governance gate: `bash scripts/check.sh --strict`; product gate: `bash scripts/gate.sh`.
- If editing a standalone example crate directly, use `cargo fmt/clippy/test --manifest-path
  <example>/Cargo.toml` when cargo is available; do not assume a root workspace.
