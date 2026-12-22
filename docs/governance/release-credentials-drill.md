# Release Credential Backup Policy

Owner: PolyOrch maintainer. This record contains no secret values.

**User ruling (2026-12-22, D71):** the second-custodian and access-recovery drill
requirements are waived for the solo-maintainer release model. The release credential
backup policy is a single-owner operational responsibility recorded outside the
repository; no second custodian or external recovery drill is required before release.

The machine-readable status lives in `./release-credentials.json` and is checked by
`scripts/ci/check-release-credentials.py --release-gate` in the release workflow. The
gate only checks that the owner/primary/backup-policy record exists and contains no secret
values; it does not require a second custodian or drill.

Current status: **solo-maintainer waiver recorded** — AgentsKit public license is MIT
(user adjudication 2026-12-22) and no release-credential drill blocker remains.
