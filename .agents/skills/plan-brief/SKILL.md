---
name: plan-brief
description: "Compress one plan document into a browsable brief: status card, condensed ruling ledger, ASCII task graph, acceptance progress, and open items kept verbatim. Use when a plan is too long to re-read and the user asks for its outline, task graph, deliverables, or a plain-language summary."
---

# Plan Brief

A plan brief is a one-page, plain-language view of one plan document. It preserves the plan's
facts and open items; it does not audit the plan (use `doc-audit`) or scan the repo (`repo-audit`).

## Contents

1. **Status card**: plan path, date, phase, current status, and the one next action.
2. **Ruling ledger**: compact table of adjudicated decisions (id, decision, one-line note).
3. **Task graph**: an ASCII DAG of phases/tasks and dependencies; show parallel lanes.
4. **Acceptance progress**: each acceptance item with tick/empty state and evidence pointer.
5. **Open items verbatim**: keep every unresolved item, deferral, and trigger; never drop or summarize
   away an open condition.
6. **Deliverables**: caller-named deliverables become labeled blocks; do not omit files/paths.

## Style

- Lead with the status; use short sentences and plain words.
- Replace unexplained jargon with an everyday explanation the first time it appears.
- Do not invent progress: every status line points to a file, command, or plan line.
- Keep the brief shorter than the plan; point back to the full plan for detail.
