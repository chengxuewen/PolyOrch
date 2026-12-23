# Metrics and Opt-in Export Basis

Status: T3-0 measurement/export basis (formula version 2, 2026-12-23) is landed on branch
`next`; no Phase 3 feature is implemented. Formula v2 distinguishes the run verb
(`provenance run.command`) in action keys and restricts cache-repeat metrics to keys with
a non-null `inputsDigest`; formula v1 aggregated by `(taskId, inputsDigest)` only. See
[`../governance/t3-trigger-assessment.md`](../governance/t3-trigger-assessment.md) for
the trigger assessment that motivated the change. Thresholds and any Phase 3
implementation require measured trigger evidence and a new user ruling (G3 pending; see
[`../plans/next-gen-orchestrator/PLAN.md`](../plans/next-gen-orchestrator/PLAN.md) §7
and §12.9).

**No silent telemetry.** PolyOrch does not transmit or collect metrics. The only
inputs are the per-run ledgers it already writes under `.polyorch/runs/<run-id>/`:
`events.ndjson` and `provenance.json` (see [`cli.md`](./cli.md)). Export is an explicit
user/CI action over archived run directories; nothing runs in the background.

## Ledger inputs

- `events.ndjson`: `taskFinished` events supply `taskId`, `status`, and `durationMs`;
  `runStarted` supplies `runId` when provenance `run.runId` is absent.
- `provenance.json` (required beside `events.ndjson`): `run.runId`; required
  `run.command` (the invoked verb, e.g. `build`/`test`/`pack`/`run`/`clean`); per-task
  `taskId`, optional `inputsDigest` (core-computed when declared inputs exist), optional
  `plugin`; `artifacts` records may carry structured `prerequisites`.

An **action key** is `(run.command, taskId, inputsDigest)` from the matching provenance
task entry and run section; `inputsDigest` is `null` when the provenance task has no
`inputsDigest`. Including `run.command` keeps `build`, `test`, `pack`, `run`, and `clean`
of the same target/task distinct. A **cache-eligible action key** is an action key with
non-null `inputsDigest`; cache-repeat metrics F2-F5 count only cache-eligible keys so
native adapter targets without declared `inputs` do not look cacheable. The Phase 1
cache-key descriptor remains the planning contract; formula version 2 uses only the
frozen provenance/event fields above.

## Formula version 2

Action-key and timing formulas count only `taskFinished` events with
`status == "success"`. Non-success executions (`skipped`, `failed`, `cancelled`,
`timed_out`) are counted separately in `nonSuccessTaskExecutions` and excluded so
skipped or repeatedly failing tasks never look cacheable.

| ID | Metric | Definition |
| :--- | :--- | :--- |
| F1 | `actionKeys` | For each action key across selected runs: `command`, `executions` (count of matching successful `taskFinished` events), `distinctRuns` (distinct `runId` count), `totalDurationMs` (sum of successful `taskFinished.durationMs`). Sorted by `(command, taskId, inputsDigest)`. |
| F2 | `repeatExecutions` | Sum over cache-eligible action keys of `max(executions - 1, 0)`. |
| F3 | `repeatedKeyDurationMs` | Sum of `totalDurationMs` over cache-eligible action keys with `executions >= 2`. |
| F4 | `repeatedKeyWallTimeShare` | `repeatedKeyDurationMs / totalTaskDurationMs` rounded to 6 decimals (`0.0` when `totalTaskDurationMs` is 0). Represents the successful-task wall-time share of repeated cache-eligible action keys (an upper bound; no cache simulation is assumed). |
| F5 | `sameInputsRepeatKeys` | Count of cache-eligible action keys with `distinctRuns >= 2`. |
| F6 | `pluginExecutions`, `pluginNames`, `pluginRuns` | Count of provenance task entries with a `plugin` string, sorted distinct plugin ids, and distinct runIds with a plugin task. |

Aggregate fields also include `formulaVersion` (2), `runs` (distinct runIds; duplicate
`runId` inputs are rejected), `taskExecutions` (successful count),
`nonSuccessTaskExecutions`, and `totalTaskDurationMs` (sum of successful
`taskFinished.durationMs`). Non-object JSON, malformed field types, invalid/missing
`run.command`, and duplicate `runId` ledger selections are reported as export errors
rather than silently counted.

## Formula-to-trigger mapping

| Candidate | Formula basis | Trigger decision |
| :--- | :--- | :--- |
| T3-1 task result cache | F1-F5 over archived runs: repeated cache-eligible action key (`command`, `taskId`, non-null `inputsDigest`) with unchanged `inputsDigest`, `distinctRuns >= 2`, and `repeatedKeyWallTimeShare` | Threshold ("meaningful share") is set in a new user ruling after real evidence; not invented here. No T3-1 trigger is met yet (see trigger assessment). |
| T3-4 WASM plugins | F6 plugin executions/names/runs plus external third-party evidence | Trigger and ruling required before any second plugin mechanism. |
| T3-2 / T3-3 / T3-5 / T3-6 / T3-7 / T3-8 / T3-9 | Not computed by formula version 2 | Require additional archived graph/plan/query or probe artifacts and a documented formula extension before evidence can be evaluated. |

Plan-graph unrelated-target counts, parallel saturation, duplicated macro counts, and
offline/compliance reports are not derivable from the two ledger files alone; they
stay deferred rather than guessed, and no hidden collection is added.

## Benchmark baseline (G1b)

The fixed 100/1k/10k benchmark baseline from G1b lives under `benchmarks/baseline/` and
is verified with `python3 tools/bench/harness.py --verify-baseline benchmarks/baseline`
(protocol fields: runner/CPU/hardware/OS, cold/warm, `>=5` repeats,
median/min/max/memory peak, checksummed baseline artifact). Formula version 2 does not
redefine or sample benchmark metrics; numeric SLO/regression thresholds still require
a T3-9 ruling.

## User/CI export

```sh
python3 tools/metrics/export.py .polyorch/runs/<run-id> [<run-id> ...]
```

The script reads only the explicit run directories passed by the user/CI and prints
sorted JSON matching `formulaVersion` 2. Archiving ledgers and storing the JSON output
are the user/CI's choice; there is no network access, background daemon, or automatic
upload.

## Formula validation fixtures

- `tests/fixtures/metrics/run-a/`, `run-b/`, and `run-c/` contain valid `events.ndjson`
  and `provenance.json` ledgers (checked against `schemas/events.schema.json` and
  `schemas/provenance.schema.json`), including an unchanged-input repeat, a repeated
  no-inputs task excluded from cache-repeat metrics, the same task/digest under a
  different `run.command` kept as a separate key, a different-input task, a plugin task,
  and skipped-task exclusion.
- `tests/fixtures/metrics/expected.json` records the expected formula-version-2 output.
- `python3 scripts/ci/validate-workspace-fixtures.py` computes the metrics over the
  fixtures and compares them to `expected.json`; its `--self-test` plants expected-value,
  duration, `inputsDigest`, skipped-status, command-identity, and null-input-exclusion
  mutations and requires red before trusting the check.
