# Release Credential Backup and Second-Custodian Drill

Owner: PolyOrch maintainer. This record contains no secret values.

The machine-readable status lives in `./release-credentials.json` and is enforced by
`scripts/ci/check-release-credentials.py --release-gate` in the release workflow.

Before the first public release (T1B-1/T1B-4):

1. Record the protected GitHub `release` environment and release credential owner.
2. Record the encrypted backup/second-custodian access method outside the repository.
3. Name a second custodian (TBD until assigned by the owner).
4. Perform and record a recovery drill: second custodian restores access, confirms the
   protected environment gate, and hands off a non-publishing dry-run; print no secret
   values and store no credential material in the repository.
5. Set `recoveryDrill.status` to `verified` with a date and record reference.

Current status: **pending** — external credentials and a second custodian are operational
items that cannot be completed from a local repository alone; the release gate fails
closed until this record is verified. AgentsKit public-distribution license confirmation
remains a separate release blocker recorded in `./agentskit-status.json`.
