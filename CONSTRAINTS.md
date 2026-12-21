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

PolyOrch's product is the next-generation Rust CLI/TOML orchestrator (D56-D65; built on branch
`next`, crates/workspace per `docs/plans/next-gen-orchestrator/PLAN.md`). The old CMake helper
surface remains only on the old line, maintenance-only for the ruled 90-day post-v0.1.0 window
(D61/R1, LR2). Governance lives under `.agents/` and `scripts/agents/`.

## Gate legs (`scripts/check.sh --list`)

<!-- BEGIN:check-legs -->
gate-i18n, i18n-selftest, skill-lint, gate-agents, gate-mcp, numbering, context-budget,
memory-digest, doc-links, check-promises, scripts-lint, generated-tracked, manifest,
tree-hygiene, commit-shape, gate-selftest, rule-ref-lint, inventory, ruling-evidence,
agents-links, quotas, doc-recon, entry, conventions, ci-workflows, quarantine,
gate-evidence, tests-layout, licenses, schema-drafts, schema-golden, diagnostics,
doc-examples, protocol-fixtures, workspace-fixtures, quickjs, agentskit-boundary,
mcp-probe
<!-- END:check-legs -->

> Every leg reports tri-state `ok`/`skip`/`fail`; `bash scripts/check.sh --strict` makes a skip on
> a required leg fail. Optional-leg skips are listed in `scripts/check.sh`.

## Workspace manifests

- `Cargo.toml` — `[workspace.package] version` is the version single source; `Cargo.lock` is
  committed; `rust-toolchain.toml` pins the stable toolchain/rustfmt/clippy; workspace
  `rust-version` declares MSRV (D65). `.polyorch-version` exact `X.Y.Z` follows DESIGN §8.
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
- **Contributor bootstrap boundary (D65):** new-line repo-root `bootstrap.sh` is the sole
  contributor entry for v1 Linux x64 (`-h`/`--help` side-effect-free exit 0; unknown arg
  exit 2; failure exit 1); A+ compiler detection uses `CC` then `cc`/`gcc`/`clang` with
  compile+link probe, reuses existing virtual env/`CC`, interactive prompt default Y for
  distro package install, non-interactive only with `--install-compiler`, and
  `--no-install-compiler` forbids writes; no system upgrade/shell rc/PATH/Cargo-config
  writes/compiler overwrite/compiler `curl|sh`; `--mirror cn` invocation-scoped and never
  writes user/repo Cargo or shell config; commit `rust-toolchain.toml`/`Cargo.lock`/MSRV
  and pin rustup-init version+SHA-256; no default Zig/Pixi/Nix; released-binary users
  need no Rust/C compiler; old-line governance `bootstrap.sh` not carried; repo bootstrap
  remains separate from `polyorch init`/`doctor`, D62/S5, and runtime `--frozen`.
