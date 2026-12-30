---
name: documentation-and-adrs
description: "Record architecture decisions and keep docs consistent in this repo: D-series entries in .agents/memorys/decisions.md, architecture doc updates, and the sync/gate loop. Use when a non-trivial design decision is made, an architecture doc needs updating, or docs drift from reality."
type: tooling
notes: "docs and ADR discipline"
---

# Documentation & ADRs (this workspace)

## Overview

- This repo records decisions as **D-series entries in `.agents/memorys/decisions.md`** (English,
  C4) -- there is **no separate `docs/adr/` tree** and there should not be one (one source of
  truth).
- Architecture narrative lives in `docs/architecture.md`; gate census in `CONSTRAINTS.md`.
  `AGENTS.md` is the generated hub (memory digest + skill directory).
- Edits to generated memory layers go through `python3 scripts/agents/agents-cli.py sync`
  (the hub regenerates); `python3 scripts/agents/agents-cli.py check` (and the `gate-agents` leg
  of `scripts/check.sh`) asserts consistency.

## When to Use

- A non-trivial design decision is made (architecture, contract, tooling, process).
- `docs/architecture.md` no longer matches the code.
- A decision is superseded and the old entry is now misleading.

## Process (steps + checkpoints + exit)

1. **Decide if it is a real decision** (affects future behavior / is hard to reverse). If yes,
   continue; if it is a trivial choice, don't record it.
2. **Query and write the D-entry** in `.agents/memorys/decisions.md` (search read-only memory MCP or canonical `.agents/memorys/**/*.md` first to dedupe; D entries are append-only with supersedes/amends notes; run secret precheck; never store secrets; after canonical edits run `agents sync` then `memory-index`):
   ```
   ## D<N>: <title> (YYYY-MM-DD)

   Context: why this came up.
   Decision: what was chosen.
   Consequences / Status: what it implies, and any deferred items.
   ```
   (Numbering is contiguous; the next N is the last + 1.)
   If the history is large, the archive helper manages verbatim chunks:
   `python3 scripts/decisions_archive.py --write-index`.
3. **Update the architecture doc** (`docs/architecture.md`) if the decision changes the described
   system.
4. **Checkpoint**: the decision is findable by grepping `decisions.md`; `docs/architecture.md`
   no longer contradicts it.
5. **Regenerate + gate**: `python3 scripts/agents/agents-cli.py sync`, then
   `bash scripts/check.sh gate-agents context-budget memory-digest` (or the full
   `bash scripts/check.sh --strict`).
6. **Exit**: the D-entry exists, the doc is consistent, and the gate is green -- with evidence.

## Reference anchor drift (append-only)

`path:NN` anchors inside a D entry's **Reference** field are snapshots taken at adjudication time.
Local reference snapshots under `.refinfo/` are git-ignored, read-only corpus (never edited or
`git add`-ed); tracked profiles live under `docs/reference/`. When a re-check shows the cited text
moved, append a dated note to the SAME Reference line
(`anchor re-check YYYY-MM-DD: ... at reference pin <sha>`). NEVER rewrite the original anchor:
the field is append-only, and a rewrite launders a stale citation into fresh truth while silently
breaking every reader who verified against the record.

## Rationalizations (anti-excuse)

| Excuse | Rebuttal |
|--------|----------|
| "I'll remember why" | Session memory ends; the D-entry is the durable record. |
| "create a new docs/adr/ folder" | That forks the decision source; use `decisions.md`. |
| "skip the architecture doc" | A code change without a doc update is a contradiction in waiting. |
| "one big entry covers it" | Atomic entries are retrievable and supersedable. |

## Red Flags

- A non-trivial decision with no D-entry.
- A parallel ADR tree created next to `decisions.md`.
- `docs/architecture.md` describing behavior the code no longer has.
- A superseded decision left without a status note.

## Verification (evidence)

- `grep "^## D<N>" .agents/memorys/decisions.md` returns the new entry.
- The `docs/architecture.md` diff reflects the change.
- `bash scripts/check.sh gate-agents` green (hub regenerated).

## References

- `.agents/memorys/decisions.md` -- the decision log.
- `docs/architecture.md`, `CONSTRAINTS.md`, `scripts/check.sh --list`.
- `doc-audit` -- consistency audit across docs.
