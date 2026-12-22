# Migration and Old-Line Cutover Policy

PolyOrch v1 is a direct replacement on branch `next` with no compatibility layer
(D61/R1, LR1). The old CMake product tree is maintenance-only until the v0.1.0 cutover
plus the ruled **90-day post-v0.1.0 maintenance window** (LR2); exact cutoff date is
**TBD** and is recorded at the v0.1.0 release checkpoint.

## What changes

| Old line (maintenance-only) | New line (`next`, v1) |
|---|---|
| CMake helper modules under `cmake/` and old test harness | Rust workspace CLI `polyorch` from `crates/` |
| CMake cache/variable configuration | closed static `polyorch.toml` schema v1 (`schemas/polyorch.schema.json`) |
| implicit/old helper wiring | explicit typed `needs`, artifact refs, single-provider bindings |
| legacy test entrypoints | `polyorch build/test/pack/run/clean`, query JSON contracts, NDJSON events |
| source build + toolchain assumptions | prebuilt release archive `polyorch-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz`, wrapper `tools/polyorch` |

No old CMake compatibility API is carried into new crates; there is no automatic
migration of old CMake projects. Follow `docs/tutorials.md` to author a v1
`polyorch.toml` and native manifests; `polyorch init` scaffolds a minimal workspace.
Schema migration of v1 configs is explicit: Phase 2a-2 provides the `polyorch migrate`
contract scaffold (version dispatch table exposed in `schema --json`; empty in v1).
Every v1 invocation is an explicit refusal (`POLYORCH_CONFIG_MIGRATION_UNSUPPORTED`,
exit 2, detail lists source/target/current schema and available migrations) and performs
no file writes; v1 never auto-migrates or rewrites configs implicitly. Future schema
bumps add explicit migration entries/version dispatch without silent migration.

## Cutover sequence (v0.1.0)

1. Phase 1b gates pass (release archive/wrapper/notices, old-glibc smoke, benchmark
   baseline, onboarding/governance docs) and remaining blockers are resolved or the
   release gates pass (AgentsKit MIT license confirmed; solo-maintainer credential waiver D71).
2. Tag `v0.1.0` from a clean commit; `scripts/ci/check-release-metadata.py --require-clean
   --require-tag` verifies tag/Cargo/`.polyorch-version` consistency.
3. Publish Linux x64 archive + `.sha256` (integrity only) only after release gates pass.
4. Record the exact cutover date and start the 90-day old-line maintenance window;
   archive/freeze old-line docs and tests after the window, preserving history and
   notices. Until then old-line fixes are maintenance-only and new features land on
   `next`.

## Release checklist pointers

- `CONTRIBUTING.md` — contributor bootstrap, DCO sign-off, gates.
- `docs/derived/onboarding.md` — fresh CI setup-pixi, Dev Container, package-manager matrix.
- `docs/governance/release-credentials-drill.md` — solo-maintainer credential policy (D71 waiver).
- `docs/governance/agentskit-status.json` — AgentsKit MIT confirmed 2026-12-22 (public
  distribution/archiving allowed; pack/template copies remain a separate ruling).
