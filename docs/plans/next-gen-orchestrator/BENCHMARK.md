# Benchmark Protocol (T0B-4; Phase 1b baseline in T1B-3)

Machine-readable schema: `tools/bench/protocol.schema.json`; harness:
`tools/bench/harness.py` (`--self-test`, `--placeholder`, `--validate FILE`).
Scenarios are `targets-100`, `targets-1000`, and `targets-10000` (10^2/10^3/10^4 synthetic
targets); modes are `cold` (fresh process each repeat after removing transient
`.polyorch/` state) and `warm` (repeats after one warmup invocation with state intact);
each run records >=5 repeats (`repeats` and `measurements` minItems 5) with `graphMs`,
`planMs`, `peakMemoryBytes` (including child processes), derived `statistics`
(`medianMs`, `minMs`, `maxMs`, `medianPeakMemoryBytes`), and context (`commit`,
`polyorchVersion`, `hardware.cpuModel/logicalCpus/memoryBytes`,
`os.name/version/arch/kernel`, `runner.kind/label/image`,
`toolchain.rust/quickjs`).

Placeholder mode emits a schema-valid record with `placeholderRecord: true` and zeroed
measurements/timings (context marked placeholder); T1B-3 replaces it with the measured
100/1k/10k baseline artifact path/checksum and re-baseline invalidation rule
(runner/hardware, OS/image, toolchain, harness measurement code, or scenario changes;
the recorded `commit` identifies the measured source and does not require a refresh by
itself). Fixtures: `tests/fixtures/bench/valid.json` and `invalid/` (validated by
`scripts/ci/validate-workspace-fixtures.py`). The harness/placeholder must not perform
silent telemetry; all measurement is local/user-invoked or CI-run with retained
artifacts.

## T3-9 regression threshold policy (user ruling A, 2026-12-23)

- **Threshold:** on a matching context, fail when a candidate's 5-repeat `medianMs`
  (graph+plan) is strictly greater than `1.5 * baseline.medianMs`, or when
  `medianPeakMemoryBytes` is strictly greater than `1.5 *
  baseline.medianPeakMemoryBytes`. No other numeric SLO is set.
- **Context match:** compare `context.hardware`, `context.os`, `context.runner`,
  `context.toolchain`, and the record's `scenario`/`mode`. `commit` and
  `polyorchVersion` are informational and do not block comparison.
- **Context mismatch:** still print the measured delta as an advisory `REPORT` line but
  do not fail the check (`harness.py --compare-baseline` exits 0); re-baseline when the
  matching environment changes.
- **Input contract:** baseline and candidate records must validate against
  `protocol.schema.json`, be non-placeholder, and have `repeats >= 5`; missing/invalid
  records fail. The perf lane runs `--compare-baseline benchmarks/baseline --candidate
  target/bench-baseline` after verifying the fresh candidate baseline.
- **Negative proofs:** `tools/bench/harness.py --self-test` plants a >1.5x median-time
  regression, a >1.5x median-memory regression, a context mismatch (must remain
  advisory), and a missing candidate (must fail), requiring red before green.
- **Not triggered:** daemon/cache/remote execution decisions remain deferred Phase 3
  candidates; this ruling sets only the benchmark regression gate.
