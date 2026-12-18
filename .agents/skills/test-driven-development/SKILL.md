---
name: test-driven-development
description: "Red-green-refactor for this engine: write the failing test first, make it pass minimally, then refactor, using the CMake case suites (cmake -P tests/cases/) and scripts/check.sh. Use when implementing a behavior, fixing a bug with a reproduction, or when a change needs a regression guard."
type: process
notes: "write the test first"
---

# Test-Driven Development (this workspace)

## Overview

- The loop is **red -> green -> refactor**: a failing test first, the smallest change that passes,
  then cleanup with the test still green.
- PolyOrch tests are `cmake -P` cases under `tests/cases/`, driven by `tests/run.sh` and
  registered for CTest via `scripts/ctest.sh`. The governance gate is
  `bash scripts/check.sh --strict`; the product gate is `bash scripts/gate.sh`.
- Boundary: this skill is the **loop**; Rust-specific test patterns live in the `rust-testing`
  skill and `.agents/rules/rust/testing.md`. There is no skeleton-generation tool in this repo.

## When to Use

- Implementing a new behavior (start with the test).
- Fixing a bug (write the failing reproduction first).
- Any change that needs a guard against regression.

## Process (steps + checkpoints + exit)

1. **Write the failing test** for the next behavior as a case under `tests/cases/` (or extend an
   existing case). Follow the driver conventions: `# requires: <capability>` for environment
   skips, explicit pass/fail markers, and no hidden skips.
2. **Run it and see red**: `cmake -P tests/cases/<case>.cmake` -- the failure must be the intended
   one.
3. **Make it pass minimally** -- no speculative abstraction.
4. **Run green**: rerun the same case, then `bash tests/run.sh` (or `bash scripts/ctest.sh`).
5. **Refactor** with the test still green; rerun after each step.
6. **Gate**: from the repo root run `bash scripts/check.sh --strict` (and
   `bash scripts/gate.sh` when the product surface changed).
7. **Exit**: the test fails without the change, passes with it, and the gate is green -- with
   both outputs quoted.

## Rationalizations (anti-excuse)

| Excuse | Rebuttal |
|--------|----------|
| "write the test after" | Then it proves what you wrote, not what you needed. |
| "I'll assert later" | A test without an assertion is a smoke test at best. |
| "the test is flaky, delete it" | Flakiness is a bug; seed/pin it, don't delete the guard. |
| "refactor first, tests after" | Refactor without a guard is unverifiable change. |
| "the failing test is too slow to run" | Run the narrowest case (`cmake -P tests/cases/<case>.cmake`); don't skip the red step. |

## Red Flags

- Implementation merged before any test.
- A test that passes without the change (proves nothing).
- A `# requires:` skip or silent skip used to get green.
- Expected output updated without reading the diff.
- Refactor with no test behind it.

## Verification (evidence)

- The red run (before) and the green run (after), both quoted.
- The case name + the behavior it pins.
- `bash scripts/check.sh --strict` green (plus affected `bash tests/run.sh` / `bash scripts/ctest.sh`).

## References

- `.agents/rules/common/testing.md`, `.agents/rules/rust/testing.md`.
- `rust-testing` -- Rust-specific test patterns.
- `debugging-and-error-recovery` -- when the failure needs localization first.
