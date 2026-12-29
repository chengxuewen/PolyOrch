# Parallel Build Resource Model Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use `executing-plans` (inline) or
> `parallel-subagent-delivery` to implement this plan task-by-task after explicit
> user authorization. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **Status: adjudicated 2026-12-29; revised after `expert-panel-review`
> 2026-12-29; implemented locally 2026-12-29 with honest limits; implementation
> not pushed.** The eight design rulings (D101 4/4 plus D101 addendum 1 4/4) and
> the Pre-T4 memory-guard defaults (D101 addendum 2, 1/1) were user-adjudicated
> one by one. The expert-panel review findings on
> automated tests, acceptance, and gates were folded into this revision
> (explicit test files, lower-bound concurrency assertions, real tool smoke
> registration, fallback policy, schema/provenance/diagnostic gate artifacts,
> concrete TUI assertions, executable negative proofs N110-N127, and
> adapter-verb eligibility). No code, schema, test, or CLI/TUI behavior has been
> changed by this plan document. No commit, push, tag, release, or remote CI
> claim is implied.

**Goal:** Add bounded parallel execution of independent targets/tasks and bounded
single-target native parallelism (`cmake`, `ninja`, `make`, `cargo`) under one
shared CPU job budget, with a conservative default resource headroom, explicit
configuration and CLI controls, deterministic plan output, runtime budget
visibility, and a session-only TUI override.

**Architecture:** Split resource policy from resolution identity. `--jobs` is
the whole-run CPU job-slot budget; `--workers` is the outer target/task wrapper
limit; native build tools share one GNU Make-compatible FIFO jobserver whose
tokens are the leaf job budget. Outer workers do not consume leaf tokens.
Unknown/non-cooperative adapters fail closed to serialized/exclusive execution
with an explicit fixed fallback. A lightweight memory admission guard prevents
new outer work from starting when host available memory falls below the reserve.
`[parallel]` is typed configuration excluded from the resolution config digest;
resolved host values appear only in runtime summaries/events/provenance/TUI.
The first implementation target remains Linux x64 with honest fallback behavior
on other hosts; remote execution and hard cgroup enforcement are out of scope.

## Adjudication Ledger (D101 + D101 Addendum 1)

All rulings were user-adjudicated one by one on 2026-12-29 and recorded in
`.agents/memorys/decisions.md`. This plan implements, and does not re-open,
these rulings.

| # | Area | Ruling |
|---|---|---|
| 1 | Default CPU budget | **A:** default `auto = max(1, floor(effective_cpus * 2 / 3))`; explicit overrides allowed; current default `--jobs 1` is superseded for this future model. |
| 2 | CLI semantics | **A:** `--jobs <N\|auto>` is the whole-run total CPU job-slot budget; `--workers <N\|auto>` is the max concurrently active outer target/task wrappers (default `auto = effective jobs`, `workers <= jobs`). Workers do not consume leaf jobserver tokens. |
| 3 | Config and lock | **A:** add typed `[parallel]` in `polyorch.toml`; exclude execution-policy `[parallel]` from the resolution config digest so parallelism changes do not stale `polyorch.lock`; keep one project manifest. |
| 4 | Memory depth | **A:** v1 uses CPU 2/3 budget plus a lightweight memory admission guard before launching new outer work; cgroup v2 hard limits and per-action resource weights/ledger are deferred. |
| 5 | Config/env surface | **A:** `[parallel]` starts with only `jobs` and `workers` (accept `"auto"` or bounded integers); add `POLYORCH_JOBS`/`POLYORCH_WORKERS`; precedence CLI > env > `[parallel]` > `auto`; memory reserve stays an internal default and per-target overrides are deferred. |
| 6 | CLI display | **A:** `plan`/`--dry-run --json` show deterministic policy/source only; resolved effective jobs/workers, effective CPU count, memory reserve/guard state and source appear in human pre-run summary, `runStarted`/provenance and TUI; host values never enter `planDigest` or lock; invalid values and `workers > jobs` fail before execution with exit 2 diagnostics and no silent fallback. |
| 7 | TUI display | **A:** compact always-visible parallel status with narrow-terminal fallback; Details explanation block (source, budget, CPU, memory reserve/guard, target exclusivity); runtime-visible active workers/limit and memory-wait reason; reuse resolved CLI data; never display unmeasured leaf token counts. |
| 8 | TUI control | **A:** Action Palette entry `Parallel settings` (Ctrl-P search; no new single-letter shortcut) opens a session-only modal for jobs/workers with resolved preview, validation errors, reset-to-inherited and Esc cancel; applies only to subsequent runs in the current TUI session with source `session`; never writes `polyorch.toml`; TUI worker passes the session override as CLI `--jobs/--workers` arguments. |

## Implementation Status and Rulings (2026-12-29)

Implementation landed locally in `polyorch-config`, `polyorch-core`,
`polyorch-adapters`, `polyorch-cli`, schemas/fixtures/goldens, TUI tests,
`scripts/ci/test-parallel-real.sh`, `scripts/ci/parallel-tools/`,
`scripts/ci/lanes/integration.manifest`, `.github/workflows/nightly.yml`,
`scripts/ci/check-ci-workflows.py`, and docs/evidence. No commit/push/release.

Implementation rulings made while executing (see ledger and evidence):

1. **Jobserver implicit-slot accounting (real-tool finding):** GNU Make 4.4.1 and
   Ninja 1.13.2 each run one job in an implicit slot outside FIFO tokens. Real
   smoke initially observed `tokens + active_tools` concurrent jobs (5 for
   `--jobs 4 --workers 1`, 6 for two targets). Ruling: seed FIFO tokens =
   `jobs - workers` when `jobs > workers` (outer workers do not acquire tokens);
   when `jobs == workers` use fixed per-target level 1 in concurrent target
   scheduling (and fixed `jobs` in the sequential single-node/bundle path), so
   total leaf concurrency stays within `jobs`; single target with `workers=1`
   still gets full `jobs` via implicit slot + FIFO tokens. Real smoke now
   passes 11/11 locally with Make 4.4.1/Ninja 1.13.2/CMake 4.5.1/Cargo 1.100.1.
2. **Exec task contract:** preserving existing `t2a2_sched` contract, `exec`
   tasks with declared outputs remain conflict-aware schedulable (not forced
   exclusive), and receive shared jobserver `MAKEFLAGS` when active. Residual
   limit: arbitrary child processes inside an exec command are not individually
   tokenized; documented in evidence as v1 limitation rather than breaking the
   existing task-parallel contract.
3. **Product tool-version probe scope:** real smoke enforces GNU Make >= 4.4 /
   Ninja >= 1.13 and reports missing/old tools as BLOCKED (nightly
   `--require-all` fails); runtime adapter-side tool-version probing/fallback
   diagnostics remain an open implementation limit (Linux x64 FIFO path is the
   validated environment; non-cooperative adapters stay exclusive/fixed).
4. **Negative proofs observed locally:** N110 (auto formula), N113/N114 (lock
   digest exclusion), N119 (memory low guard), N127 (CI registration) were
   planted/restored red→green; N115/N116/N124 were observed red in the first
   real-tool run and green after fixes. Remaining N111/N112/N117/N118/N120/
   N121/N122/N123/N125/N126a-c have named automated tests/self-tests but the
   full independent mutation campaign is an honest remaining verification item.

## Current Baseline Findings (2026-12-29)

These are the concrete gaps this plan must fix; anchors are first-hand repo
inspection.

- `--jobs` is validated as 1..=256 and defaults to 1 today:
  `crates/polyorch-core/src/scheduler.rs:107-123`,
  `crates/polyorch-cli/src/run.rs:4965`.
- The parallel precomputed path only runs when `jobs > 1 || keep_going` and
  excludes any plan containing a bundle node:
  `crates/polyorch-cli/src/run.rs:4971-4984`.
- All target nodes are currently forced `exclusive(true).bounded(false)` in
  `execute_plan_parallel` because built-in adapters do not yet declare complete
  output sets: `crates/polyorch-cli/src/run.rs:3329-3331`. Only tasks with
  declared outputs can run concurrently today.
- The jobserver is created with `jobs` tokens, but the same `jobs` value is
  also injected into every child as `CARGO_BUILD_JOBS` and
  `CMAKE_BUILD_PARALLEL_LEVEL`, and `MAKEFLAGS` is set to a concrete `-j{N}`:
  `crates/polyorch-cli/src/run.rs:3355-3366`. This can defeat shared FIFO
  jobserver participation (Ninja/CMake explicit `-j` behavior) or multiply
  concurrency instead of sharing one budget.
- `JobserverServer::create` is currently called with `.ok()`
  (`crates/polyorch-cli/src/run.rs:3356-3357`), so a FIFO creation failure
  silently falls back to a path without shared accounting. This plan must
  define and test the fail-closed/fallback behavior (see Fallback Policy).
- Each outer worker takes both a token-pool permit and a jobserver token before
  executing a node: `crates/polyorch-core/src/parallel.rs:553-565`. Outer
  wrappers must not consume the leaf tokens needed by child compilers.
- The CMake adapter's build spec has no explicit `--parallel` and relies on
  environment: `crates/polyorch-adapters/src/cmake.rs:206-218`. With default
  `--jobs 1`, no parallel env is injected today, so generator-dependent
  defaults (for example Ninja's default parallelism) may not be bounded by
  PolyOrch.
- `polyorch.toml` currently has no parallel section; config schema is closed
  (`schemas/polyorch.schema.json`), and `config_digest` hashes the full parsed
  TOML (`crates/polyorch-cli/src/lockfile.rs:60-61`, `1111-1126`).
- TUI forwards `--jobs`/`--keep-going` to worker commands
  (`crates/polyorch-cli/src/tui_exec.rs:301-306`) but has no dedicated
  parallel status, Details explanation, or session settings modal.

## Target Design

### Effective CPU Budget

- Effective CPU count uses process affinity first and container CPU quota where
  available (Linux cgroup v2 `cpu.max` when readable); otherwise platform
  available parallelism. It must not blindly use host logical CPU count.
- `jobs = auto` resolves to `max(1, floor(effective_cpus * 2 / 3))`, capped at
  `MAX_JOBS = 256`. Examples: 4 -> 2, 8 -> 5, 12 -> 8, 16 -> 10; 1 -> 1.
- `workers = auto` resolves to effective `jobs`. Explicit `workers` must be in
  `1..=jobs`; larger values are rejected with a usage diagnostic.
- Precedence is fixed: CLI > `POLYORCH_JOBS`/`POLYORCH_WORKERS` > `[parallel]` >
  `auto`. An invalid value at any layer is a hard validation error, never a
  silent fallback to a lower layer.
- Effective values are execution observations: they do not enter
  `polyorch.lock`, `planDigest`, artifact identity, or cache-key identity.

### CPU Job Accounting and Jobserver

Let `N = resolved_jobs` be the total CPU job-slot budget for the run and
`W = resolved_workers` the outer wrapper limit.

- Create one FIFO jobserver per run (reuse
  `polyorch_core::parallel::JobserverServer`; token transport remains Linux x64
  first). GNU Make/Ninja clients use one implicit slot each, so seed
  `N - W` tokens when `N > W`; when `N == W > 1`, concurrent target actions use
  fixed per-target level 1; `N == 1` is sequential fixed 1. Always keep total
  leaf jobs `<= N`.
- Outer scheduling has at most `W` active target/task wrappers. Workers do not
  acquire a leaf jobserver token for a wrapper.
- Native adapters that support the shared jobserver receive the FIFO handshake
  through `MAKEFLAGS`/tool-supported environment and must not receive a
  conflicting explicit per-child parallel level (for example do not inject
  `CMAKE_BUILD_PARALLEL_LEVEL=N` or `CARGO_BUILD_JOBS=N` when the child is meant
  to join the shared FIFO pool). The exact propagated env is validated with
  real GNU Make, Ninja, CMake and Cargo before claiming support.
- Adapter execution modes:
  - `jobserver`: child native tools acquire/release shared tokens; adapter
    wrapper does not hold a token.
  - `fixed <K>`: reserve `K` tokens from the outer budget for the duration,
    run the tool with explicit level `K`, and do not let it also consume shared
    FIFO tokens.
  - `exclusive`: no other node runs concurrently; use the whole available
    budget for that node (important for single-target multi-core builds that
    cannot cooperate with the jobserver).
- Non-cooperative tasks/adapters without complete outputs remain serialized or
  exclusive (`bounded=false` / conflict rules), with explicit fallback limits.
- Target nodes become eligible for parallel scheduling only when the core can
  derive complete, non-overlapping output/resource keys for the selected target
  action. Unknown outputs still fail closed to exclusive/serialized behavior;
  output/glob/nesting/resource-key conflicts and `exclusive` remain enforced by
  `conflict_reason`.
- Bundle nodes remain sequential in this slice unless a separate ruling changes
  their staging ownership; require an explicit test that bundle plans stay
  sequential.
- Existing fail-fast vs `--keep-going`, cancellation/process-tree cleanup,
  isolated logs/events and per-node result payloads remain intact; parallel
  cross-task completion order is not deterministic, lifecycle events remain
  bounded and ordered per node.
- Existing conflict-aware task scheduling is preserved: JS/copy/link task nodes
  and `exec` task nodes with declared complete outputs remain schedulable with
  one token per task; `exec` commands receive shared jobserver `MAKEFLAGS` when
  active. Residual v1 limit: arbitrary child processes spawned by an `exec`
  command are not individually tokenized (tracked in evidence/open limits).
  Tasks without complete outputs stay exclusive.

### Fallback Policy (jobserver failure, tool version, non-cooperative adapter)

The v1 policy is fail closed rather than silently relying on tool defaults:

1. **Jobserver server creation failure** (FIFO creation/open error or unsupported
   transport):
   - `jobs == 1`: continue sequential/fixed 1 (no shared token needed).
   - `jobs > 1`: fail before execution with exit 2 diagnostic
     `POLYORCH_PLATFORM_JOBSERVER_UNAVAILABLE`; do not launch work with
     unaccounted default parallelism.
2. **Tool/version cannot participate in FIFO jobserver** (for example GNU Make
   older than 4.4, Ninja older than 1.13, or a generator/tool probe that does
   not confirm jobserver support):
   - Adapter capability is downgraded to `exclusive` + `fixed jobs` for CMake
     (explicit `CMAKE_BUILD_PARALLEL_LEVEL=jobs`) and Cargo (explicit
     `CARGO_BUILD_JOBS=jobs`); no other node runs concurrently, so the fixed
     level is safe; no `jobserver` claim is made.
   - Runtime records `mode=exclusive-fixed`, tool/version and reason in
     diagnostics/provenance; a warning/status is visible in CLI/TUI.
   - If fixed level cannot be applied to the tool, the adapter remains
     `exclusive` and its inner parallelism is documented as unmanaged; it is
     never scheduled concurrently with another node.
3. **Non-cooperative adapter** (process/language adapters and any adapter
   without `jobserver` capability): `exclusive`/`fixed` fallback only; never
   marked `jobserver`/`bounded`; existing adapter tests must prove it cannot
   run concurrently with another target/task.
4. **Unsupported/missing real tool in smoke:** local `test-parallel-real.sh`
   records that cell as `BLOCKED`, never `PASS`; `--require-all` (nightly)
   treats `BLOCKED` as failure. Version prerequisites are recorded in the log.

### Memory Admission Guard

- Before launching a new outer node, read host available memory best-effort:
  Linux `/proc/meminfo` `MemAvailable`; macOS/Windows platform probes when
  implemented; if unavailable, run CPU-only and expose `memoryGuard=unavailable`
  in runtime status rather than claiming protection.
- Confirmed v1 reserve (D101 addendum 2, user-adjudicated 2026-12-29):
  `max(512 MiB, floor(total_memory / 3))`; Linux reads `/proc/meminfo`
  `MemTotal`/`MemAvailable`; macOS/Windows v1 explicitly report
  `memoryGuard=unavailable` and run CPU-only (no platform probe implementation
  in v1); if the Linux probe is unavailable, report `unavailable` rather than
  claiming protection. The pre-T4 decision gate is closed; T4 may proceed to
  implementation and acceptance. Memory values never enter lock or planDigest.
- If available memory is below the reserve, do not launch additional outer
  work; wait with cancellation support and expose a rate-limited human-readable
  wait reason (no busy-spin or per-poll log spam). Already-running builds are
  not killed by the guard; single-node heavy workloads can use
  `exclusive`/lower `--jobs`.
- Long-term cgroup v2 hard memory limits and per-action CPU/RAM weights/ledger
  remain deferred (D101 ruling 4); do not fake memory estimates in v1.

### Config, CLI, Display and TUI Contracts

```toml
[parallel]
jobs = "auto"      # "auto" or integer 1..=256
workers = "auto"   # "auto" or integer 1..=jobs; "auto" = effective jobs
```

CLI:

```text
polyorch --jobs <auto|1..=256> [--workers <auto|1..=jobs>] ...
POLYORCH_JOBS / POLYORCH_WORKERS  # environment overrides, lower than CLI
```

- `plan --json` / `--dry-run --json`: deterministic policy and source only;
  do not include host CPU count, resolved host jobs, memory reserve probe or
  memory values in plan/payload identity.
- Human pre-run summary, `runStarted`/provenance: actual resolved jobs,
  workers, effective CPU count, memory reserve/guard state and source
  (`cli|env|config|auto|session`), with no lock/identity impact.
- Validation errors use existing diagnostic area conventions and exit 2 before
  execution: invalid ints/auto, `jobs=0`/`>256`, `workers=0`/`>jobs`, malformed
  env/config values. Specific codes: config errors reuse
  `POLYORCH_CONFIG_INVALID_TYPE`/`POLYORCH_CONFIG_INVALID_VALUE`/`POLYORCH_CONFIG_UNKNOWN_KEY`;
  CLI/env errors reuse `POLYORCH_USAGE_INVALID_ARGUMENT`; jobserver creation
  failure adds `POLYORCH_PLATFORM_JOBSERVER_UNAVAILABLE`.
- TUI:
  - Persistent compact status (responsive truncation on narrow terminals):
    effective jobs/workers and source marker.
  - Details block for Workspace/selected target: source, effective CPU count,
    CPU budget, memory reserve/guard state, and target `exclusive`/jobserver
    mode when known.
  - Runtime status: `workers active/limit` and memory-guard wait reason when
    waiting; no fabricated leaf token usage.
  - Action Palette action `Parallel settings` (`Ctrl-P` search; no new
    single-letter shortcut): session-only modal with jobs/workers fields,
    resolved preview, validation errors, reset-to-inherited, Esc cancel.
    Apply affects only subsequent runs in this TUI session (`source=session`);
    worker invocation passes session `--jobs/--workers`. Never writes
    `polyorch.toml`.

### Adapter x Verb Parallel Eligibility (v1)

Eligibility is an explicit allowlist; everything not listed is `exclusive`
(fixed fallback if supported) and must be proven non-concurrent by tests.

| Adapter | `configure` | `build` | `test` | `pack` | `run` | `clean` | `install` | `deploy` |
|---|---|---|---|---|---|---|---|---|
| `cmake` | jobserver-shared when outputs derived + jobserver tool probe passes else exclusive-fixed | jobserver-shared when outputs derived + probe passes else exclusive-fixed | exclusive-fixed (`ctest` not jobserver client) | jobserver-shared when outputs derived + probe passes else exclusive-fixed | exclusive | exclusive | exclusive | exclusive |
| `cargo` | n/a | jobserver-shared when outputs derived + probe passes else exclusive-fixed | exclusive-fixed (test harness threads unmodeled) | jobserver-shared when outputs derived + probe passes else exclusive-fixed | exclusive | exclusive | exclusive | exclusive |
| `process` / language adapters | exclusive-fixed (no jobserver claim) | exclusive-fixed | exclusive-fixed | exclusive-fixed | exclusive | exclusive | exclusive | exclusive |
| bundle nodes | sequential v1 | sequential v1 | sequential v1 | sequential v1 | sequential v1 | sequential v1 | sequential v1 | sequential v1 |
| task nodes (`exec`/JS/copy/link) | complete outputs: existing conflict-aware scheduling with 1 token; exec receives shared jobserver env (child process parallelism unmodeled); unknown outputs exclusive | | | | | | | |

- `install`/`deploy` stay serialized in v1 (managed destination/ledger and
  confirmation safety); tests must assert no concurrency even for CMake/Cargo.
- CMake/Cargo target output derivation must be complete and non-overlapping for
  the selected action; otherwise downgrade to exclusive-fixed.
- Bundle sequential behavior is an explicit v1 acceptance item with a test
  (plans containing bundle nodes must not enter the precomputed parallel path).

### Real-Tool Smoke Contract

New script: `scripts/ci/test-parallel-real.sh` with:

```text
scripts/ci/test-parallel-real.sh [all|make|ninja-cmake|cargo] [--require-all] [--self-test]
```

- Follows `test-examples-real.sh` tri-state policy: PASS / FAIL / BLOCKED;
  missing/unsupported tools are BLOCKED, never PASS; `--require-all` makes
  BLOCKED fail; `--self-test` verifies missing-tool policy and observer parsing
  without real tools.
- Version prerequisites and probes are logged and enforced:
  - GNU Make: FIFO jobserver requires GNU Make >= 4.4 (Ninja manual notes POSIX
    FIFO jobserver support from GNU Make 4.4); old/missing -> BLOCKED locally,
    fail nightly.
  - Ninja: >= 1.13 for GNU Make jobserver client participation; no explicit
    `-j` in jobserver mode; old/missing -> BLOCKED/fail nightly.
  - CMake: generator/tool probe confirms `cmake --build` passes FIFO
    jobserver without explicit parallel level; version logged.
  - Cargo/rustc: jobserver protocol probe via `MAKEFLAGS`/`CARGO_MAKEFLAGS`;
    version logged; unsupported -> BLOCKED/fail nightly.
- Concurrency observer: compiler wrapper scripts (`cc`/`c++` shim for
  CMake/Ninja/Make; `RUSTC_WRAPPER` shim for Cargo) call the real compiler and
  atomically append `START/END <time> <target-build-dir> <pid>` events under a
  trace directory using `flock`; a collector computes:
  - maximum simultaneous leaf jobs across the run;
  - maximum simultaneous distinct target build directories;
  - per-single-target leaf maximum.
  Use a small bounded hold/barrier in the wrapper so concurrency is observable
  deterministically (not dependent on accidental machine speed); include
  enough source units for the expected lower bound. Re-run warm twice before
  reporting a timing-related red (repo edit-safety rule).
- Required assertions (both upper and lower bounds):
  - single target, `--jobs 4 --workers 1`: leaf max `>= 2` and `<= 4`;
  - single target, `--jobs 1`: leaf max `== 1`;
  - two independent CMake targets, `--jobs 4 --workers 2`: total leaf max
    `<= 4`, distinct active target build dirs reaches `2`;
  - two independent CMake targets, `--jobs 2 --workers 2`: total leaf max
    `<= 2`;
  - `--workers 1 --jobs 4` with two targets: distinct target build dirs max
    `== 1`, leaf max `> 1` inside the running target;
  - Cargo build with multiple units, `--jobs 2`: wrapper max `<= 2` and `>= 2`
    when buildable units permit; `--jobs 1`: max `== 1`;
  - unsupported/old tool path: no shared-pool claim; fallback is
    exclusive-fixed and recorded as such; missing tool is BLOCKED.
- Fixture/evaluation contract: script accepts `POLYORCH_BIN` (or locates the
  built debug binary via repo root), creates isolated temp workspaces under
  `$TMPDIR` (two independent CMake targets with real compiler wrapper + one
  Cargo target with `RUSTC_WRAPPER`), cleans them on exit, runs offline, and
  never writes into the source workspace. `scripts/ci/parallel-tools/pixi.toml`
  + locked `pixi.lock` are generated/pinned through Pixi tooling, used to put
  cmake/ninja/make/compiler on PATH, and any required license/inventory/check
  updates are recorded in `scripts/ci/README.md` and evidence.
- Negative-proof evidence rule: N116/N124 must run in the pinned tool fixture;
  record tool versions and require the failure reason to be the planted
  oversubscription/jobserver misuse, not missing/old tool or `BLOCKED`. If a
  required tool is missing/unsupported, the result is `BLOCKED`, not a valid
  negative-proof red.
- CI registration:
  - `bash scripts/ci/test-parallel-real.sh --self-test` is added to
    `scripts/ci/lanes/integration.manifest` (fast/integration gate coverage for
    script policy without real tools).
  - Full run moves to new nightly job `parallel-build-real-nightly` in
    `.github/workflows/nightly.yml` (ubuntu-24.04, pinned action SHAs, toolchain
    setup, build `polyorch`, pinned Pixi tool fixture
    `scripts/ci/parallel-tools/pixi.toml` + committed `pixi.lock` providing
    cmake/ninja/make/compiler; Rust from setup-ci-toolchain; exports PATH, runs
    `bash scripts/ci/test-parallel-real.sh all --require-all`).
  - `scripts/ci/README.md` documents the script/job; update
    `scripts/ci/check-ci-workflows.py` (and its self-test) to assert the
    integration manifest contains the self-test command and nightly contains
    `parallel-build-real-nightly` with `test-parallel-real.sh all --require-all`
    and pinned actions; `check-ci-workflows.py` is part of `check.sh` leg
    `ci-workflows`.
  - No new `check.sh` leg is added: hermetic Rust/schema tests run via
    `cargo test --workspace --locked` in fast/integration lanes; governance
    gates remain `check.sh --strict`; real-tool smoke is the nightly gate plus
    integration self-test.

### Contract and Gate Artifact Inventory (exact files)

| Surface | Files / generated fixtures | Gate command |
|---|---|---|
| Config `[parallel]` | `schemas/polyorch.schema.json`; `crates/polyorch-config/tests/parallel_config.rs`; negative fixture(s) under `tests/negative/config/` + `tests/negative/config/expected.json` | `cargo test --workspace --locked`, `python3 scripts/ci/validate-schemas.py --self-test`, `python3 scripts/ci/validate-schemas.py` |
| CLI/env/lock/plan | `crates/polyorch-cli/tests/parallel_policy.rs`; `crates/polyorch-cli/tests/parallel_scheduler.rs`; `crates/polyorch-cli/src/lockfile.rs` tests; lock fixture test helper | `cargo test --workspace --locked`, `bash scripts/check.sh --strict` |
| Query schema | `schemas/query.schema.json`; query fixtures under `tests/fixtures/schema/`; `tests/golden/schema-freeze.json` | `cargo test -p polyorch-config --locked --test contract_freeze`, `python3 scripts/ci/check-schema-golden.py --self-test`, `python3 scripts/ci/check-schema-golden.py`, `python3 scripts/ci/check-doc-examples.py` |
| Events/provenance | `schemas/events.schema.json`, `schemas/provenance.schema.json`; `tests/fixtures/schema/events/`; provenance fixtures; `tests/golden/schema-freeze.json` | same schema/golden commands + `python3 scripts/ci/validate-schemas.py` |
| Diagnostics | `schemas/diagnostics.json` (`POLYORCH_PLATFORM_JOBSERVER_UNAVAILABLE` new code; existing config/usage codes reused); `tests/fixtures/diagnostics/sample-objects.json`; `tests/golden/diagnostic-coverage.json`; `crates/polyorch-config/tests/contract_freeze.rs` code count; generated `docs/governance/diagnostics-registry.md` | `cargo test -p polyorch-config --locked --test contract_freeze`, `python3 scripts/ci/check-diagnostics.py --self-test`, `python3 scripts/ci/check-diagnostics.py` (write generated artifacts with `scripts/ci/check-diagnostics.py --write` / `check-schema-golden.py --write` only through tooling) |
| Log/event golden | `tests/golden/log-contract/bindings.json` and `example_log_matrix` goldens if event text changes; `crates/polyorch-cli/tests/example_log_matrix.rs` | `cargo test -p polyorch-cli --locked --test example_log_matrix` and `check.sh` golden gates |
| TUI display/control | `crates/polyorch-cli/src/tui_action.rs` (action registry 44 -> 45); `crates/polyorch-cli/src/tui_fullscreen.rs`; `crates/polyorch-cli/src/tui_fullscreen/tests.rs` (action count/ids, Details/status/modal tests); `crates/polyorch-cli/tests/tui_exec.rs` (`Actions (44/44)` -> `(45/45)` and PTY tests) | `cargo test -p polyorch-cli --locked --bin polyorch`, `cargo test -p polyorch-cli --locked --test tui_exec`, `bash scripts/check.sh --strict` |
| Real-tool smoke | `scripts/ci/test-parallel-real.sh`; `scripts/ci/parallel-tools/pixi.toml` + `pixi.lock`; `scripts/ci/lanes/integration.manifest`; `.github/workflows/nightly.yml`; `scripts/ci/check-ci-workflows.py` + self-test; `scripts/ci/README.md` | `python3 scripts/ci/check-ci-workflows.py --self-test`, `python3 scripts/ci/check-ci-workflows.py`, `bash scripts/ci/test-parallel-real.sh --self-test` (integration lane), nightly `parallel-build-real-nightly` |

## Implementation Tasks

> All tasks are pending. Implement in slices; verify each slice before starting
> the next; do not commit/push without user authorization.

### T1: Policy model, config, CLI/env resolution and lock boundary

- [x] Add typed `[parallel]` (`jobs`, `workers`) to `polyorch.toml` config
  model/parser/schema; reject unknown keys, wrong types and out-of-range values
  with existing config diagnostics; add `crates/polyorch-config/tests/parallel_config.rs`
  and negative fixture(s) + `tests/negative/config/expected.json` entries.
- [x] Add resolution helper/tests: CLI > `POLYORCH_JOBS`/`POLYORCH_WORKERS` >
  `[parallel]` > `auto`; source tag (`cli|env|config|auto`); invalid values at
  any layer fail (no fallback); `workers <= jobs`; effective CPU resolver
  (affinity/cgroup quota/platform fallback) with injectable test seam and
  1/2/4/8/12/16 CPU table; `crates/polyorch-cli/tests/parallel_policy.rs`.
- [x] Exclude `[parallel]` from resolution config digest in `lockfile.rs` while
  preserving lock freshness for resolution changes; tests
  `parallel_section_does_not_stale_lock` and
  `resolution_config_change_still_stales_lock` use a real execution command
  (`clean target:<id> --locked --json`), not `plan --locked` (PIT-75).
- [x] Update CLI global parser/help (`--jobs` default `auto`, new `--workers`),
  env handling and diagnostic details (`POLYORCH_USAGE_INVALID_ARGUMENT` /
  `POLYORCH_PLATFORM_JOBSERVER_UNAVAILABLE` new registry entry); update
  `schemas/diagnostics.json`, fixtures, generated diagnostics docs and
  `contract_freeze.rs` count through generated tooling.
- [x] Add CLI tests for explicit flags, auto host fake, precedence, invalid
  values/exit 2, `--jobs 1` sequential mode, and config/env source labels.

### T2: Jobserver/token accounting and target scheduling core

- [x] Separate outer worker permits from leaf jobserver tokens in
  `polyorch_core::parallel` / `run.rs`; outer dispatcher must never hold a leaf
  token; add unit test `workers_do_not_consume_leaf_tokens` and CLI/scheduler
  test with fakes proving outer workers and leaf tokens never exceed budget.
- [x] Implement deterministic target action output/resource derivation for
  the v1 adapter×verb allowlist; unknown/non-overlapping outputs fall back to
  exclusive; add fixtures/tests for `cmake`/`cargo`/`process`/custom action
  outputs and conflict/glob/nesting/exclusive cases.
- [x] Define/implement adapter capability mapping (`jobserver`, `fixed`,
  `exclusive`) and jobserver env propagation without explicit per-child
  parallel levels; unit test env has no `CMAKE_BUILD_PARALLEL_LEVEL`/`CARGO_BUILD_JOBS`
  when jobserver mode active.
- [x] Implement fallback policy from "Fallback Policy": jobs=1 sequential;
  jobs>1 FIFO creation failure -> exit 2 `POLYORCH_PLATFORM_JOBSERVER_UNAVAILABLE`;
  unsupported tool -> exclusive-fixed explicit level; non-cooperative adapter
  exclusive; add tests for each and ensure no silent default-parallelism path.
- [x] Preserve conflict serialization, fail-fast/`--keep-going`, cancellation,
  process-tree cleanup, per-node logs/results; add tests for token return on
  error/cancel, no deadlock/timeout, bundle plans sequential, install/deploy
  serialized, task CPU token reservation.

### T3: Adapter integration and real tool behavior

- [x] Update CMake adapter build/invoke path (generator/tool jobserver probe,
  no explicit `--parallel`/`CMAKE_BUILD_PARALLEL_LEVEL` under shared FIFO,
  exclusive-fixed fallback with explicit level when probe fails) and Cargo
  adapter env/path (jobserver probe, no `CARGO_BUILD_JOBS` under shared FIFO,
  exclusive-fixed fallback when unsupported); preserve existing adapter
  contract tests.
- [x] Create `scripts/ci/test-parallel-real.sh` with tri-state PASS/FAIL/
  BLOCKED, `--require-all`, `--self-test`, tool version prerequisites, and
  concurrency observer wrappers; add `scripts/ci/parallel-tools/pixi.toml` +
  `pixi.lock` (pinned cmake/ninja/make/compiler); update `scripts/ci/README.md`.
- [x] Add script self-test to `scripts/ci/lanes/integration.manifest`; add
  `parallel-build-real-nightly` job to `.github/workflows/nightly.yml` using
  pinned actions/Pixi and `bash scripts/ci/test-parallel-real.sh all --require-all`;
  update `scripts/ci/check-ci-workflows.py` and its self-test to enforce that
  registration.
- [x] Real smoke asserts both upper and lower concurrency bounds (single-target
  multi-core, two-target overlap, shared pool <= budget, workers=1 outer cap,
  jobs=1 single leaf, Cargo units, missing/old tool BLOCKED/fallback); never
  use fake-only tests to claim real tool participation.
- [x] Update adapter/CLI documentation for eligibility table, jobserver modes,
  version prerequisites and fallback boundaries.

### T4: Memory admission guard

- [x] **Pre-T4 decision gate closed (D101 addendum 2, 2026-12-29):** implement
  confirmed reserve `max(512 MiB, floor(total / 3))`, Linux `/proc/meminfo`
  `MemTotal`/`MemAvailable` probe, and `memoryGuard=unavailable` CPU-only
  behavior on macOS/Windows; record probe details in evidence.
- [x] Implement best-effort available-memory probe with injectable test seam,
  reserve policy and unavailable-memory fallback (`memoryGuard=unavailable`);
  add Linux parser/fake-probe unit tests.
- [x] Gate launching new outer nodes on available memory >= reserve; wait with
  cancellation/refresh support and rate-limited structured wait reason (no
  busy-spin/log spam); keep already-running work untouched; never put memory
  values in lock/planDigest; expose `memoryGuard` in runtime observations.
- [x] Add tests for guard waiting, release, cancellation, unavailable probe,
  event/log rate limit and no false claim of protection; record exact
  default/probe details in evidence before acceptance.

### T5: CLI display, events/provenance and query schema

- [x] Add deterministic `parallel` policy/source fields to `plan`/query
  outputs (`schemas/query.schema.json` additive update, fixtures/goldens
  refreshed via scripts, `schemas/query.schema.json` unknown-field tolerance
  tests) without host values in `planDigest`.
- [x] Add resolved runtime observation fields to human pre-run summary,
  `runStarted`/provenance (`schemas/events.schema.json`,
  `schemas/provenance.schema.json` additive updates), including
  jobs/workers/source/effective CPU count/memory reserve/guard state; update
  fixtures, `tests/golden/schema-freeze.json`, `contract_freeze.rs` and docs.
- [x] Add CLI validation/display tests: explicit flags, auto host fake,
  precedence, errors/exit 2, `--dry-run` vs run summary separation, planDigest
  stability across simulated CPU counts, policy-only plan JSON.

### T6: TUI display and session-only operations

- [x] Add responsive compact parallel status line and Details explanation
  block; render source/budget/CPU/memory guard/target mode from shared
  resolved data; update width/truncation and Details snapshots in
  `crates/polyorch-cli/src/tui_fullscreen/tests.rs`.
- [x] Register Action Palette `Parallel settings` in
  `crates/polyorch-cli/src/tui_action.rs` (44 -> 45 actions; no new
  single-letter shortcut): modal jobs/workers inputs, resolved preview,
  validation errors, reset-to-inherited, Esc cancel; update action registry
  test expected ids/count and `crates/polyorch-cli/tests/tui_exec.rs`
  `Actions (44/44)` -> `Actions (45/45)` / `(1/45)` / `(0/45)` assertions.
- [x] Add modal/display unit tests in `tui_fullscreen/tests.rs` (status,
  Details, narrow width, modal preview/invalid/Esc/reset) and PTY tests in
  `tui_exec.rs` (`tty_fullscreen_parallel_settings_cancel_no_write_and_worker_flags`
  or equivalent): assert modal apply passes `--jobs/--workers` to spawned
  worker argv, Esc/cancel leaves config bytes/hash unchanged, invalid input
  stays modal, restarting TUI drops session override, no `polyorch.toml`
  write occurs, source shows `session`, runtime shows active workers/memory
  wait reason.
- [x] Add Details/status source/guard wait assertions without fabricated token
  counts; update TUI help text and golden snapshots.

### T7: Docs, evidence, negative proofs and gates

- [x] Update `docs/architecture.md`, `docs/modules/01-contract.md`,
  `docs/modules/05-surface-inventory.md`, `docs/derived/cli.md`,
  `docs/derived/adapters.md`, relevant tutorials/READMEs and
  `docs/plans/README.md` status; include the adapter×verb eligibility table
  and fallback policy.
- [x] Update `scripts/ci/check-ci-workflows.py` + self-test for nightly/self-test
  registration; update `scripts/ci/README.md`, `scripts/ci/lanes/integration.manifest`
  and `.github/workflows/nightly.yml`; keep pinned action SHAs and
  `scripts/ci/check-ci-workflows.py` gate green.
- [x] Add `docs/governance/parallel-build-evidence.md` with baseline, exact
  commands/results, tool versions, concurrency traces/maxima, deterministic
  goldens, pre-T4 decision and honest limits; keep `CONTEXT-BUDGET.md` fresh
  and memory budgets satisfied.
- [x] Execute full N110-N127 independent mutation campaign (observed subset recorded in evidence) with planted mutations, exact commands,
  expected failures and restore steps; record in evidence; run full gate chain.

## Test, Acceptance and Gate Matrix

| Ruling / area | Required automated tests and acceptance | Negative proof |
|---|---|---|
| 1 default auto 2/3 | effective CPU resolver tests (affinity/cgroup/fake); 1/2/4/8/12/16 CPU table; default CLI help/TUI display; explicit override; formula uses `max(1, floor(cpus * 2/3))`; unit tests in `parallel_policy`/`parallel_config` | N110 |
| 2 CLI semantics + lower bounds | CLI/env/config precedence; `workers <= jobs`; workers do not hold leaf tokens; `--jobs 4 --workers 1` single target leaf max >=2 and <=4; two targets `--workers 2 --jobs 4` leaf max <=4 and target-dir overlap reaches 2; `--jobs 1` leaf max ==1; `--workers 1 --jobs 4` target overlap ==1 while leaf max >1; `--jobs 2 --workers 2` leaf max <=2; Cargo units max <=2 and >=2 for `--jobs 2`; conflict/exclusive/fail-fast/keep-going/cancel regressions; scheduler tests in `parallel_scheduler` | N111, N115, N116, N117 |
| 3 config/lock | schema/parser accept `[parallel]`; changing `[parallel]` leaves lock fresh via real `clean ... --locked --json`; changing resolution config still stales lock with `POLYORCH_LOCK_INPUT_DIGEST_MISMATCH`; release guard tracking unaffected; docs example validation; generated golden/schema checks | N113, N114 |
| 4 memory guard | fake probe admission wait/release/cancel/unavailable; Linux `/proc/meminfo` `MemTotal`/`MemAvailable` parsing; reserve `max(512 MiB, floor(total/3))`; macOS/Windows `memoryGuard=unavailable` CPU-only; no busy-spin/log spam; real host smoke records guard state; runtime provenance includes observation; no memory in lock | N119 |
| 5 config/env surface | only jobs/workers fields; unknown config keys/wrong types rejected; env precedence; invalid values reject without fallback; per-target override absence documented/deferred; negative config fixtures + expected.json | N112 |
| 6 CLI display | plan policy-only and stable across fake CPU counts; run summary/events/provenance resolved values/source; planDigest no host diff; exit 2 diagnostics; query/events/provenance schema tests + unknown-field tolerance + `tests/golden/schema-freeze.json` + `contract_freeze` counts | N122, N123 |
| 7 TUI display | unit/PTY tests for compact status/narrow fallback, Details fields/source/memory state, active workers/wait reason; `tui_fullscreen/tests.rs` snapshots; no fake token counts; source `session/cli/env/config/auto` | N120 |
| 8 TUI control | Action Palette action registered (44 -> 45); modal preview/validation/reset/Esc cancel; PTY worker argv contains session `--jobs/--workers`; no config bytes/hash change; restart loses session override; `Actions (45/45)` strings updated; source `session` | N121 |
| adapter x verb eligibility + bundle/install/deploy | allowlist tests: only `cmake` configure/build/pack and `cargo` build/pack can be jobserver-shared when outputs derived; `test/run/clean/install/deploy` exclusive-fixed; process/language exclusive-fixed; unknown outputs exclusive; bundle plans stay sequential; install/deploy serialized | N118, N126c |
| fallback policy | FIFO create failure with jobs>1 -> exit 2 `POLYORCH_PLATFORM_JOBSERVER_UNAVAILABLE`; jobs=1 okay; unsupported tool -> exclusive-fixed recorded; non-cooperative adapter exclusive; no silent oversubscription | N126a, N126b, N126c |
| real-tool / CI gate registration | `scripts/ci/test-parallel-real.sh --self-test` in integration manifest; `parallel-build-real-nightly` in nightly with pinned tools and `all --require-all`; `check-ci-workflows.py` + self-test enforce registration; real smoke asserts upper+lower bounds and tool versions; local missing tool BLOCKED never PASS | N124, N127 |
| full repository gates | `cargo test --workspace --locked`, clippy, fmt, fixture/schema/diagnostic/doc-example/tests-layout checks, `bash scripts/check.sh --strict`, relevant lanes | N127 |

### Negative Proofs N110-N127 (executable mutation -> red -> restore -> green)

| # | Planted mutation (file/code) | Exact red check command | Expected red | Restore / green |
|---|---|---|---|---|
| N110 | Change `auto` formula in T1 resolver/tests (e.g. return `1` or accept `0`/`>256`) | `cargo test -p polyorch-cli --locked --test parallel_policy auto_default_and_validation` | assertion/exit-2 validation test fails | restore -> test PASS |
| N111 | Ignore CLI/env precedence or remove `workers > jobs` check in T1 resolver/CLI | `cargo test -p polyorch-cli --locked --test parallel_policy precedence_and_workers_validation` | precedence/validation test fails | restore -> PASS |
| N112 | Remove unknown-key/type validation in T1 config or accept malformed env | `cargo test -p polyorch-config --locked --test parallel_config invalid_parallel_keys_rejected`; `cargo test -p polyorch-cli --locked --test parallel_policy invalid_env_rejected` | parser/env tests fail | restore -> PASS |
| N113 | Include `[parallel]` in resolution config digest in `lockfile.rs` | `cargo test -p polyorch-cli --locked --test parallel_policy parallel_section_does_not_stale_lock` (runs `clean target:<fixture> --locked --json`) | test fails because `[parallel]` edit returns rc2 lock mismatch | restore -> rc0/PASS |
| N114 | Exclude resolution-affecting config from digest in `lockfile.rs` | `cargo test -p polyorch-cli --locked --test parallel_policy resolution_config_change_still_stales_lock` (edits resolution field, runs `clean ... --locked --json`) | test fails because stale lock is accepted rc0 | restore -> rc2 `POLYORCH_LOCK_INPUT_DIGEST_MISMATCH` |
| N115 | Make outer worker acquire a leaf FIFO token in `parallel.rs` or keep token held during node | `cargo test -p polyorch-core --locked parallel::tests::workers_do_not_consume_leaf_tokens`; `cargo test -p polyorch-cli --locked --test parallel_scheduler workers_do_not_hold_leaf_tokens` | token-starvation/concurrency test fails or times out | restore -> PASS |
| N116 | Re-add explicit `CMAKE_BUILD_PARALLEL_LEVEL=N`/`CARGO_BUILD_JOBS=N` under shared FIFO in env builder | `cargo test -p polyorch-cli --locked --test parallel_scheduler jobserver_env_omits_explicit_parallel_levels`; `bash scripts/ci/test-parallel-real.sh ninja-cmake --require-all` | env unit test fails; real smoke observer records max > budget or missing FIFO use | restore -> PASS |
| N117 | Ignore target output/resource conflict in `parallel.rs`/eligibility helper | `cargo test -p polyorch-cli --locked --test parallel_scheduler target_output_conflicts_serialize` | conflicting targets overlap test fails | restore -> PASS |
| N118 | Mark process/language adapter jobserver/bounded in capability mapping | `cargo test -p polyorch-cli --locked --test parallel_scheduler non_cooperative_adapters_exclusive_fixed_fallback` | fallback test fails (concurrent non-cooperative reported/attempted) | restore -> PASS |
| N119 | Bypass memory admission guard in scheduler (always launch despite low-memory fake probe) | `cargo test -p polyorch-cli --locked --test parallel_scheduler memory_guard_waits_and_releases` with fake low-memory probe | launch-before-release assertion fails | restore -> PASS |
| N120 | Remove TUI status/Details parallel renderer or wrong source label in `tui_fullscreen.rs` | `cargo test -p polyorch-cli --locked --bin polyorch parallel_status_and_details_render`; `cargo test -p polyorch-cli --locked --test tui_exec tty_fullscreen_parallel_status_and_narrow_fallback` | unit/PTY test fails | restore -> PASS |
| N121 | Modal writes `polyorch.toml`/applies on Esc or omits worker flags in `tui_exec.rs` | `cargo test -p polyorch-cli --locked --bin polyorch parallel_settings_modal_cancel_reset_and_errors`; `cargo test -p polyorch-cli --locked --test tui_exec tty_fullscreen_parallel_settings_cancel_no_write_and_worker_flags` | config bytes changed or worker argv missing flags / canceled override applied -> test fails | restore -> config hash unchanged, args contain flags, PASS |
| N122 | Put host CPU-derived value into `planDigest` in CLI plan builder | `cargo test -p polyorch-cli --locked --test parallel_policy plan_policy_only_and_digest_stable_across_fake_cpus` | digest differs across fake CPU values -> fails | restore -> digest stable/PASS |
| N123 | Remove `parallel` field from query/events/provenance schema or mismatch fixture/golden | `cargo test -p polyorch-config --locked --test contract_freeze`; `python3 scripts/ci/validate-schemas.py`; `python3 scripts/ci/check-schema-golden.py`; `python3 scripts/ci/check-diagnostics.py`; `python3 scripts/ci/check-doc-examples.py` | at least one gate exits non-zero with contract/schema/golden/diagnostic error | restore + refresh only via generated tooling -> all PASS |
| N124 | Disable FIFO jobserver env propagation in product path (`run.rs` or adapter env builder) | `bash scripts/ci/test-parallel-real.sh all --require-all` | observer records leaf max > budget or missing jobserver participation -> script FAIL | restore -> PASS (record tool versions/trace) |
| N125 | Skip jobserver token release on error/cancel in `parallel.rs` | `cargo test -p polyorch-core --locked parallel::tests::jobserver_tokens_released_on_error_and_cancel`; `cargo test -p polyorch-cli --locked --test parallel_scheduler cancel_returns_tokens_without_deadlock` | token count assertion fails or test times out | restore -> PASS |
| N126a | Make FIFO creation failure silently continue with jobs>1 instead of exit 2 `POLYORCH_PLATFORM_JOBSERVER_UNAVAILABLE` | `cargo test -p polyorch-cli --locked --test parallel_scheduler jobserver_create_failure_fails_closed` | start-without-diagnostic test fails | restore -> PASS |
| N126b | Treat unsupported CMake/Cargo tool/version as jobserver-shared instead of exclusive-fixed fallback | `cargo test -p polyorch-cli --locked --test parallel_scheduler unsupported_tool_falls_back_exclusive_fixed` | fallback/mode/diagnostic assertion fails | restore -> PASS |
| N126c | Mark non-cooperative adapter or `exec` task bounded/jobserver-shared | `cargo test -p polyorch-cli --locked --test parallel_scheduler non_cooperative_adapters_exclusive_fixed_fallback`; `bash scripts/ci/test-parallel-real.sh --self-test` | concurrency/fallback test fails or self-test catches missing-tool-as-PASS | restore -> PASS |
| N127 | Remove `test-parallel-real.sh --self-test` from integration manifest or weaken nightly/self-test missing-tool policy | `python3 scripts/ci/check-ci-workflows.py`; `bash scripts/ci/test-parallel-real.sh --self-test` | ci-workflows gate fails on missing self-test/nightly registration; or self-test fails on planted BLOCKED-as-PASS policy | restore -> both PASS |

## Verification Gates (when implementation lands)

- `cargo test --workspace --locked`
- `cargo clippy --workspace --all-targets --locked -- -D warnings`
- `cargo fmt --all -- --check`
- `python3 scripts/ci/validate-schemas.py --self-test && python3 scripts/ci/validate-schemas.py`
- `python3 scripts/ci/check-schema-golden.py --self-test && python3 scripts/ci/check-schema-golden.py`
- `python3 scripts/ci/check-diagnostics.py --self-test && python3 scripts/ci/check-diagnostics.py`
- `python3 scripts/ci/check-doc-examples.py --self-test && python3 scripts/ci/check-doc-examples.py`
- `python3 scripts/ci/check-tests-layout.py --self-test && python3 scripts/ci/check-tests-layout.py`
- `python3 scripts/ci/check-ci-workflows.py --self-test && python3 scripts/ci/check-ci-workflows.py`
- `bash scripts/ci/test-parallel-real.sh --self-test` (integration lane)
- local Linux x64 real smoke with pinned tools: `bash scripts/ci/test-parallel-real.sh all --require-all`
  (nightly job `parallel-build-real-nightly` runs the same command)
- `bash scripts/check.sh --strict` (38 governance legs; no new leg added)
- `bash scripts/ci/run-lane.sh fast` and `bash scripts/ci/run-lane.sh integration`
  (plus other relevant lanes; record honest BLOCKED for missing tools)
- record results, tool versions, concurrency maxima/traces and evidence under
  `docs/governance/parallel-build-evidence.md`

## Prior Art and Sources

External facts were checked on 2026-12-29 through live web search; full primary
pages should be re-opened during implementation verification.

- catkin_tools build docs: `-p/--parallel-packages`, `-j/--jobs` distributed
  through an internal jobserver; fallback per-package `-jN -lN`; `-l` load
  average. https://catkin-tools.readthedocs.io/en/latest/verbs/catkin_build.html
  (accessed 2026-12-29, search excerpt).
- colcon executor arguments: parallel executor default and
  `--parallel-workers`; package-layer workers do not bound inner Make/CMake
  parallelism. https://colcon.readthedocs.io/en/latest/reference/executor-arguments.html
  (accessed 2026-12-29, search excerpt); issue context:
  https://github.com/colcon/colcon-parallel-executor/issues/36.
- GNU Make jobserver and load-average docs:
  https://www.gnu.org/software/make/manual/html_node/Job-Slots.html and
  https://www.gnu.org/software/make/manual/html_node/Parallel.html
  (accessed 2026-12-29, search excerpts); GNU Make 4.4 FIFO jobserver support
  noted in Ninja manual.
- Ninja manual: GNU jobserver client in 1.13+ requires no explicit `-j` and a
  valid FIFO `MAKEFLAGS`; pools limit heavy rule concurrency.
  https://ninja-build.org/manual.html (accessed 2026-12-29, search excerpt).
- CMake `--build --parallel` and `CMAKE_BUILD_PARALLEL_LEVEL`:
  https://cmake.org/cmake/help/latest/envvar/CMAKE_BUILD_PARALLEL_LEVEL.html
  (accessed 2026-12-29, search excerpt).
- Cargo `build.jobs`, `CARGO_BUILD_JOBS`, and jobserver integration:
  https://doc.rust-lang.org/cargo/reference/config.html and
  https://doc.rust-lang.org/cargo/reference/build-scripts.html
  (accessed 2026-12-29, search excerpts); rustc jobserver:
  https://doc.rust-lang.org/rustc/jobserver.html.
- Bazel command-line resource flags (`--jobs`, `--local_cpu_resources`,
  `--local_ram_resources`): https://bazel.build/reference/command-line-reference
  (accessed 2026-12-29, search excerpt).
- Nx `--parallel` and percentage/env behavior:
  https://nx.dev/recipes/running-tasks/run-tasks-in-parallel
  (accessed 2026-12-29, search excerpt).
- Local repo anchors: `docs/architecture.md:388-425` (CLI/determinism and
  scheduler contract), `docs/modules/01-contract.md:173-176`,
  `crates/polyorch-core/src/parallel.rs`, `crates/polyorch-core/src/scheduler.rs`,
  `crates/polyorch-cli/src/run.rs`, `crates/polyorch-cli/src/lockfile.rs`,
  `crates/polyorch-adapters/src/cmake.rs`, `crates/polyorch-cli/src/tui*.rs`,
  `.github/workflows/nightly.yml`, `scripts/ci/lanes/integration.manifest`,
  `scripts/ci/check-ci-workflows.py`, and `.agents/memorys/decisions.md` D101 +
  D101 addendum 1.

## Open Items / Deferred Scope

- **Pre-T4 decision gate closed 2026-12-29 (D101 addendum 2, user-adjudicated
  1/1 A):** reserve default is `max(512 MiB, floor(total / 3))`; Linux reads
  `/proc/meminfo` `MemTotal`/`MemAvailable`; macOS/Windows v1 report
  `memoryGuard=unavailable` and run CPU-only. T4 proceeds with these constants;
  platform probes beyond Linux remain v2 scope.
- Per-target/action fixed `jobs` override remains deferred until measured
  demand; current model exposes `exclusive` plus global `--jobs`/`--workers`.
- cgroup v2 hard CPU/memory enforcement and per-action CPU/RAM resource
  weights/ledger remain deferred (D101 ruling 4); no fake memory estimates in
  v1.
- Bundle nodes remain sequential in this slice; tests must prove sequential
  behavior; explicit parallel bundle staging needs a separate ownership ruling.
- Remote/distributed execution, remote caching, and cross-platform FIFO
  jobserver transports are out of scope; Linux x64 is the first validation
  platform and other platforms use conservative fallback/report honest limits.
- TUI memory reserve/settings beyond jobs/workers (for example memory reserve
  editing) and persistent TUI writes to `polyorch.toml` are not part of v1;
  future changes require new user adjudication.
- Real-tool smoke environment fixture `scripts/ci/parallel-tools/pixi.toml` +
  `pixi.lock` must be generated/pinned through standard tooling (never
  hand-edit lockfile); missing/old tools are BLOCKED locally and fail nightly
  `--require-all`.
