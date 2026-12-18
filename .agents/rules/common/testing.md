# Testing Requirements

## Test surfaces

PolyOrch tests are `cmake -P` case scripts under `tests/cases/`, driven by `tests/run.sh` and
registered through `scripts/ctest.sh`. Examples may have their own test suites.

| Level | Command | Notes |
|---|---|---|
| Offline suite | `bash tests/run.sh` | Case capability gates use `# requires: <cap>`; contract skips are explicit |
| CTest | `bash scripts/ctest.sh` | Offline registration by default; `POLYORCH_TEST_E2E=ON` adds e2e cases |
| Full gate | `bash scripts/gate.sh` | C1-C6 conventions + offline/e2e/matrix/ctest suites (see `scripts/gate.sh`) |
| Governance gates | `bash scripts/check.sh --strict` | Tri-state registry; required skips are failures |

## TDD workflow

1. Write the failing case/assert first (RED).
2. Run the narrowest case and confirm it fails for the intended reason.
3. Implement the minimal change (GREEN).
4. Run the affected case and then the full suite.
5. Refactor, then verify the gate chain stays green.

## Metric integrity and zero-count assertions

Any metric an agent reports (pass totals, warning counts, timing) is re-computed from the
orchestrator's own output before it moves a gate. Make the definition of the metric part of the
claim.

Before reporting any "0 warnings / 0 errors / 0 matches" result, prove the target path was actually
exercised with a positive control (`grep -c '<marker>' > 0` or a seeded defect that must be caught)
in the same transcript. A bare zero count is not verification.

## Troubleshooting

1. Use the `test-driven-development` / `debugging-and-error-recovery` skills.
2. Check test isolation and fixture setup before changing the implementation.
3. Fix the cause, not the test, unless the test's expectation is wrong.
