# Security Policy

## Reporting a vulnerability

Report suspected vulnerabilities privately to the repository owner/maintainer (through
the hosting platform's private vulnerability reporting or the owner's published contact
channel; a dedicated security email is **TBD** and must not be invented). Do not open a
public issue that includes secret values, credentials, or exploit details before a fix
is available.

Include the affected command/version (`.polyorch-version`), minimal reproduction,
observed impact, and whether a release archive or plugin is involved. Never attach real
credentials; redact secret values.

## Supported versions

The v1 release line is Linux x64 + Pixi (`0.1.x`). Earlier old-line CMake content is
maintenance-only; security fixes for the replacement CLI follow the release process in
`.github/workflows/release.yml` and the QuickJS maintenance policy in
`docs/plans/next-gen-orchestrator/DESIGN.md` §8.

## Security model and known boundaries

- Orchestration scripts run in the embedded official QuickJS `2026-06-04` isolated
  runner with resource/fault limits. This is resource/fault isolation, **not** a hostile
  code OS sandbox; do not execute untrusted scripts expecting a kernel sandbox.
- Release `.sha256` checksums provide download **integrity only**, not publisher
  authentication. Signed/attested release verification is tracked for Phase 2a-2. The
  wrapper verifies SHA-256, rejects unsafe archive entries, uses a private cache, and
  re-verifies cached executables before execution; it does not claim publisher identity.
- `--frozen` prevents PolyOrch network/download/install/lock/environment writes and
  allows output/log/provenance writes; host execution is not claimed OS-hermetic.
- Manual artifact extraction validates archive entries; release/wrapper negative tests
  cover absolute paths, traversal, links, and devices.
- Secrets are supplied only through declared `secrets`/`pass_env`; logs/events/errors
  redact literal secret values, but encoded or binary artifacts are not guaranteed
  protected — rotate on suspected exposure.

## Security gates

Run `bash scripts/ci/run-lane.sh security` (QuickJS ASan/UBSan/fuzz, archive/fs/redaction)
and `bash scripts/ci/run-lane.sh system` (release wrapper/archive, bootstrap). Public
release additionally runs `scripts/ci/check-agentskit-boundary.py --release-gate` and
`scripts/ci/check-release-credentials.py --release-gate`; solo-maintainer credential
policy is recorded with the second-custodian/drill requirement waived (D71).
