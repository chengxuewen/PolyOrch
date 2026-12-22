# Attestation Verification Notes (T2A2-5)

Checked 2026-12-22 from primary sources:

- GitHub Artifact Attestations:
  https://docs.github.com/en/actions/concepts/security/artifact-attestations
- GitHub Immutable Releases:
  https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases
- GitHub CLI `gh attestation verify` options (`--bundle`, `--custom-trusted-root`,
  `--repo`, `--signer-workflow`, `--format json`):
  https://cli.github.com/manual/gh_attestation_verify
- Pinned action `actions/attest-build-provenance@4d101475d8b20a2381f78447822ac1eab6504dd8`
  (v4.2.2): https://github.com/actions/attest-build-provenance/releases/tag/v4.2.2
- SLSA provenance v1: https://slsa.dev/spec/v1.0/provenance
- Docker buildx attestations:
  https://docs.docker.com/build/attestations/

Implementation boundaries:

- Release workflow `.github/workflows/release.yml` is tag-triggered, runs in the
  protected `release` environment, uses top-level `contents: read`, and scopes
  `contents: write`, `attestations: write`, and `id-token: write` to the release job.
  It attests the release archive with pinned `actions/attest-build-provenance`.
- `scripts/ci/verify-attestation.py` is a fail-closed offline-bundle adapter: local
  structural/digest/identity/trusted-root checks + delegated Sigstore verification via
  `gh attestation verify --bundle ... --custom-trusted-root ... --repo ... --signer-workflow`.
  Missing `gh` fails with `POLYORCH_ATTESTATION_VERIFIER_MISSING`; no custom crypto
  verifier is claimed. `tools/polyorch --verify-attestation/--print-attestation` exposes
  the same behavior optionally without making `gh` a core execution dependency.
- `scripts/ci/check-docker-buildx.py` enforces digest-pinned images plus buildx
  provenance/SBOM attestation flags and recorded digest for future Docker image builds.
- No public release, remote CI run, or remote attestation verification is claimed by
  this local gate; verification tests use a fake `gh` boundary to exercise rejections
  (tampered/missing/wrong repo/workflow) and offline bundle/trusted-root handling.
