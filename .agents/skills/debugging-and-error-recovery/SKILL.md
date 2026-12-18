---
name: debugging-and-error-recovery
description: "Systematic debugging and error recovery for this engine: reproduce, localize, narrow (bisect), minimal fix, add a regression guard, and safe rollback. Use when a test fails, behavior is wrong, a gate reddens, or an incident needs a root cause."
type: process
notes: "systematic debugging and recovery"
---

# Debugging & Error Recovery (this workspace)

## Overview

- This repo's failure surface is the CMake helper faces (`cmake/PolyOrch*.cmake`), the case
  suites (`tests/run.sh`, `scripts/ctest.sh`), the product gate `scripts/gate.sh`, and the
  governance gate `scripts/check.sh`.
- The discipline is **reproduce before you fix** (the same "verify before claim" rule used across
  this repo). A fix without a reproduction is a guess.
- This skill is the *workflow*; language/testing knowledge lives in `.agents/rules/common/testing.md`
  and `.agents/rules/rust/testing.md` when a Rust example is involved.

## When to Use

- A test, configure, gate leg, or helper script is red.
- Behavior is wrong but nothing crashes (silent bug).
- A generated layer or MCP launcher behaves inconsistently.
- An incident needs root cause and a guard against recurrence.

## Process (steps + checkpoints + exit)

1. **Reproduce deterministically**:
   - CMake case: `cmake -P tests/cases/<case>.cmake`; full offline suite: `bash tests/run.sh`;
     e2e: `POLYORCH_TEST_E2E=1 bash tests/run.sh`; CTest: `bash scripts/ctest.sh`.
   - Governance gate: `bash scripts/check.sh <leg>` (census: `bash scripts/check.sh --list`);
     full gate: `bash scripts/gate.sh`.
   - Rust example case (when applicable): inspect the affected `examples/<name>/Cargo.toml` and run
     its `tests/cases/t-rust-*.cmake` case.
   - Checkpoint: you can make it fail on demand (or prove nondeterminism with a rate).
2. **Localize the layer**: is it the CMake helper module, the test case/driver, a gate/helper
   script, generated host layers, or an MCP launcher? Read the failing gate's script or module
   (e.g. `scripts/check.sh`, `scripts/gate.sh`, `scripts/agents/*`, `cmake/PolyOrch*.cmake`).
3. **Narrow with bisection / minimal input**: shrink the repro (smallest configure/project tree,
   single case, one gate leg); for regressions, `git bisect` when the change window is known.
4. **Fix minimally**: change the smallest surface that removes the cause; do not refactor while
   debugging.
5. **Add a regression guard**: a failing-then-passing `cmake -P` case under `tests/cases/`, or a
   negative self-test for a gate/script.
6. **Verify the guard**: the new test must fail without the fix and pass with it. Then run the
   gates (`bash scripts/check.sh --strict`; affected `bash tests/run.sh`; `bash scripts/gate.sh`
   when the product surface changed).
7. **Recovery**: if the fix is risky, prefer a reversible/patch-level change or a documented
   rollback over a rushed rewrite.
8. **Exit condition**: reproducible -> fixed -> guard in place -> gates green, with the evidence
   (before/after output) quoted.

## Rationalizations (anti-excuse)

| Excuse | Rebuttal |
|--------|----------|
| "I'll just change this and see" | Without a reproduction you cannot tell whether it is fixed or moved. |
| "the test is flaky, ignore it" | Flakiness is a bug; capture the rate and root-cause it. |
| "add a skip to get green" | That is hiding the symptom, not fixing it; the gate must stay honest. |
| "it only fails on my machine" | Compare the case's `# requires:` capabilities and `POLYORCH_TEST_E2E`; document the environment. |
| "no time for a regression test" | Without a guard it will regress; the test is the fix's proof. |

## Red Flags

- A fix with no reproduction or no before/after evidence.
- Skipped required cases, `--no-verify`, or deleted assertions used to "go green".
- Refactoring during debugging.
- Guessing at a gate failure without opening that gate's script.
- Editing generated host layers directly instead of the `.agents/` source.

## Verification (evidence)

- The exact command that fails before and passes after (paste both).
- The regression test/case name + proof it fails without the fix.
- `bash scripts/check.sh --strict` green (and `bash scripts/gate.sh` when the product changed).

## References (read on demand)

- `.agents/rules/common/testing.md` -- test surfaces and metric integrity.
- `.agents/rules/rust/testing.md` -- Rust example test patterns.
- `CONSTRAINTS.md` + `scripts/check.sh --list` -- gate census.
- `.agents/memorys/pitfalls.md` -- check for a recorded PIT before re-inventing.
