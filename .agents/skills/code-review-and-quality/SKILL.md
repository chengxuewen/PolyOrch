---
name: code-review-and-quality
description: "Code review and quality for this engine: five-axis review, severity labels (Nit/Optional/FYI/Blocking), ~100-line change discipline, adversarial second pass, and C9 commit hygiene. Use when reviewing a diff or PR, before commit, or after a large or risky change."
type: process
notes: "review checklist and quality bar"
---

# Code Review & Quality (this workspace)

## Overview

- The **objective** half of review is already automated: the governance gate
  `bash scripts/check.sh --strict` (tri-state legs in `CONSTRAINTS.md`), the product gate
  `bash scripts/gate.sh` (C1-C6 + suites), and the CMake case suites (`bash tests/run.sh`,
  `bash scripts/ctest.sh`). Do not hand-review what a gate already proves.
- This skill covers the **subjective** half gates cannot: correctness under inputs they do not
  exercise, readability, maintainability, boundary contracts, and commit hygiene.
- The repo's commit discipline is **C9** (conventions): `type(scope): lowercase imperative`,
  subject <= 72 chars, no trailing period, body lines bullets/continuations <= 72 chars.

## When to Use

- Reviewing a diff, PR, or your own staged change before commit.
- After a large or risky change (public CMake helper API, embedded host contract, generator,
  gate, MCP launcher, or shell behavior).
- When a gate is red and you need to decide *how* to fix, not just *that* it is red.
- A second opinion ("复审") on the highest-risk hunk. <!-- c1:allow:trigger -->

## Process (steps + checkpoints + exit)

1. **See the actual diff and its size**: `git diff` / `git diff --cached`. If one change is well
   over ~100 lines, ask to split it (atomic commits, C9). Checkpoint: you know the file:line
   surface.
2. **Run the gates first**: `bash scripts/check.sh --strict`; run the affected
   `cmake -P tests/cases/<case>.cmake` or `bash tests/run.sh` when product code changed; run
   `bash scripts/gate.sh` when the change touches the product surface. A red gate is not a review
   finding -- it is a blocker to fix before review.
3. **Five axes**, each finding tagged **Blocking / Optional / Nit / FYI** and anchored to
   `file:line`:
   - Correctness -- boundary inputs, error paths, CMake cache/configure edge cases, shell exit
     codes.
   - Readability -- naming, structure, dead code.
   - Maintainability -- duplication, coupling, generated-layer boundaries, shortcut debt.
   - Performance -- only with measurement; no speculative optimization.
   - Security -- untrusted input, secrets, shell quoting, dependency risk.
4. **Adversarial second pass** on the riskiest hunk: re-read with fresh context (public CMake API,
   embedded host interaction, generator output, shell behavior). Ask "what input breaks this?".
5. **Commit hygiene (C9)**: `type(scope): lowercase imperative`, <= 72 chars, no trailing period,
   body lines bullets/continuations <= 72 chars, one logical change per commit.
6. **Exit condition**: every Blocking finding resolved or explicitly deferred with a reason; gates
   green; the findings list (file:line + severity + resolution) recorded as evidence.

## Rationalizations (anti-excuse)

| Excuse | Rebuttal |
|--------|----------|
| "tests pass, so it's fine" | Tests prove the covered cases, not the uncovered ones; review the gap. |
| "it's a small change" | Small changes hide big risk (one flipped condition, one bad CMake scope). |
| "I'll fix the nit next PR" | If it is really a nit, label it Nit; if it matters, fix it now. |
| "the reviewer will catch it" | Review is not a substitute for the author running the gates. |
| "re-run review on everything" | Do not re-review what gates prove; spend effort where they cannot. |

## Red Flags

- Findings without `file:line` + severity (vague "looks off").
- Re-litigating what tests or gates already cover.
- Nit-bombing a diff with no severity distinction.
- Approving without running the gates.
- A diff far larger than ~100 lines treated as one reviewable change.
- A commit that violates C9 commit shape.

## Verification (evidence)

- The diff size and file:line list of findings with severity + resolution.
- The gate output (paste the green tail).
- For a risky hunk: the adversarial second-pass note (what input was considered, what broke).

## References (read on demand)

- `.agents/memorys/conventions.md` -- C9 commit shape and the other C rules.
- `.agents/skills/security-hardening/SKILL.md` -- deep security review (this skill = breadth).
- `.agents/skills/code-simplification/SKILL.md` -- Chesterton's Fence and simplification.
- `CONSTRAINTS.md` / `scripts/check.sh --list` -- gate census.
