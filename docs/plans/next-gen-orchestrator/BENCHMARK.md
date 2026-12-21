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
100/1k/10k baseline artifact path/checksum and re-baseline invalidation rule (commit,
runner/image, toolchain, or scenario changes). Numeric SLO/regression thresholds require
the T3-9 measured-trigger ruling; no threshold is invented here. Fixtures:
`tests/fixtures/bench/valid.json` and `invalid/` (validated by
`scripts/ci/validate-workspace-fixtures.py`). The harness/placeholder must not perform
silent telemetry; all measurement is local/user-invoked or CI-run with retained
artifacts.
