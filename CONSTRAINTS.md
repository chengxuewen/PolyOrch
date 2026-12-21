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
- **Next-generation implementation constraints (D64):** keep `polyorch.lock` portable
  (per-platform resolution only; no host paths/executable digests/output content digests;
  informational CLI/adapter versions excluded from identity); `plan`/`--dry-run` use only
  readonly probes and `--frozen` makes no PolyOrch network/download/install/lock-env writes
  (allowed task outputs/logs/provenance; host not claimed OS-hermetic; `system` never
  silently substituted); closed config schema (single-provider bindings, platform_sets,
  typed selectors, no free-form metadata); copy/link/host fs/archive extraction use
  fd-relative confinement + declared-output writes + strict allowlist extraction; core
  computes canonical tree SHA-256 provenance/artifacts and recomputes adapter/plugin
  metadata; secrets redact best-effort streaming literal only with documented limits;
  release guard exact git porcelain-v2 clean start/end + tracked config/lock/scripts +
  no dev override + lock match; external plugins only via `[plugins.<id>]` explicit
  command/clean env/secrets with lock/local digest verification and four-face JSON-RPC
  fixtures passing; phases 0a/0b/1a/1b/2a-1/2a-2/2b/2c/3 with no schema freeze before
  0a decisions and tests.
