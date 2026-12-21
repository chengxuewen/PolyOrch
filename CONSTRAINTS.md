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

PolyOrch's target product is the next-generation Rust CLI/TOML orchestrator (D56-D62; implementation
starts on branch `next`, crates/workspace per `docs/plans/next-gen-orchestrator/PLAN.md`). The current
branch still carries the old CMake helper surface under `cmake/`, `tests/`, `examples/`, which is
maintenance-only (D61/R1). Governance lives under `.agents/` and `scripts/agents/`.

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

- `CMakeLists.txt` — `project(PolyOrch VERSION ...)` is the old-line version source until the D61/R1
  cutover; the manifest gate checks the current version surface. The next-generation line uses the
  Rust workspace/Cargo version and `.polyorch-version` (exact `X.Y.Z`) per DESIGN §8.
- `.agents/pixi.toml` — governance toolchain env (`serena`), never the repo-root manifest.
