---
name: mechanism-porting
description: "Execute a user-ruled adoption of an external mechanism: verify the source, extract the mechanism (not the product text), re-scope to this repo, land it under a gate, with a rollback. Use only after an explicit adoption ruling."
---

# mechanism-porting — Port the Mechanism, Not the Product

> Only runs on an explicit ruling; verify the source; extract the mechanism; re-scope; gate; rollback.

## Protocol

1. **Cite the ruling** (decision id or plan N-row). No ruling -> refuse to start.
2. **Verify the source** in the reference tree; record `file:line`.
3. **Extract the mechanism**: the reusable shape (a generator step, a gate, a rule), not the reference's
   product prose or numbers.
4. **Re-scope**: rewrite for this repo's surfaces; drop reference-specific hooks (identity, brand, product).
5. **Land** as a bounded batch; run the same gate chain as normal work.
6. **Rollback** anchor recorded; a planted negative proves the mechanism actually fires.

## Anti-patterns

- Bulk-copying reference files with the product text still in them.
- Porting without a ruling, then presenting it as done.

## Hand-off

- Found the candidate -> `repo-audit`.
- Whether to adopt -> `think-before-act`.