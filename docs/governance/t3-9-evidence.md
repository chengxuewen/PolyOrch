# T3-9 Performance Regression Threshold Evidence (2026-12-23)

Scope: T3-9 only, under the user-adjudicated ruling A (one adjudication, walked
one-by-one): same-context benchmark median regression gate at 1.5x, with context
mismatch reported as advisory only. No daemon/cache/remote decision is triggered, no
T3-1..8 candidate code landed, and G3 remains pending overall.

Ruling A (2026-12-23):

- Compare a candidate 5-repeat benchmark record against the committed baseline record
  for each scenario/mode (`targets-100`, `targets-1000`, `targets-10000`; cold/warm).
- Matching context means equal `context.hardware`, `context.os`, `context.runner`,
  `context.toolchain`, and record `scenario`/`mode`; `commit` and `polyorchVersion` are
  informational and do not block comparison.
- Matching context fails when candidate `statistics.medianMs` (graph+plan) is strictly
  greater than `1.5 * baseline.medianMs`, or candidate
  `statistics.medianPeakMemoryBytes` is strictly greater than
  `1.5 * baseline.medianPeakMemoryBytes`.
- Context mismatch prints the measured delta as an advisory `REPORT` line and exits 0.
- Baseline and candidate records must validate against `tools/bench/protocol.schema.json`,
  be non-placeholder, and have `repeats >= 5`; missing/invalid records fail.
- Re-baseline when runner/hardware, OS/image, toolchain, harness measurement code, or
  synthetic scenario changes; the recorded `commit` does not by itself require a refresh.

Deliverables:

- `tools/bench/harness.py`: `REGRESSION_RATIO = 1.5`, `compare_baseline()`,
  `--compare-baseline DIR --candidate DIR`, updated baseline README generation, and
  self-test mutations for >1.5x time regression, >1.5x memory regression, context
  mismatch remaining advisory, and missing candidate failure.
- `scripts/ci/lanes/perf.manifest`: after writing/verifying `target/bench-baseline`, runs
  `--compare-baseline benchmarks/baseline --candidate target/bench-baseline`; local/CI
  contexts that differ from the committed baseline report advisory by design.
- `docs/plans/next-gen-orchestrator/BENCHMARK.md`, `benchmarks/baseline/README.md`,
  `scripts/ci/README.md`: documented policy, context fields, invalidation, and usage.
- `benchmarks/baseline/` refreshed at commit `7db1452` from source `0a1a257` with
  `harness.py --write-baseline ... --repeats 5` (`verify-baseline` valid).
- `docs/derived/outline.md`, `docs/plans/next-gen-orchestrator/PLAN.md`, status, and
  decision D85 updated.

Verification commands:

- `python3 tools/bench/harness.py --self-test` -> planted threshold/context/missing red,
  matching candidate green.
- `python3 tools/bench/harness.py --verify-baseline benchmarks/baseline` -> valid.
- `python3 tools/bench/harness.py --compare-baseline benchmarks/baseline --candidate
  benchmarks/baseline` -> all six matching-context records `[ok]`.
- `python3 scripts/ci/validate-workspace-fixtures.py --self-test && python3
  scripts/ci/validate-workspace-fixtures.py` -> pass.
- `bash scripts/check.sh --strict` -> 38 legs pass.
- `bash scripts/ci/run-lane.sh perf` -> pass (candidate written and compared; context
  mismatch advisory where local/CI context differs).

Not claimed: no numeric per-run absolute SLO beyond the 1.5x same-context regression gate;
no daemon/cache/remote execution; no dedicated CI runner baseline; T3-1..8 remain pending
measured trigger + ruling; no silent telemetry, push, public release, or remote CI claim.
