# Reuse-First: Supplier Responsibilities (PolyOrch projection)

> Projection of the reuse-first charter (workspace root: `docs/governance/reuse-first-charter.md`
> in the parent workspace; ledger: parent C60). Self-contained: readable in a standalone
> PolyOrch clone. The old CMake helper face inventory is retained on the old line; branch
> `next` replaces it with the Rust workspace contracts in `docs/modules/` and DESIGN.

## The platform is the paved road

PolyOrch is this workspace's internal platform, and the face families are its paved road:
the right way must also be the easiest way. Consumers adjudicate "where does this live"
before writing a capability twice; when a face exists here, consumer-side hand-written
equivalents are out of bounds. This document states what that obligates on the supplier
side.

## Face inventory (pointer, not copy)

- Authoritative next-line module/contract inventory:
  [`docs/modules/00-overview.md`](../modules/00-overview.md) and
  [`docs/plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md).
- Planned face families on the next line: built-in adapters (CMake/Cargo/process), environment
  providers (Pixi/system), copy/link host operations, QuickJS host API, and the four
  orthogonal extension faces (D57/D64); target CLI/query/events/diagnostics surface is in
  [`docs/modules/05-surface-inventory.md`](../modules/05-surface-inventory.md).
- The old-line `cmake/PolyOrch*.cmake` helper faces and their one-line grep inventory were
  retired with the old CMake product line on branch `next` (maintenance-only on the old
  line until the ruled window); see git history instead of this projection.

## Intake: when a consumer need arrives

1. Check the current module/contract inventory. If a face covers it, point the consumer at
   it; done.
2. Close but not covering: extend the existing face (parameters over new functions) with
   its contract tests.
3. Genuinely new: propose a new face in the same family with declared contracts,
   capability card, diagnostics, and tests in `tests/{contract,fixtures,negative,golden}`.
4. Record the decision (PLAN or D-entry): faces are decisions, not conveniences.

## Adding a face -- the standing contract

- One writer per managed region; no hand-edited generated layer (C7); edit the true source
  and re-sync.
- User-owned configuration remains first-class; generated artifacts never overwrite it.
- Every face ships tests and a planted-violation negative proof before its gate counts it.

## Guardrails (the supplier side of wrong-abstraction economics)

- Do not generalize a face for a single consumer's convenience -- that is the
  wrong-abstraction bug in supplier clothing. Second consumer, or second demonstrated need,
  then generalize. Rule of Three applies on this side too.
- Faces stay declarative at the call site; complexity stays behind the face contract.
- Knowledge duplication != implementation unification: two consumers' similar-looking needs
  may be different domains; when in doubt, keep two faces and document why.
