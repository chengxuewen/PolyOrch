# CONSTRAINTS

> Generated from `.agents/templates/CONSTRAINTS.md` + `scripts/check.sh --list`
> (the always-on core lives in `.agents/rules/common/constraints.md`).
> The single gate-leg census is `scripts/check.sh --list`. Never hand-edit (C7).

## Always-On Core (five)

1. Verify immediately after every change; on failure STOP, re-read, restore -- never stack a fix.
2. Never weaken or bypass a gate to make a change pass.
3. Never hand-edit a generated layer; edit the true source, then re-sync.
4. No batch starts without the user's explicit authorization; silence/"continue" is not approval.
5. Every conclusion carries evidence (file:line or a reproducible command); unproven = speculation.

## Scope

PolyOrch is the CMake helper surface for polyglot monorepo build orchestration. Product code lives
under `cmake/`, `tests/`, `examples/`; governance lives under `.agents/` and `scripts/agents/`.

## Gate legs (`scripts/check.sh --list`)

<!-- BEGIN:check-legs -->
gate-i18n, i18n-selftest, skill-lint, gate-agents, gate-mcp, numbering, context-budget,
memory-digest, doc-links, check-promises, scripts-lint, generated-tracked, manifest,
tree-hygiene, commit-shape, gate-selftest, rule-ref-lint, inventory, ruling-evidence,
agents-links, quotas, doc-recon, entry, legacy-conventions, legacy-gate, mcp-probe
<!-- END:check-legs -->

> Every leg reports tri-state `ok`/`skip`/`fail`; `bash scripts/check.sh --strict` makes a skip on
> a required leg fail. Optional-leg skips are listed in `scripts/check.sh`.

## Workspace manifests

- `CMakeLists.txt` — `project(PolyOrch VERSION ...)` is the single version source; the manifest
  gate (adapted for PolyOrch) checks the version surface.
- `.agents/pixi.toml` — governance toolchain env (`serena`), never the repo-root manifest.
