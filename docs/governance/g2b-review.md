# G2b Gate Review Record

Date: 2026-12-22
Range: `d12707b..272ea76` on branch `next` (Phase 2b T2B-1..7/T2B-9, LR7
deferrals T2B-8/T2B-10, and local Phase 2c T2C-1 foundation/T2C-4 scope).

## Round 1 (fresh-context read-only review)

Round 1 found three Blocking findings:

1. Colcon emitted `--log-base` after the `build`/`test` subcommand, which real
   `colcon` rejects; the top-level option must precede the verb.
2. SwiftPM locked/frozen `run` appended `--force-resolved-versions --skip-update`
   after the positional executable, forwarding them to the program instead of
   SwiftPM.
3. Python locked/frozen build/pack did not pass uv lock flags (`--locked`/`--frozen`)
   and frozen `uv run` could still sync into the project environment; frozen test
   needed `--no-sync` and both modes needed offline/no-install lock enforcement.

Non-blocking findings recorded: Node/Gradle lock fixtures and structural lock
identity coverage; PLAN/outline annotations for LR7 deferrals and missing
secret-scan evidence; missing gate evidence at review time; platform probe gaps
(non-Linux default libc, cross-architecture ELF machine check, derived ELF
raise-not-lower negative test, library-only inspect_binary scope); misleading
dotnet `.sln` implication.

## Remediation in `272ea76`

- Colcon now emits `--log-base <path>` before `build`/`test`; contract test asserts
  argument positions (`language_adapters.rs`).
- SwiftPM now inserts resolver flags before target/executable positionals; contract
  test asserts flags precede the `run` target and target is last.
- Python build/pack use `--locked --offline` (locked) or `--frozen --offline`
  (frozen); test uses `--locked`/`--frozen` + `--offline --no-sync`; adapter tests
  cover both modes and docs match.
- Node fixture uses authentic pnpm v9 importers (`.`, `packages/core`) and validator
  rejects mismatched workspace importer sets (structurally valid wrong-workspace
  lock negative test). Gradle fixture uses authentic `empty=...` lock lines;
  validator accepts locked coordinate or `empty=` lines; CLI frozen test mutates to
  valid-different lock content and asserts `POLYORCH_LOCK_INPUT_DIGEST_MISMATCH`.
- Host probe keeps non-Linux libc unknown (`Option<LibcFamily>`), prerequisite checks
  fail unknown libc, ELF inspection validates e_machine against host architecture,
  and a derived `GLIBC_2.99` test proves raise-not-lower behavior. Docs keep
  T2C-1 pending/deferred and describe the local foundation scope accurately.
- Dotnet docs now state `.csproj` MSBuild project manifests only (no `.sln`
  implication). PLAN T2B-8/T2B-10 checkboxes are annotated with explicit LR7
  deferral rulings and reference `docs/governance/lr7-deferrals.md`; outline links
  the record.

## Round 2 (fresh-context re-review of `d12707b..272ea76`)

Round 2 verified all three Blocking findings resolved and confirmed no new Blocking
findings. Verified commands included fmt/clippy, full workspace tests (42 test
binaries), `check.sh --strict` (38 legs), schema/golden/diagnostics/doc gates,
and targeted adapter/CLI tests. Remaining non-blocking note: `pnpm_importers`
handles the fixture/root lock form with 2-space importers and does not yet model
nested manifest fallback to a workspace-root lock; recorded as a follow-up.

Review mode: read-only fresh-context subagent with targeted command verification.
No native language toolchains were installed on the host, so command mappings were
verified by code inspection, primary CLI docs/source, and contract tests using the
fake-tool boundary; this limitation is recorded in gate evidence.
