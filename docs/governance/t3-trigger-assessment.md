# T3 Phase 3 Trigger Assessment (2026-12-23)

Scope: read-only trigger assessment for Phase 3 candidates T3-1..T3-9 against
[`PLAN.md`](../plans/next-gen-orchestrator/PLAN.md) §7 and §12.9 using available local
evidence. No Phase 3 candidate code was added; G3 remains pending. Per the gate, a
candidate still needs measured trigger evidence plus a new user ruling before any design
or implementation.

## Evidence sources and commands

1. Opt-in metrics export over archived tutorial run ledgers:

   `python3 tools/metrics/export.py examples/tutorial/.polyorch/runs/*`

   - `runs=43`, `taskExecutions=43`, `nonSuccessTaskExecutions=0`,
     `totalTaskDurationMs=44551`; underlying provenance statuses: 42 `success`,
     1 `validation_failed` after a successful task.
   - `repeatExecutions=37`, `repeatedKeyDurationMs=44551`,
     `repeatedKeyWallTimeShare=1.0`, `sameInputsRepeatKeys=6`.
   - `pluginExecutions=0`, `pluginNames=[]`, `pluginRuns=0`.
   - Action keys (all `inputsDigest=null`): `cpp` 8/1219 ms, `dotnet` 8/13215 ms,
     `node_js` 7/928 ms, `node_ts` 6/775 ms, `python` 7/27258 ms, `rust` 7/1156 ms.
2. Opt-in metrics export over archived root self-host run ledgers:

   `python3 tools/metrics/export.py .polyorch/runs/*`

   - `runs=3`, `taskExecutions=3`, `totalTaskDurationMs=60231`;
     `repeatedKeyWallTimeShare=1.0`, `sameInputsRepeatKeys=1`; key `self`
     (3 executions, `inputsDigest=null`).
3. Benchmark baseline verification:

   `python3 tools/bench/harness.py --verify-baseline benchmarks/baseline`

   -> `harness: baseline valid (schema, checksums, invariants)`.

   | Scenario | Mode | Median ms | Min ms | Max ms | Median peak bytes |
   | :--- | :--- | ---: | ---: | ---: | ---: |
   | targets-100 | cold | 11.155 | 7.903 | 14.251 | 8769536 |
   | targets-100 | warm | 12.491 | 10.669 | 13.307 | 8871936 |
   | targets-1000 | cold | 52.897 | 45.996 | 63.571 | 11366400 |
   | targets-1000 | warm | 59.761 | 49.313 | 74.303 | 11886592 |
   | targets-10000 | cold | 586.594 | 549.687 | 641.292 | 49188864 |
   | targets-10000 | warm | 603.185 | 566.141 | 616.854 | 49213440 |

   The baseline records commit `06ad83c` on the local Linux 20.04 runner; it verifies
   against the current schema/checksums, but a fresh re-baseline at the current commit is
   advisable before fixing any numeric threshold.

## Candidate verdicts

| Candidate | Required trigger | Measured evidence today | Verdict |
| :--- | :--- | :--- | :--- |
| T3-1 task result cache | Repeated action key with unchanged declared inputs across >=2 runs at meaningful wall-time share; threshold set by ruling | F1-F5 repeat counts exist, but every observed `inputsDigest` is `null` and formula v1 omits verb/command, so different verbs of one target collapse into one key | Not triggered; formula extension needed before evidence can be evaluated |
| T3-2 affected analysis | Large explicit graph/PR CI runs many unrelated targets (plan/graph/event statistics) | Reverse-dependency query exists; v1 formula does not compute graph/PR statistics and no archived evidence exists | Not triggered |
| T3-3 remote execution/cache | T3-1, hermetic tasks, saturated single-machine parallelism evidence | T3-1 not triggered; no saturation/hermetic evidence | Not triggered |
| T3-4 WASM light plugins | Real third-party adapters/providers and demonstrated isolation/distribution/performance pain | `pluginExecutions=0`, `pluginRuns=0`; no third-party demand record | Not triggered |
| T3-5 offline mirrors/SBOM/provenance expansion | Real enterprise offline/compliance/mirror need | No recorded demand or compliance artifact | Not triggered |
| T3-6 Bundle/CAS + CacheBackend/BundleStore | Real cross-machine/offline environment-sharing or compliance demand | No recorded demand; v1 has no Bundle/CAS surface | Not triggered |
| T3-7 Starlark/Pkl/CUE | >=2 real repos duplicating the same non-expressible TOML macro with JS insufficient | No recorded repo case counts | Not triggered |
| T3-8 selective Bazel/Buck2 evaluation | Measured graph/scheduler bottleneck proving core limits | Baseline shows 10k-target graph+plan median 586.594 ms cold / 603.185 ms warm; no bottleneck evidence | Not triggered |
| T3-9 performance SLO/regression thresholds | Baseline artifact + new threshold ruling | Baseline verifies (100/1k/10k cold+warm, >=5 repeats, memory peak, checksums); no numeric SLO/regression threshold ruled | Baseline ready; threshold ruling pending |

## Formula v1 gap for T3-1

Formula v1 defines an action key as `(taskId, inputsDigest)`
([`metrics.md`](../derived/metrics.md)). Two gaps make current native-task repeats
unsuitable as cache-trigger evidence:

1. Provenance tasks only carry `inputsDigest` when the task declares `inputs`; native
   adapter targets in the root and tutorial workspaces declare none, so the digest is
   `null`.
2. The key has no verb or command component, so `build`, `test`, `pack`, `run`, and
   `clean` executions of the same target are aggregated as one action key. The observed
   share of 1.0 reflects different work, not cacheable repeat execution.

A formula extension (for example v2: include verb/command identity and require a
non-null `inputsDigest` for cache-repeat metrics) requires its own documented definition,
updated export/fixtures, and a ruling before T3-1 trigger evidence can be collected
meaningfully. Formula v1 and its fixtures are unchanged by this assessment.

## Disposition

- T3-1..T3-8: no trigger met with current evidence; no candidate code or threshold set.
- T3-9: baseline evidence is present and valid; numeric thresholds still require a user
  ruling and, if applied to current code, a fresh baseline at the current commit.
- G3 remains pending. No silent telemetry, network collection, push, public release,
  or remote CI claim is involved.


## Addendum (2026-12-23): formula v2

After this assessment, T3-0 formula v2 landed (`tools/metrics/export.py`,
`tests/fixtures/metrics/`, `docs/derived/metrics.md`): action keys now include
`run.command` and cache-repeat metrics F2-F5 count only keys with non-null
`inputsDigest`. The v1 numbers above are kept as historical evidence and are not
reinterpreted as cache triggers. T3-1 still has no measured trigger: real archived runs
must show repeated cache-eligible keys (`command`, `taskId`, non-null unchanged
`inputsDigest`) across >=2 runs at a meaningful wall-time share before a threshold and
new ruling can be considered. T3-9 still awaits a numeric threshold ruling and, if
applied to current code, a fresh baseline at the current commit.


## Addendum (2026-12-23): T3-9 ruled and landed

User adjudicated T3-9 one-by-one as ruling A: same-context median time or peak memory
regression over 1.5x baseline fails, context mismatch is advisory only, and baseline
refreshes on environment/toolchain/harness/scenario changes. Implementation and negative
proofs are recorded in [`t3-9-evidence.md`](./t3-9-evidence.md). T3-1..8 still have no
trigger met; G3 remains pending for them.

## Addendum (2026-12-24): local evidence refresh after TUI/pack work

Re-ran the opt-in exporter on the updated local tutorial and root run ledgers
(formula v2, action key includes `run.command`; cache-repeat F2-F5 require non-null
`inputsDigest`):

- `python3 tools/metrics/export.py examples/tutorial/.polyorch/runs/*`:
  `runs=107`, `taskExecutions=104`, `nonSuccessTaskExecutions=3`,
  `totalTaskDurationMs=68200`, `actionKeys=30`, all `inputsDigest=null`;
  cache-eligible `repeatExecutions=0`, `repeatedKeyWallTimeShare=0.0`,
  `sameInputsRepeatKeys=0`, `pluginExecutions=0`.
- `python3 tools/metrics/export.py .polyorch/runs/*`:
  `runs=3`, `taskExecutions=3`, `totalTaskDurationMs=60231`, all
  `inputsDigest=null`, `sameInputsRepeatKeys=0`.

T3-1..8 still have no measured trigger (T3-1 still lacks real declared-input
evidence); T3-9 remains ruled and landed. G3 remains pending; no Phase 3 code or
threshold is added.
