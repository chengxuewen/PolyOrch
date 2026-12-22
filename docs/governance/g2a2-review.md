# G2a2 Gate Review Record

Date: 2026-12-22
Range: `c258dc3..8b26f1a` on branch `next` (Phase 2a-2 T2A2-1..T2A2-9 / G2a2).

Round 1 fresh-context review found six Blocking findings:

1. Parallel fail-fast dropped completed sibling results from events/counts/provenance
   because the reporting loop broke on first failure despite precomputed results.
2. Fail-fast did not cancel running siblings/process trees; scheduler only skipped
   unstarted work and CLI used an unused cancel flag.
3. `TokenPool`/GNU Make FIFO jobserver were isolated unit-tested dead code, not wired into
   scheduling, env export, or adapters/tasks.
4. DependencyProvider `Prefix`/`ToolchainFile` contributions (notably Conan toolchain/
   prefix) were discarded; docs overclaimed adapter handoff.
5. Managed tool store was not connected to provider tool resolution while docs claimed
   cached executables were re-verified before use and lock managed-source selection.
6. MCP `polyorch_doctor` spawned tool version probes with inherited ambient environment,
   contradicting the "never spawns subprocesses" contract.

All six were remediated in `8b26f1a`:

- reporting loop processes all precomputed outcomes; regression test verifies completed
  sibling event/counts/provenance for plan-ordered fail-first/node-success pair;
- `TASK_CANCEL` run flag wired through command/script cancellation and scheduler failure
  propagation; test verifies slow sibling is cancelled promptly without output;
- core `run_parallel_with_jobserver` acquires/returns TokenPool + FIFO jobserver tokens per
  worker; CLI creates private FIFO under runDir and exports `MAKEFLAGS`/`CARGO_BUILD_JOBS`/
  `CMAKE_BUILD_PARALLEL_LEVEL` to tasks/adapters; core/CLI tests verify hold/release, env,
  and FIFO cleanup;
- dependency contributions merged into `CMAKE_TOOLCHAIN_FILE` and sorted
  `CMAKE_PREFIX_PATH`/env; Conan CLI test observes both env variables;
- docs now scope Phase 2a-2 managed cache as explicit CLI surface with offline digest
  verification and host-PATH providers, removing before-use/auto-selection overclaims;
- MCP forces `no_subprocess_probes`, doctor version probes gated, canary `pixi` test asserts
  no spawn/marker.

Optional items also addressed: Conda environment name rejects `.`/`..`/`:`; attestation
verifier enforces in-toto Statement v1 + SLSA provenance v1 and passes `--predicate-type`;
wrapper print fallback fails closed without Python; outline/docs updated.

Round 2 re-review confirmed all six Blocking findings resolved, no new Blocking findings,
and verified targeted commands including fmt/clippy/tests, `check.sh --strict` (38 legs),
schema/diagnostic/doc/protocol gates, attestation self-tests/wrapper tests, and CLI repros.
Remaining non-blocking notes recorded: fail-fast terminal status precedence when a sibling
is cancelled, real Make 4.4/Ninja inner jobserver child semantics beyond fake client tests,
Conda environment schema permissiveness, private-cache metadata tamper defense-in-depth,
and verifier direct-CLI missing-argument handling.

Review mode: read-only fresh-context subagent with targeted command verification.
