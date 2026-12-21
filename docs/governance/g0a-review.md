# G0a Gate Review Record

Date: 2026-12-21
Range: `1e70ce9..8720b1d` on branch `next` (T0A-1..T0A-8).

## Round 1 — five-role expert panel

Roles: correctness, evidence/devil's advocate, security/supply-chain, test/operations,
contract/scope. All five returned findings; Blocking findings were:

- nightly 300 s QuickJS fuzz lane/artifacts not actually wired; sanitizer failed open on
  missing/empty corpus or seed; UBSan recover mode hid UB;
- sanitizer compiler version not enforced from pins; non-container runner OS/toolchain
  pins missing; clean-container smoke used host rootfs bind;
- T0A-5 review record carried stale AgentsKit escalation; §12.1a ledger claimed done
  before gate close;
- task binding selectors missing (env/exec/deps), query schema lacked per-command data
  shapes, platform/platform-set mutual exclusion and lock platform keys unconstrained;
- docs still carried phase conflicts (Xrepo/channel/TUI/IDE) and the doc checker skipped
  next-gen plan contradictions; AgentsKit boundary validator was not wired into gates
  and did not fail closed on missing submodule/HEAD mismatch; fresh CI checkout lacked
  submodule fetch/config caveat.

## Remediation

All Blocking and Optional/Nit findings were fixed in commits after the round-1 snapshot:
nightly lane/artifact wiring and fail-closed corpus/seed/report; sanitizer allowlist +
flags from pins + `-fno-sanitize-recover=all` + planted-UB self-test; non-container pin
records + stricter workflow validator; clean-container smoke rewritten around the pinned
`debian:bullseye-slim@sha256:e5b6...` rootfs with pinned Debian snapshot compiler and
clean-rootfs/rustup/toolchain assertions; T0A-5 review record aligned with the user's
2026-12-21 AgentsKit ruling; task binding fields, per-command query schema, schema
constraints/negative fixtures; docs phase reconciliation and next-gen doc contradiction
scanning; boundary leg wired into check.sh/fast lane with fail-closed submodule/HEAD
checks and exact pre-existing overlap allowlist; bootstrap/clang export and extra
self-tests; stricter validators for quarantine/gate evidence/CI workflows.

## Round 2 — fresh-context re-review

A fresh-context reviewer re-checked all prior blocking items against `b776821`. One
remaining Blocking finding was reported: the fuzz harness accepted a zero-byte CVE seed
and counted zero-byte corpus files as loaded. Fixed in `e8cbbb9`/`8720b1d` (fail closed
on empty seed/corpus files) and covered by `scripts/ci/test-quickjs.sh`
(`test-quickjs: empty seed/corpus rejected`). All other prior blocking items were
verified resolved. No open Blocking finding remains at `8720b1d`.

## Known open items at G0a close (not Blocking for G0a acceptance)

- AgentsKit public-distribution license is not confirmed; public release/archiving and
  pack/template copies remain blocked (`check-agentskit-boundary.py --release-gate`
  fails as designed; T1B-1 release gate).
- The AgentsKit pin `8002e14` is local-only under the user-approved carry policy (no
  push), so a fresh remote CI clone cannot fetch it; local lane evidence is recorded and
  no CI-green claim is made until the pin is pushed or CI obtains it.
- Full clean-container package-manager matrix, old-glibc pinned image job, benchmark
  baseline, and attestation workflow UX remain later-gate tasks (T1B-1..T1B-4/T2A2-5).
