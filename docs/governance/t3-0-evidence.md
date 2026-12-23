# T3-0 Measurement/Export Basis Evidence (2026-12-22)

Scope: T3-0 only (opt-in metric formulas over existing NDJSON events + provenance
ledgers, no silent telemetry, benchmark baseline reference from G1b). Phase 3
candidates T3-1..9 are **not** started; each still requires measured trigger evidence
and a new user ruling. G3 remains pending.

Deliverables:

- `docs/derived/metrics.md`: formula version 1 definitions (action keys from
  `(taskId, inputsDigest)`, `executions`, `distinctRuns`, `totalDurationMs`,
  `repeatExecutions`, `repeatedKeyDurationMs`, `repeatedKeyWallTimeShare`,
  `sameInputsRepeatKeys`, plugin usage), formula-to-trigger mapping, benchmark baseline
  reference (`benchmarks/baseline/` verified by `tools/bench/harness.py --verify-baseline
  benchmarks/baseline`), user/CI-controlled export command, and explicit list of
  metrics not computable from v1 ledgers alone.
- `tools/metrics/export.py`: reads only explicit run directories containing
  `events.ndjson` + `provenance.json`; prints deterministic formula-version-1 JSON; no
  network, collection, or background behavior. Action-key/timing metrics count only
  successful `taskFinished` executions; non-success executions are counted separately
  (`nonSuccessTaskExecutions`) so skipped/failed tasks cannot look cacheable. Non-object
  JSON, malformed field types, and duplicate `runId` selections are rejected as errors.
- `tests/fixtures/metrics/run-a/` + `run-b/`: valid event/provenance ledgers (schema
  validated) with unchanged-input repeat, different-input task, plugin task, and
  skipped-task exclusion cases; `tests/fixtures/metrics/expected.json` holds the
  expected output.
- `scripts/ci/validate-workspace-fixtures.py`: validates metrics fixture events against
  `schemas/events.schema.json` and provenance against `schemas/provenance.schema.json`,
  computes metrics via `tools/metrics/export.py`, compares to `expected.json`, and
  self-test plants four mutations (expected value, ledger duration, provenance
  `inputsDigest`, skipped-status filter drift) that must fail before passing.

Verification commands:

- `python3 tools/metrics/export.py tests/fixtures/metrics/run-a tests/fixtures/metrics/run-b`
  -> matches `tests/fixtures/metrics/expected.json`.
- `python3 scripts/ci/validate-workspace-fixtures.py --self-test` -> planted
  expected/ledger/digest drift red; clean copy green.
- `python3 scripts/ci/validate-workspace-fixtures.py` -> metrics formulas ok.
- T2C-1 follow-up in the same change: `cargo test --locked -p polyorch-cli --test t2c_platform`
  -> `artifact_elf_prerequisites_are_recorded_and_incompatible_artifacts_are_rejected`
  plus prior platform matrix tests pass.

Not claimed: thresholds ("meaningful share", plugin pain, SLO) are not invented; no
formula implementation for plan-graph unrelated-target counts, parallel saturation,
duplicated macro counts, or offline/compliance reports; no Phase 3 candidate code; no
telemetry/network collection; no remote CI/push/public release.


## Addendum (2026-12-23): formula v2

User authorized formula v2 after the
[`t3-trigger-assessment.md`](./t3-trigger-assessment.md) found that formula v1's action
key aggregated different verbs and native tasks without declared inputs had
`inputsDigest=null`. Formula v2 makes the action key `(run.command, taskId,
inputsDigest)`, adds `command` to `actionKeys`, and restricts cache-repeat metrics F2-F5
to non-null `inputsDigest`. Fixtures now include a repeated no-inputs task and `run-c`
(same task/digest under a different command), with self-test mutations for both;
`validate-workspace-fixtures.py` passes normal and `--self-test`. T3-1 still requires
real declared-input evidence and a ruling; T3-9 still requires a numeric threshold
ruling.
