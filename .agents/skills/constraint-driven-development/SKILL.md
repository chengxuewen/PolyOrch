---
name: constraint-driven-development
description: "Constraint-driven development for this engine: one quality-gate source of truth (CONSTRAINTS.md generated from scripts/check.sh --list), cost-based check placement, and anti-gaming rules that keep gates honest. Use when adding a check/gate, deciding where a check belongs, before a risky commit, or when tempted to bypass a gate."
type: process
notes: "turn constraints into executable checks"
---

# Constraint-Driven Development (this workspace)

## Overview

- **Single source of truth** = `CONSTRAINTS.md`. Its gate list is generated from
  `.agents/templates/CONSTRAINTS.md` + `scripts/check.sh --list` by `scripts/agents/hubs-links.py`
  (do not hand-edit the generated region; `agents-cli.py check` asserts it matches).
- `bash scripts/check.sh --strict` is the full local governance gate (`./polyorch.sh check --strict`
  is the front-door alias); `bash scripts/gate.sh` is the product gate (C1-C6 + suites).
- The pre-commit hook runs `python3 scripts/agents/agents-cli.py check --staged` (read-only on
  the staged index); run `sync` yourself after editing `.agents/` sources.
- The point of this skill is **anti-gaming**: prevent an agent (or human) from turning a red gate
  green by disabling the check instead of fixing the cause.

## When to Use

- Adding or changing a quality check / gate.
- Deciding *where* a check belongs (fast local vs slow CI).
- Before any risky commit, or when a gate is red.
- Anytime you feel the urge to bypass a gate "just this once".

## Process (steps + checkpoints + exit)

1. **Read the truth**: `CONSTRAINTS.md` (generated gate list) and `scripts/check.sh --list`.
   Checkpoint: you can name the current gates without inventing any.
2. **To add a check**:
   - put the implementation in `scripts/` (or `scripts/agents/`) and give it a negative self-test;
   - add the leg name to `LEGS` in `scripts/check.sh` and its dispatch in `run_leg`;
   - run `python3 scripts/agents/agents-cli.py sync` so `CONSTRAINTS.md` regenerates;
   - run `bash scripts/check.sh --strict`. Never hand-edit the generated region.
3. **Place by cost**: cheap/fast checks shift left (local, pre-commit); slow/expensive ones live
   in CI. Do not put a 5-minute job in the pre-commit hook. The legacy product suite stays in
   `scripts/gate.sh` (`legacy-gate` optional leg), not in the fast governance registry.
4. **Keep gates honest (anti-gaming)**: no `--no-verify`; no skipped required test to pass; never
   weaken an assertion or a gate to pass. Respect C0: a check is not trusted until it has been
   observed red on a planted violation.
5. **Fix the cause, not the gate.** A red gate is right until you prove otherwise with evidence.
6. **Exit condition**: `bash scripts/check.sh --strict` green, `CONSTRAINTS.md` in sync
   (`agents-cli.py check`), and the anti-gaming rules respected -- with the gate output quoted.

## Rationalizations (anti-excuse)

| Excuse | Rebuttal |
|--------|----------|
| "just this once, `--no-verify`" | The hook exists to prevent exactly this; it will bite the next person. |
| "temporarily skip the failing test" | Temporarily is permanent; fix it or track it explicitly, never silently. |
| "the lint is too strict, silence it" | Justify the invariant in a comment, or change the code; do not blanket-silence. |
| "weaken the assert to get green" | That is hiding the symptom the gate found. |
| "the gate is wrong" | Prove it with evidence, then fix the gate as a separate, reviewed change. |

## Red Flags

- `--no-verify`, weakened assertions, or skipped required cases used to pass a gate.
- A new check added but not wired into `scripts/check.sh` (so it never runs).
- `CONSTRAINTS.md` hand-edited (drift from `scripts/check.sh --list`); the gate will redden.
- A slow job stuffed into the pre-commit hook.

## Verification (evidence)

- `bash scripts/check.sh --strict` green output (the tail of the run).
- `python3 scripts/agents/agents-cli.py check` -> generated layers and gate census in sync.
- For a new gate: the `scripts/check.sh` leg + script diff, the negative self-test, and the
  regenerated `CONSTRAINTS.md`.

## References (read on demand)

- `CONSTRAINTS.md` -- anti-gaming rules + generated gate list.
- `.agents/templates/CONSTRAINTS.md` -- template + generated-region source.
- `scripts/check.sh` -- the single gate census (`--list`).
- `.agents/templates/` and `scripts/agents/hubs-links.py` -- generated-layer mechanics.
- `.agents/rules/common/testing.md` -- test surface and gate placement.
