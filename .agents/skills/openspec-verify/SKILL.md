---
name: openspec-verify
description: "Verify that a PolyOrch change proposal was implemented correctly. Use after implementation tasks are complete to ensure behavior, tests, and design requirements agree before archiving."
---

# OpenSpec Verify — PolyOrch

Verify an implemented change against its proposal/design/tasks and the repository's gates.

## Workflow

1. Re-read the proposal, design, and task list; list the claimed outcomes.
2. Run the project checks named by the change (`bash tests/run.sh`, `bash scripts/check.sh --strict`,
   and any affected `scripts/gate.sh` leg); capture the real output.
3. For each requirement, point to the code path/test or explicitly mark it unverified.
4. Check for scope drift, missing docs/memory updates, and weakened gates.
5. Report a verdict with `file:line`/command evidence; hand unresolved findings back to the task
   owner instead of archiving with open failures.
