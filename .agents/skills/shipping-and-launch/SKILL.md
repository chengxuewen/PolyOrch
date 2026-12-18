---
name: shipping-and-launch
description: "Release and launch checklist for this engine: full ci green (gate count lives in scripts/check.sh --list), version/tag policy, changelog decision, rollback, and docs. Packaging is out of scope. Use before a release, a publish band, or any 'ship it' request."
type: process
notes: "release and launch checklist"
---

# Shipping & Launch (this workspace)

## Overview

- The release gate is `bash scripts/check.sh --strict` (governance, all required legs; the live
  count is `bash scripts/check.sh --list`) plus `bash scripts/gate.sh` (C1-C6 conventions and the
  product suites). Packaging/install is not defined for this repository; do not invent a
  `pack-check`, tarball step, or publish pipeline.
- PolyOrch's version lives in `CMakeLists.txt` (`project(PolyOrch VERSION ...)`, currently
  `0.9.2`); **version files are user-managed** -- never bump them without an explicit instruction.
- There is **no `CHANGELOG` yet**; creating one is a decision, not an automatic step.
- Docs to keep in sync: `docs/architecture.md`, `AGENTS.md`, `CONSTRAINTS.md`, and module docs
  under `docs/modules/` when behavior changes.

## When to Use

- Before tagging/releasing, or when the user says "ship it / release / publish".
- After a workspace layout, version, or release-impacting docs change.
- When deciding whether a change is release-worthy.

## Process (steps + checkpoints + exit)

1. **Full gate**: `bash scripts/check.sh --strict` and `bash scripts/gate.sh` must be green
   (record any environment-conditioned skips/failures honestly, never as PASS).
2. **Packaging**: none defined. If the user asks for packaging, decide it explicitly; do not
   invent a tarball or publish step.
3. **Version**: read `CMakeLists.txt`; propose the bump (semver) and **ask** -- do not edit
   version files unilaterally. Update sentinel/version tests in the same change when instructed.
4. **Changelog**: if none exists, propose creating one (a decision); otherwise update it from the
   commits since the last tag.
5. **Docs**: update `docs/architecture.md` / `AGENTS.md` / `CONSTRAINTS.md` (the latter via sync)
   and module docs where the release changed behavior.
6. **Tag**: annotated tag on the release commit; the tag message summarizes the change set.
7. **Rollback plan**: state the previous tag and the revert path before announcing.
8. **Exit**: gates green, version/tag set, docs synced, rollback named -- with the evidence quoted.

## Rationalizations (anti-excuse)

| Excuse | Rebuttal |
|--------|----------|
| "CI was green yesterday" | Green is per-commit; run it on the release commit. |
| "bump the version, it's obvious" | Version is user-managed; propose, don't decide. |
| "skip the changelog" | Users need to know what changed; a missing changelog is a debt. |
| "rollback is unlikely" | The plan costs one sentence; not having it costs an outage. |
| "we need a tarball gate for release" | Packaging is not defined here; decide it separately instead of inventing it. |

## Red Flags

- Release with a red `scripts/check.sh --strict` or `scripts/gate.sh`.
- A version bump without the user's instruction.
- A tag on a commit that is not the tested one.
- Docs describing behavior that the release no longer has.
- No rollback tag named.

## Verification (evidence)

- `bash scripts/check.sh --strict` and `bash scripts/gate.sh` tails (record skips truthfully; live
  leg count via `bash scripts/check.sh --list`).
- The tag object (`git tag -n`) and the commit it points to.
- The docs diff for the release.
- The named previous tag for rollback.

## References

- `CMakeLists.txt` -- single version source (`project(PolyOrch VERSION ...)`).
- `CONSTRAINTS.md` + `scripts/check.sh --list` -- gate census.
- `.agents/rules/common/constraints.md` -- why a red gate is not bypassed.
