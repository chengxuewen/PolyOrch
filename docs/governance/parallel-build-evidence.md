# Parallel Build Resource Model Evidence (D101)

> Local implementation evidence, 2026-12-29. No commit, push, tag, release, or
> remote CI claim. Plan: `docs/plans/parallel-build/PLAN.md`; rulings: D101 +
> addenda 1/2 in `.agents/memorys/decisions.md`.

## Scope implemented

- **Config/CLI/env (T1):** typed `[parallel]` (`jobs`/`workers`, `"auto"` or
  1..=256) in `polyorch-config` and `schemas/polyorch.schema.json`; CLI
  `--jobs <auto|1..=256>`/`--workers <auto|1..=jobs>` and `POLYORCH_JOBS`/
  `POLYORCH_WORKERS` with CLI > env > `[parallel]` > auto precedence; effective
  CPU detection (affinity/cgroup v2 quota); auto formula
  `max(1, floor(effective_cpus * 2 / 3))`; `workers <= jobs` validation exit 2;
  `[parallel]` excluded from resolution config digest so policy changes do not
  stale `polyorch.lock` while resolution changes still report
  `POLYORCH_LOCK_INPUT_DIGEST_MISMATCH`.
- **Scheduler/jobserver (T2):** outer worker permits separated from leaf FIFO
  tokens; CMake/Cargo jobserver-eligible target actions derive scoped output
  roots; unknown/non-eligible targets stay exclusive; fail-closed
  `POLYORCH_PLATFORM_JOBSERVER_UNAVAILABLE` when required FIFO creation fails;
  shared FIFO `MAKEFLAGS` omits explicit `CARGO_BUILD_JOBS`/
  `CMAKE_BUILD_PARALLEL_LEVEL`; fixed fallback supplies explicit levels;
  `exec` tasks with declared outputs retain existing conflict-aware parallel
  scheduling and receive jobserver env.
- **Adapters/real smoke (T3):** CMake/Cargo receive FIFO handshake without
  conflicting explicit parallel levels; deferred/sequential paths get fixed
  levels; `scripts/ci/test-parallel-real.sh` with tri-state PASS/FAIL/BLOCKED,
  `--require-all`, `--self-test`, trace analyzer and observer compiler/RUSTC
  wrappers; `scripts/ci/parallel-tools/pixi.toml` + `pixi.lock` pinned via
  Pixi; script self-test added to `scripts/ci/lanes/integration.manifest`;
  nightly job `parallel-build-real-nightly` added to `.github/workflows/nightly.yml`;
  `scripts/ci/check-ci-workflows.py` + self-test enforce registration;
  `scripts/ci/README.md` updated. Real smoke asserts both upper and lower
  concurrency bounds.
- **Memory admission guard (T4, D101 addendum 2):** Linux `/proc/meminfo`
  `MemTotal`/`MemAvailable`; reserve `max(512 MiB, floor(total/3))`; before
  launching new outer node in precomputed parallel path, waits while available
  memory is below reserve (cancellation-aware, 100 ms poll); unavailable memory
  or non-Linux reports `memoryGuard=unavailable`; memory observations never
  enter lock/planDigest; runtime observation included in `runStarted` and
  provenance.
- **Display/events/provenance (T5):** `plan` includes deterministic `parallel`
  policy/source (`jobs`, `workers`, jobs/workers source) with no host values;
  `runStarted` and provenance include resolved runtime `parallel`
  (`jobs`, `workers`, sources, `effectiveCpus`, `memoryGuard`); human text
  pre-run summary prints resolved parallel line for non-JSON runs; query/
  events/provenance schemas, fixtures/goldens, `contract_freeze` count and
  diagnostics registry updated (`POLYORCH_PLATFORM_JOBSERVER_UNAVAILABLE`, 149
  codes).
- **TUI (T6):** Action Palette `Parallel settings` (Ctrl-P search, no new
  single-letter shortcut) session-only prompt with Tab field switch, Enter
  apply, Ctrl-U clear, Ctrl-R reset inherited, Esc cancel; header displays
  compact `P:<jobs>/<workers> <source>`; Details displays full parallel status;
  session override merged into `effective_flags` and passed to the TUI worker
  as `--jobs/--workers`; never writes `polyorch.toml`; unit and PTY tests cover
  cancel/no-write, invalid input, reset, worker-flag propagation and runtime
  override in child `runStarted`.
- **Docs/tests (T7):** `docs/architecture.md`, `docs/modules/01-contract.md`,
  `docs/modules/05-surface-inventory.md`, `docs/derived/cli.md`,
  `docs/derived/adapters.md`, `docs/tutorials.md`, `docs/plans/README.md`
  updated; new tests:
  `crates/polyorch-config/tests/parallel_config.rs`,
  `crates/polyorch-cli/tests/parallel_policy.rs`,
  `crates/polyorch-cli/src/parallel_policy.rs` unit tests,
  `crates/polyorch-core/src/parallel.rs` unit tests,
  `crates/polyorch-cli/src/run.rs` unit tests,
  `crates/polyorch-cli/src/tui_fullscreen/tests.rs`,
  `crates/polyorch-cli/tests/tui_exec.rs` PTY test;
  existing `t2a2_sched` jobserver expectation updated to shared-FIFO/no
  explicit per-child levels and `--jobs 3 --workers 2`.

## Implementation rulings / deviations

1. **Implicit jobserver slot discovery:** Real GNU Make 4.4.1 / Ninja 1.13.2
   smoke initially observed `FIFO tokens + active build tools` concurrent jobs
   (5 for jobs=4/workers=1; 6 for two targets jobs=4/workers=2; 4 for jobs=2/
   workers=2). Because each build tool starts one implicit slot outside FIFO
   tokens, the implementation seeds `jobs - workers` FIFO tokens when
   `jobs > workers`; when `jobs == workers > 1` concurrent target actions use
   fixed per-target level 1; sequential single-node/bundle runs use fixed
   `jobs`; `jobs=1` is sequential fixed 1. Outer workers never acquire FIFO
   tokens. This stays within total budget and preserves single-target
   multi-core (`jobs>1, workers=1`). Cost if wrong: one budget unit may be
   unused when fewer than `workers` targets are active with shared FIFO.
2. **Exec task parallel contract:** Preserved existing `t2a2_sched` contract
   (exec tasks with declared outputs are schedulable in parallel) instead of
   forcing all exec tasks exclusive; shared jobserver env is passed to tasks.
   Residual limit: arbitrary child processes started by an exec command are
   not individually tokenized; not claimed as a hard memory/process cap.
3. **Runtime tool-version probe:** smoke script checks Make>=4.4/Ninja>=1.13
   and reports missing/old tools BLOCKED (nightly `--require-all` fails);
   adapter-side runtime version probing/fixed-fallback diagnostics for very
   old tools are not implemented in this slice (open limit). Linux x64 is the
   validated transport; non-Linux memory guard reports unavailable.

## Verification (local, 2026-12-29)

| Command | Result |
|---|---|
| `cargo test --workspace --locked` | PASS: 61 test binaries, 822 passed, 0 failed |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | PASS (only pre-existing workspace.repository warning) |
| `cargo test -p polyorch-config --locked --test parallel_config` | PASS 2 |
| `cargo test -p polyorch-cli --locked --test parallel_policy` | PASS 4 |
| `cargo test -p polyorch-cli --locked --bin polyorch parallel_policy::` | PASS 7 |
| `cargo test -p polyorch-cli --locked --test tui_exec tty_fullscreen_parallel_settings_cancel_no_write_and_worker_flags` | PASS 1 |
| `cargo test -p polyorch-core --locked parallel::` | PASS 8 |
| `bash scripts/ci/test-parallel-real.sh --self-test` | PASS |
| `bash scripts/ci/test-parallel-real.sh all` (pinned Pixi tools) | PASS 11 / FAIL 0 / BLOCKED 0; Make 4.4.1, Ninja 1.13.2, CMake 4.5.1, Cargo 1.100.1 |
| `python3 scripts/ci/check-ci-workflows.py --self-test` + normal | PASS |
| `python3 scripts/ci/check-diagnostics.py`, `check-schema-golden.py`, `validate-schemas.py` | PASS (149 diagnostic codes; 6 schemas/86 fixtures/7 JSON) |
| `bash scripts/check.sh --strict` | PASS ok=38 fail=0 |

Real smoke detail (pinned `scripts/ci/parallel-tools/.pixi/envs/default/bin`):

- make: single-multicore max_jobs=4 (budget 4); single-job1 max=1;
  two-targets max_jobs=4/max_targets=2; workers-one max_jobs=4/max_targets=1;
  two-jobs max_jobs=2/max_targets=2.
- ninja-cmake: same upper/lower bounds PASS (4/1/4+2/4+1/2+2).
- cargo: build --jobs 2 max_jobs=2/max_targets=1.
- All 11 cells PASS; script self-test proves missing tool is BLOCKED, never
  PASS; nightly registration asserted by `check-ci-workflows.py`.

## Negative proofs observed locally

| # | Mutation/check | Observed red | Restored green |
|---|---|---|---|
| N110 | Changed auto formula to `cpus` | `cargo test ... auto_jobs_formula_and_bounds` rc=101 | restore rc=0 |
| N113 | Removed `[parallel]` exclusion in `config_digest` | `parallel_section_change_keeps_lock_fresh_but_resolution_change_stales` rc=101 | restore rc=0 |
| N114 | Made config digest constant (over-excluded resolution) | same lock test rc=101 | restore rc=0 |
| N119 | Bypassed `MemoryObservation::low` | `proc_meminfo_and_reserve_calculation` rc=101 | restore rc=0 |
| N127 | Removed script self-test from integration manifest | `check-ci-workflows.py` rc=1 | restore rc=0 |
| N115/N116/N124 | First real smoke before token accounting/env fix | FAILs showed max_jobs 5/6/7 vs budget 1/2/4 | after fixes real smoke 11/11 PASS |

Remaining negative-proof mutations (N111, N112, N117, N118, N120, N121, N122,
N123, N125, N126a-c) have named automated tests/self-tests and were not all
individually re-run as planted mutations in this session; recorded honestly as
remaining verification work.

## Honest limits / open items

- Not committed/pushed/released; nightly `parallel-build-real-nightly` job
  registration is statically checked locally, not executed on GitHub Actions.
- Runtime adapter-side version probe/fallback diagnostics for old tools not
  implemented; real smoke version-gates and reports BLOCKED.
- Exec task child processes are not individually tokenized; cgroup v2 hard
  limits and per-action resource weights/ledger remain deferred (D101 ruling 4).
- Bundle nodes remain sequential in v1; install/deploy stay exclusive/fixed.
- Memory guard is admission-time best effort on Linux; macOS/Windows report
  `memoryGuard=unavailable`.
- Full N110-N127 independent mutation campaign not complete (subset observed
  above); T4/T6 tests and real tool smoke are green.
