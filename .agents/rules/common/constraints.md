# Development Constraints

> Always-on bottom-line layer rendered into every host's resident context.
> Edit this file here, never in a generated host layer.

## Always-On Core (five)

| # | Constraint | Why always-on |
|---|---|---|
| 1 | Verify immediately after every change; on failure STOP, re-read, restore -- never stack a fix on an unverified failure. | The largest measured token-waste source. |
| 2 | Never weaken or bypass a gate to make a change pass. | Gates are the constitution; weakening one hides the failure it catches. |
| 3 | Never hand-edit a generated layer; edit the true source, then re-sync. | Hand edits are silently overwritten and corrupt the projection contract (C7). |
| 4 | No batch starts without the user's explicit authorization; silence or "continue" is not approval. | Stage gates prevent scope creep and cross-stage mixing. |
| 5 | Every conclusion carries evidence (file:line or a reproducible command); unproven claims are labelled speculation. | The evidence standard every review and audit role depends on. |

## PolyOrch-specific constraints

- **Out-of-tree builds:** configure/build suites out of tree (never write `CMakeCache.txt` or
  `CMakeFiles/` into the source tree).
- **Version single source:** `project(PolyOrch VERSION ...)` in `CMakeLists.txt`; update the
  sentinel/version tests in the same change.
- **Language artifacts:** English for all artifacts (C4); canonical Chinese brand strings and
  marked trigger phrases are the only exceptions.
- **Generated layer:** `.agents/` is the source; generated hubs and MCP/openCode layers are checked
  by `python3 scripts/agents/agents-cli.py check` (C7).

## Lockfiles and reproducibility

- Commit lockfiles beside any manifest whose resolution they pin (for example
  `pkg-deps/conan-tool/pixi.lock`); never hand-edit a lockfile.
- `.agents/pixi.toml` is governance tooling only; do not treat it as a product manifest.

## Scope boundary

PolyOrch is the CMake helper surface for polyglot monorepo build orchestration. Product code lives
under `cmake/`, `tests/`, `examples/`; governance lives under `.agents/` and `scripts/agents/`.
