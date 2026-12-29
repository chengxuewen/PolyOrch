# Target Action Model, TUI State, and Audit Remediation Plan

> Note: `examples/cpp-deps` was later renamed to `examples/dependencies/`; commands below preserve the original path.

> **Status: core action model implemented locally 2026-12-25; TUI action state,
> audit remediation, and example/action follow-ups F1-F5 implemented locally
> 2026-12-27 (see evidence; final N1-N21 negative-proof campaign and blocked
> external smoke remain follow-ups).** This
> is the single consolidated plan for target actions, follow-up TUI action
> state, and expert-panel audit remediation. Design and
> core rulings are in [`./DESIGN.md`](./DESIGN.md); core evidence and honest
> limits are in
> [`../../governance/target-actions-evidence.md`](../../governance/target-actions-evidence.md).
> Existing `examples/dependencies` restructuring and the repeatable install
> lifecycle are tracked together in the merged plan:
> [`../install-lifecycle/PLAN.md`](../install-lifecycle/PLAN.md).
>
> No push, public tag/release, or remote CI claim is made by this plan.

**Goal:** Make target actions composable, observable, capability-aware, and
extensible with controlled JS actions; then close the audit-confirmed P0/P1
correctness defects and give every executed action truthful per-node state
without weakening security or native-tool authority.

**Architecture:** One action graph with declared prerequisites; explicit
`configure` + automatic prerequisite scheduling; `pack` produces complete
SDK/package output; `install`/`deploy` separate local/explicit-external
actions; ownership-scoped `clean`; typed TOML action declarations; controlled
embedded JS process capability; bundle composition; shared action metadata,
event identity (`ref`/`verb`), and safe-fs confinement; TUI per-action state
derived from structured events with a last-run target summary.

**Tech Stack:** existing Rust workspace (`polyorch-core`, `polyorch-config`,
`polyorch-adapters`, `polyorch-providers`, `polyorch-script`, `polyorch-cli`,
`polyorch-lock`), existing `FsRoot`/openat confinement and D96 local-state
helpers, embedded official QuickJS `2026-06-04`; no new dependency planned.

**Spec:** [`./DESIGN.md`](./DESIGN.md).

## Adjudication Results

### 2026-12-25 Core Action Model (user-adjudicated one by one, 11/11)

| # | Decision | Binding ruling |
|---|---|---|
| 1 | JS action extension | Controlled embedded JS action extension (B): explicit capability-gated process API; trusted project code, not OS sandbox |
| 2 | `configure`/prerequisites | Explicit `configure` action + automatic prerequisite resolution (B revised); all actions share one action DAG |
| 3 | `test` | Native authority + prerequisite chain + native report artifact passthrough (A); no core per-case parser now |
| 4 | Capability display | Hybrid display (C): full action area disabled+reason/unknown retry; footer only enabled; `describe` exposes capabilities |
| 5 | `pack` | Upgrade existing `pack` (A): specified output directory; CMake SDK directory, other ecosystems native packages |
| 6 | `install`/`deploy` | Both first-class capability-gated actions (A); local install vs explicit external deploy; deploy rejects `--frozen` |
| 7 | `run` | Standard run contract (A): prerequisites, runtime env, CLI `--` pass-through, exit/cancel/redaction |
| 8 | `clean` | Ownership-scoped independent inverse (A); no provider materialization; preview/confirm; never delete shared/source/user outputs |
| 9 | Config schema | Closed typed TOML `[actions.*]` + target bindings/options (A); validation/lock/frozen digest integration |
| 10 | SDK layout/dependencies | Standard prefix + provider-native export/deploy + independent CMake/pkg-config/relocation validation (A) |
| 11 | Multi-target bundles | Typed `[bundles.*]` composition with merged/isolated/auto layouts, slots, mixed env/toolchain manifest rules (A) |

Full decision text and contracts live in
[`./DESIGN.md`](./DESIGN.md#binding-adjudications-2026-12-25-user-adjudicated-one-by-one).

### 2026-12-27 TUI Action State (user-adjudicated one by one, 4/4)

| # | Decision | Binding ruling |
|---|---|---|
| 1 | State layer | Per-action state keyed by canonical action node ID; TUI only renders, target is a derived/summary view; fix the Configure/Install/Deploy dispatch bug in the same work |
| 2 | Event identity | Keep `taskId` as target/task grouping; add existing `ref`/`verb` to all task-scoped events; state reducer keys by `ref` |
| 3 | Target badge | Show last-run action summary such as `[ok configure]`, `[failed build]`, `[running build]`; not bare `[ok]` or all-actions `partial` |
| 4 | State lifetime/invalidation | Session-memory only; rerunning a prerequisite or changing config/env/toolchain marks dependents `stale`/clears them; exit clears transient state (provenance remains durable history) |

### 2026-12-27 Audit Remediation (user-adjudicated one by one, 6/6)

| # | Decision | Binding ruling |
|---|---|---|
| 1 | First batch scope | Fix all P0 + directly related P1 correctness bugs + regression tests; leave TUI per-action state visualization/invalidation to the TUI state tasks below |
| 2 | Path confinement | Centralize workspace create/copy/delete/rename in core safe-fs helpers (reuse `FsRoot`/state-fs no-follow/fd-relative primitives); no per-site symlink checks |
| 3 | Action metadata | One shared typed action registry/prerequisite source; TUI, `tui_exec`, CLI describe, planner, adapter capability cards, and config cycle validation derive from it; cycles fail after full graph expansion |
| 4 | Deploy semantics | Deploy nodes may only be explicitly requested root actions (not hidden `requires` prerequisites); execution requires `--confirm`; `--frozen` rejects deploy at every entry (plan/dry-run/bundle/TUI) |
| 5 | JS process env/timeout | Keep request API; host allowlist from action `pass_env`/`secrets` is authoritative, request can only select allowed names, allowed values join redaction; `timeoutMs` clamped to action limit |
| 6 | Acceptance/evidence | Every fix gets a red-then-green regression test, missing N2/N3/N4/N7/N9/N10 negative proofs completed, full gates + six lanes pass, docs/evidence/status/golden/release-guard ruling synchronized before completion |

### 2026-12-27 Example/action Follow-up Adjudications (user-adjudicated one by one, 5/5)

| # | Decision | Binding ruling |
|---|---|---|
| 1 | Tutorial CMake SDK completeness | Complete `examples/tutorial/cpp` standard install interface (public header, `install(EXPORT)` package config, relocatable `.pc`, license) and add real pack/install regression coverage; do not relax SDK validation or add a prefix-only pack mode |
| 2 | Install prefix capability/TUI | When no `--prefix` or config prefix exists, disable `install` with a truthful reason in describe/TUI; also add a demo prefix binding to the tutorial example and test it |
| 3 | Cargo clean | Make Cargo `clean` ownership-scoped by safely removing the adapter-owned target dir via core safe-fs; do not require provider env/PATH or invoke Cargo metadata/clean |
| 4 | Prerequisite failure action state | CLI emits explicit `skipped` events for downstream nodes not executed because a prerequisite failed; TUI reduces state from structured events and only falls back for pre-task/start failures |
| 5 | Rust default pack outputs | Report default `cargo package` `.crate` outputs/artifacts in events/provenance when no `--out-dir` is given, excluding scratch dirs; keep explicit `--out-dir` behavior |

Open items recorded from the 2026-12-27 example matrix (not code-fix
adjudications): root dogfood local runs are blocked by D96 legacy
`.pixi/envs/default` state (manual move/regenerate required; never auto-delete);
`examples/cpp-deps` real vcpkg/Conan smoke remains environment/network blocked
(system conan missing, vcpkg install stalled, pixi env not materialized);
release-guard dirty/untracked warnings are expected D97 `dev` provenance behavior
on an uncommitted tree.

## Phase A: Core Action Model Implemented Locally (2026-12-25)

The core action model is implemented locally and tracked in the evidence doc:
action graph/prerequisites, explicit configure, pack/SDK + install/deploy,
ownership-scoped clean, run `--` forwarding, typed action config, JS process
capability, bundles, TUI/query/docs. Verification/limitations and later audit
findings are recorded in
[`../../governance/target-actions-evidence.md`](../../governance/target-actions-evidence.md).
The audit found defects and overclaims in this implementation; they are in
scope of Phase C below rather than silently assumed complete.

**Local implementation status (2026-12-27):** Phase B S1-S4, Phase C R1-R10,
and Phase F F1-F5 landed locally with automated regression tests; latest local
evidence is `cargo test --workspace --locked` 708 passed, `cargo fmt --all --
--check` and clippy clean, `bash scripts/check.sh --strict` ok=38 fail=0, and
all six CI lanes PASS (`docs/governance/target-actions-evidence.md`). Phase
B/C checkboxes remain open only for the pending full N1-N21 negative-proof rerun
recorded as an evidence follow-up; the 2026-12-27 completed-action
selection-highlight regression has its own test and N27 negative proof. Phase F
N22-N26 were observed red then restored green; real example-matrix results and
honestly blocked external smoke are recorded below and in the evidence doc.

## Global Constraints

- Branch `next`; no push/public tag/release or remote CI claim; all tracked
  artifacts English (C4); commits `git commit -s` with C9 shape
  (`type(scope): lowercase imperative`, <=72 chars, body lines <=72).
- Preserve closed static config and strict validation: no free-form metadata,
  raw shell/compiler flags, implicit provider fallback, or secret values in
  TOML.
- Portable lock stays free of host paths/executable/generated-profile digests;
  action scripts/config identity enters lock input digests; `--frozen` performs
  verify-only/no PolyOrch network/install/environment/lock writes and rejects
  deploy; requested actions may run target/JS actions locally with documented
  host/network caveat; `plan`/`--dry-run` never execute.
- Native tools remain authoritative for compile/link/install/export/package
  formats; PolyOrch orchestrates, validates, records provenance, and uses
  confined file operations.
- D96 local-state safety remains intact: `.polyorch` state is untrusted on
  access, uses no-follow confinement and private permissions; legacy/unmarked
  state is never auto-deleted.
- JS process capability is explicit and opt-in; argv-based (no implicit
  shell), clean env, bounded output/redaction, timeout/cancel process-tree
  handling; spawned native tools are host processes and not OS-sandboxed.
- `clean` must never run provider materialization; `deploy` must never be
  implicit; `pack`/`install`/`deploy` must never silently overwrite unrelated
  existing files or destinations.
- No new dependencies without explicit need; no new `#[ignore]`; never weaken
  or delete existing tests to make new tests pass.
- Format only touched Rust files; edit `.agents/` sources and sync generated
  layers; refresh `docs/governance/CONTEXT-BUDGET.md` when docs/memory change.
- Test commands: `cargo test --workspace --locked`,
  `cargo clippy --workspace --all-targets --locked -- -D warnings`,
  `bash scripts/check.sh --strict`,
  `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}`.

## Audit-Confirmed Defects in Remediation Scope

- TUI target-verb coercion (`tui_fullscreen.rs:3852-3879`) and stale
  `EXEC_VERBS` (`tui_exec.rs:22`); TUI deploy never forwards `--confirm`
  (`tui_exec.rs:250-307`).
- Clean/install/pack/bundle symlink/path escapes (`cmake.rs:368-401,404-427,1409-1424`,
  `language.rs:951-965`, `run.rs:545-556,1154-1176`); confirmed `clean` deletes
  outside the workspace through an intermediate symlink.
- JS `request.pass_env` reads ambient host env without allowlist/redaction
  (`polyorch-script/src/lib.rs:574-592`); `timeoutMs` unclamped (`:651-653`).
- Deploy confirmation/frozen guards only inspect command strings
  (`main.rs:3072-3089`, `run.rs:3708-3715`); hidden deploy via `requires`, task
  expansion, bundle, and `--dry-run --frozen` bypasses.
- Adapter default prerequisites hardcoded (`lockfile.rs:2346-2396`), cycle
  validation misses adapter defaults (`polyorch-config/src/lib.rs:2018-2057`),
  planner silently keeps insertion order on cycle (`lockfile.rs:2556-2577`);
  default `pack -> deploy` edge missing; `ProcessAdapter` capability overclaims.
- Pack out_dir vs install staging mismatch (`cmake.rs:942-970,1088-1120`);
  partial SDK output left on incomplete-SDK failure; `plan`/dry-run ignores
  action options (`main.rs:803-890`); `--keep-going` bundle deploy ignores
  failed member prerequisites; clean command/selector mismatch
  (`run.rs:3746-3750`).
- CMake configure cache marker only fingerprints serialized `ctx.env`
  (`cmake.rs:357-365`), not effective target/action/env/toolchain/activation/
  dependency identity; different bindings with identical env text can reuse a
  stale cache and no regression test currently refutes it.
- Task-scoped events/logs lack `ref`/`verb`, causing log overwrites and
  inability to attribute action state (`run.rs:144-198,3079-3106`).
- TUI capability ignores override/custom actions (`main.rs:295-345,651-691`,
  `tui_fullscreen.rs:455-490`); static action IDs hide custom bindings.
- Completed Action rows lost selected-row reverse/bold highlight because
  `Row::Action` replaced `base` with `action_state_style(...)` instead of
  patching `base`; regression fixed locally 2026-12-27 with
  `completed_action_row_keeps_selection_highlight` and negative proof N27.
- TUI UX/interaction defects: `a` key collision between Env activate and Files
  Show all; `i`/`D` dead on ActionGroup/TargetAction selections; action rows
  ignore running/dry-run disabled state; help/footer still describe old five
  verbs and clean-only confirmation; palette lacks Env priority; resize drops
  Clean/Deploy confirmations; selecting disabled action row mutates status.
- Action/SDK completeness gaps: language adapter `pack --out-dir` lacks
  fail-closed non-empty destination checks; JS action `inputs` validated but
  never passed to context/provenance; SDK manifest lacks licenses/provider
  details and `sdk_install_complete` checks filenames rather than relocatable
  metadata; provider-native export hooks are prefix-copy only; process manifest
  `secrets` must be duplicated in binding/declaration; CMake configure failure
  maps to `POLYORCH_ADAPTER_CMAKE_BUILD_FAILED`.
- Release-guard warning/dev behavior (user-approved earlier) lacks formal
  ruling/evidence sync and drops start warnings on provider-phase failure
  (`run.rs:3859-3864,3896-3901`); docs/plans/status/diagnostic naming drift.

## Phase B: TUI Action Execution and State Model (Pending)

**Prerequisite coordination:** R4 (TUI verb dispatch/capability wiring) and R7
(structured event `ref`/`verb` and per-action log attribution) should land
first or in the same slice; S1 consumes those identifiers and must not
reconstruct them from text order.

### Tasks

- [ ] **S1 — Action state reducer:** parse structured TUI child events (using
      `ref`/`verb` from R7); store `Idle/Queued/Running/Ok/Failed/Skipped/
      Cancelled/TimedOut/Stale` by canonical action node ID; correlate
      start/finish/log/diagnostic/artifact events.
      - **Files:** `crates/polyorch-cli/src/tui_fullscreen.rs`, `tui_exec.rs`,
        tests `tui_fullscreen/tests.rs`, `crates/polyorch-cli/tests/tui_exec.rs`.
      - Tests (`tui_fullscreen/tests.rs`, `tui_exec.rs`): transition matrix for
        every state; parallel prerequisite start/finish; skipped/cancelled/
        timed-out mapping; force-cancel stays in TUI and marks cancelled/timedOut;
        event `ref` attribution.
      - Negative proof: N17 (cancelled/skipped mislabeled as failed or status
        not isolated per action), N19 (missing event `ref`/`verb` correlation).
- [ ] **S2 — Action and target rendering:** show per-action state/duration on
      Action rows and selected-action Details; target row shows last-run action
      summary (`[ok configure]`/`[failed build]`/`[running build]`); avoid
      selection-time status writes for disabled rows.
      - **Files:** `crates/polyorch-cli/src/tui_fullscreen.rs`,
        `crates/polyorch-cli/tests/tui_exec.rs`.
      - Tests (`tui_fullscreen/tests.rs`, PTY `tui_exec.rs`): exact target
        summary by last action/failure point; Action row badges/durations;
        selection movement does not overwrite running/completed status; completed
        Action rows keep reverse+bold selection highlight across all non-idle
        states and no-color (`completed_action_row_keeps_selection_highlight`);
        narrow pane wrapping/truncation.
      - Negative proof: N18 (bare `[ok]` target badge or action state not
        rendered), N27 (drop `.patch(base)` from Action row style).
- [ ] **S3 — Invalidation:** mark dependent actions `stale`/clear when a
      prerequisite reruns or config/env/toolchain/session override changes;
      clear transient state on exit; test upstream-rerun and environment-switch
      invalidation.
      - **Files:** `crates/polyorch-cli/src/tui_fullscreen.rs`,
        `crates/polyorch-cli/src/tui_fullscreen/tests.rs`.
      - Tests (`tui_fullscreen/tests.rs`): upstream configure rerun -> build/
        test/pack/run stale; env/toolchain/session override and config refresh
        invalidation; restart/exit clears transient state.
      - Negative proof: N18 (downstream keeps stale green `[ok]`).
- [ ] **S4 — TUI state tests/docs/evidence:** reducer state transition tests,
      PTY action-dispatch assertions, help/footer/confirm consistency, derived
      docs and evidence updates.
      - **Files:** TUI tests, `docs/derived/cli.md`, evidence docs.
      - Tests: PTY full-screen state workflow, help/footer/confirm consistency,
        docs markers; no weakened old TUI tests.
      - Acceptance: run targeted TUI unit/PTY suites, then full workspace gates
        and six lanes; record results in evidence.

### Acceptance

- Action rows show truthful individual state; target summary names the last
  action and result; stale downstream states never remain falsely green after
  prerequisite/config/env changes.
- Cancelled/skipped/timed-out/failed states are distinct and not collapsed into
  `failed`; selection movement does not overwrite running/completed status;
  completed Action rows keep visible selection highlight in every non-idle state.
- TUI and CLI describe action/capability states agree for standard, override,
  and bound custom actions.

## Phase C: Audit Remediation (Pending)

### Tasks

- [ ] **R1 — Core safe-fs helpers:** expose reusable no-follow workspace
      helpers for delete/copy/create/rename and destination validation via
      existing `FsRoot`/state-fs primitives; add parent-symlink, target-symlink,
      escape, and merge/copy tests.
      - **Files:** `crates/polyorch-core/src/{fs.rs,state_fs.rs}` and unit tests.
      - Tests (`polyorch-core/src/fs.rs`, `state_fs.rs` unit tests): parent
        symlink, final symlink, `..` escape, copy/rename confinement, TOCTOU-safe
        fd-relative operations.
      - Negative proof: N7, N14.
- [ ] **R2 — Adopt safe-fs everywhere:** migrate CMake clean/install/pack,
      language clean, bundle staging/destination, and CLI copy helpers; reject
      any symlink component outside owned root; clean up partial pack/bundle
      outputs on failure.
      - **Files:** `crates/polyorch-adapters/src/{cmake.rs,language.rs}`,
        `crates/polyorch-cli/src/run.rs`.
      - Tests (`cmake_adapter.rs`, `language_adapters.rs`, `target_actions.rs`):
        symlinked `.polyorch/build` parent clean rejects without touching
        outside; symlinked install prefix/pack out-dir/bundle destination
        rejects; failed pack/bundle cleans staging/partial output.
      - Negative proof: N7, N14.
- [ ] **R3 — Shared action metadata/registry:** centralize verb list and adapter
      default prerequisites; derive TUI action registry, `tui_exec` verbs, CLI
      describe/plan, `target_action_dependencies`, adapter capability prereqs,
      and process manifest capability; full expanded graph cycle detection
      fails closed; add `pack -> deploy` default where adapter supports deploy.
      - **Files:** `crates/polyorch-config/src/lib.rs`,
        `crates/polyorch-adapters/src/{lib.rs,cmake.rs,process.rs}`,
        `crates/polyorch-cli/src/{main.rs,lockfile.rs,tui_action.rs,tui_fullscreen.rs,tui_exec.rs}`.
      - Tests (`config_parser.rs`, `target_actions.rs`, `tui_fullscreen/tests.rs`,
        `tui_exec.rs`): all eight verbs consistent across entry points; process
        manifest capability matches declared verbs; adapter-default + config
        cycle fails config/plan; default deploy prerequisite edge exists;
        no insertion-order fallback.
      - Negative proof: N1, N13, N20.
- [ ] **R4 — TUI dispatch/deploy/capability/UX wiring:** remove verb-to-`run`
      fallback; support Configure/Install/Deploy in full-screen and line-mode
      TUI; pass `--confirm` for deploy and action option overrides; capabilities
      derive from `describe.actions` including JS overrides/custom actions; fix
      `a` Env/Files collision, `i`/`D` on ActionGroup/TargetAction, selection
      status overwrite, help/footer/confirm-resize/palette-env drift.
      - **Files:** `crates/polyorch-cli/src/{tui_fullscreen.rs,tui_exec.rs,tui_action.rs,main.rs}`.
      - Tests (`tui_fullscreen/tests.rs`, PTY `tui_exec.rs`, `tui_exec` unit
        tests): Configure/Install/Deploy dispatch exact child verb/selector;
        TUI deploy forwards `--confirm`; action overrides/custom bindings
        enabled; action rows respect running/dry-run disabled state; shortcut
        context matrix; help/footer/resize/palette assertions; line-mode verbs
        accepted.
      - Negative proof: N11, N20.
- [ ] **R5 — Deploy semantic guard:** expanded-plan validator allows deploy
      only as explicit root action; rejects hidden `requires`/prerequisite
      deploy; confirm + frozen checks apply to target#deploy/task/bundle/plan/
      dry-run; add tests for every entry path.
      - **Files:** `crates/polyorch-cli/src/{main.rs,run.rs,lockfile.rs,tui_exec.rs,tui_fullscreen.rs}`,
        `crates/polyorch-config/src/lib.rs`.
      - Tests (`target_actions.rs`, `config_parser.rs`, `tui_fullscreen/tests.rs`):
        direct deploy requires `--confirm`; `build target:x#deploy`, native task
        deploy, `requires=["deploy"]`, bundle deploy, `--dry-run --frozen`, and
        TUI deploy each fail/confirm correctly; hidden deploy rejected by plan
        validation.
      - Negative proof: N6, N11.
- [ ] **R6 — JS process allowlist/timeout:** carry action `pass_env`/`secrets`
      allowlists into script host; reject non-allowlisted `passEnv`; redact
      allowed values; clamp `timeoutMs` to action limit; update `.d.ts`/docs and
      tests.
      - **Files:** `crates/polyorch-script/src/{lib.rs,tests.rs}`,
        `crates/polyorch-cli/src/run.rs`.
      - Tests (`polyorch-script/src/tests.rs`, `target_actions.rs`): omitted
        ambient env absent; non-allowlisted passEnv rejected; allowlisted values
        redacted in logs/errors; timeout clamp and timeout/cancel process-group
        kill; clean env/cwd confinement.
      - Negative proof: N5, N12.
- [ ] **R7 — Pack/install/dry-run/events/action-edge correctness:** resolve
      pack/output per binding/CLI in plan and install; propagate action options
      into dry-run preview and install from configured pack output; clean up
      partial SDK output on failure; add `ref`/`verb` to all task-scoped events
      and per-action log filenames; keep `taskId` grouping compatible; update
      events schema/goldens/formatter; reject clean command/selector mismatch
      and clean prerequisites; make `--keep-going` bundle/member deploy honor
      failed prerequisites; map CMake configure failures to configure diagnostic.
      - **Files:** `crates/polyorch-cli/src/{main.rs,run.rs,lockfile.rs}`,
        `crates/polyorch-adapters/src/cmake.rs`, `crates/polyorch-cli/src/tui_exec.rs`,
        `schemas/events.schema.json`, events fixtures/goldens.
      - Tests (`target_actions.rs`, `cmake_adapter.rs`, `g1a_review.rs`,
        `tui_exec.rs` tests, events schema/golden): pack out-dir -> install
        parity; dry-run preview flags; partial output cleanup; configure failure
        code; event `ref`/`verb` present on log/diagnostic/artifact/finish;
        per-action log files do not overwrite; clean selector mismatch rejected;
        bundle `--keep-going` skipped deploy on failed member.
      - Negative proof: N15, N19.
- [ ] **R8 — Release guard/docs/evidence acceptance:** record user-approved
      warning/dev behavior as a formal ruling; preserve start warnings on
      failure/provenance; sync `docs/plans/README.md`, status/evidence,
      diagnostics registry and naming; complete red/green regression tests and
      N2/N3/N4/N7/N9/N10; run all gates/lanes and record exact evidence.
      - **Files:** `crates/polyorch-core/src/release.rs`,
        `crates/polyorch-cli/src/run.rs`, `docs/plans/README.md`,
        `docs/governance/target-actions-evidence.md`, diagnostics/schema/golden/docs.
      - Tests (`g1a_review.rs`, `t2a1_plugins.rs`, schema/diagnostics/doc
        gates): dirty/untracked/dev-override warnings + origin dev; provider
        failure retains start warnings/dirty provenance; protected inputs still
        digest-verified under locked/frozen; all existing goldens/docs synced.
      - Negative proof: N2, N3, N4, N7, N9, N10; plus full gate rerun.
- [ ] **R9 — Action/SDK completeness closure:** propagate JS action declared
      `inputs` into task context/provenance; add fail-closed non-empty pack
      destination checks to language adapters; verify SDK manifest licenses/
      provider/external metadata and relocatable `.pc`/library content rather
      than filename presence; define/test provider export hooks and missing-
      state fail-closed path (record unavailable real-tool/network smoke
      honestly); align process manifest/binding secret allowlists.
      - **Files:** `crates/polyorch-script/src/{lib.rs,tests.rs}`,
        `crates/polyorch-adapters/src/language.rs`, `crates/polyorch-cli/src/run.rs`,
        `crates/polyorch-providers/src/` hooks/tests.
      - Tests (`polyorch-script/src/tests.rs`, `language_adapters.rs`,
        `target_actions.rs`, `crates/polyorch-providers/tests/dependency_providers.rs`):
        JS action sees declared inputs in
        context and provenance input digest; non-empty language pack dest fails;
        SDK manifest/licenses/provider fields and relocatable `.pc`/library
        checks pass/fail correctly; missing provider state fails closed;
        manifest/binding secrets single allowlist works.
      - Negative proof: N16, N21.
- [ ] **R10 — Configure cache identity/invalidation:** key CMake configure reuse
      by effective target/action/env/toolchain/activation/dependency identity
      (not only serialized env text); rebuild stale caches on identity change;
      test different bindings with same env text, env/toolchain switches, and
      locked/frozen reuse rules.
      - **Files:** `crates/polyorch-adapters/src/cmake.rs`,
        `crates/polyorch-cli/src/{run.rs,env_select.rs}`.
      - Tests (`cmake_adapter.rs`, `target_actions.rs`): same-env-text binding
        switch invalidates cache; env/toolchain/activation/dependency identity
        changes force reconfigure; verified cache reuse remains idempotent.
      - Negative proof: N3.

### Acceptance

- No `clean`/`install`/`pack`/bundle operation can delete or write outside the
  workspace through symlink or path tricks; parent and target symlink rejection
  proven red/green.
- Clicking Configure/Install/Deploy executes exactly that verb (plus declared
  prerequisites only); deploy requires explicit root request + confirmation;
  frozen rejects deploy everywhere; TUI custom/override actions match CLI
  capability.
- Action prerequisite graph uses one shared source; explicit/default cycle
  fails validation/planning; no silent insertion-order fallback.
- JS process cannot read ambient env not allowlisted; timeout cannot exceed
  action limit; allowed values are redacted.
- Pack/install/dry-run destinations agree; incomplete SDK/partial output fail
  closed; events/logs are attributable by `ref`; SDK metadata/licenses and JS
  action input context are complete; language pack destinations fail closed.
- Configure cache reuse is keyed by effective action identity, so same-env-text
  binding switches or toolchain/activation/dependency changes cannot reuse a
  stale cache.

### Suggested Execution Order

1. **R1 -> R2** core safe-fs confinement and adoption (blocks safe clean/pack/
   install/bundle work).
2. **R3 -> R4/R5** shared action metadata, TUI dispatch/capability wiring, and
   deploy semantic guards; **R6** independent JS process allowlist/timeout;
   **R10** configure cache identity/invalidation.
3. **R7 + R9** pack/install/dry-run/events/action-edge and SDK completeness.
4. **R8** closure and evidence; **Phase B S1-S4** after R4/R7 identifiers are
   available, then final full acceptance gates.
5. **Phase F follow-ups:** F1 + F2 (tutorial SDK + install prefix UX), F3 + F5
   (Cargo clean + default pack outputs), F4 (skipped events/TUI), then rerun the
   real example matrix and all gates/lanes.

## Phase F: Example/Action Follow-Up (Adjudicated 2026-12-27, Landed Locally)

These five user-adjudicated follow-ups close gaps found by the real example
matrix (`examples/tutorial`, `examples/cpp-deps`, root dogfood). Each task must
land its named automated tests and negative proof before closure.

- [x] **F1 — Tutorial CMake SDK completeness:** complete `examples/tutorial/cpp`
      standard install interface (public header + install-interface include
      dir, `install(EXPORT)` package config, relocatable `.pc`, license install)
      without weakening SDK validation; real pack/install regression test.
      - **Files:** `examples/tutorial/cpp/CMakeLists.txt`, new public
        header/`.pc`/license under `examples/tutorial/cpp/`,
        `crates/polyorch-cli/tests/target_actions.rs`.
      - Tests (`target_actions.rs`): copy tutorial CMake project into temp
        workspace, run `pack --out-dir` and `install --prefix`; assert SDK files
        (header, Config.cmake, `.pc`, `share/licenses/*`), manifest
        provider/licenses/external, installed prefix parity, and existing
        relocated CMake/pkg-config consumer check remains green.
      - Negative proof: N22 (`install(EXPORT)`/header/.pc/license omitted or
        absolute `.pc` prefix -> tutorial pack test fails).
      - Command: `cargo test -p polyorch-cli --locked --test target_actions tutorial_cmake`.
- [x] **F2 — Install prefix capability/TUI:** describe/TUI must report `install`
      disabled with a truthful reason when neither `--prefix` nor
      `targets.<id>.actions.install.prefix` is configured; add a demo prefix
      binding to `examples/tutorial/polyorch.toml`; keep CLI `--prefix` override.
      - **Files:** `crates/polyorch-cli/src/{main.rs,tui_action.rs,tui_fullscreen.rs}`,
        `crates/polyorch-cli/src/tui_fullscreen/tests.rs`,
        `crates/polyorch-cli/tests/{target_actions.rs,tui_exec.rs}`,
        `examples/tutorial/polyorch.toml`, `docs/derived/{cli.md,adapters.md}`.
      - Tests: CLI describe without prefix -> `install.enabled=false` and reason
        mentions `--prefix`/config; with CLI `--prefix` or config binding ->
        enabled true; TUI capability/action row/direct key/palette show same
        disabled reason; tutorial binding enables install and invokes prefix.
      - Negative proof: N23 (hide install reason or keep enabled without prefix
        -> CLI/TUI capability tests fail).
      - Command: `cargo test -p polyorch-cli --locked --bin polyorch tui_fullscreen::tests`
        plus `cargo test -p polyorch-cli --locked --test target_actions install_prefix`.
- [x] **F3 — Cargo ownership-scoped clean:** make Cargo `clean` safely remove the
      adapter-owned target dir via core safe-fs; do not invoke `cargo
      metadata`/`cargo clean` or require provider/PATH; preserve symlink/escape
      rejection and no provider materialization.
      - **Files:** `crates/polyorch-adapters/src/cargo.rs`,
        `crates/polyorch-adapters/tests/cargo_adapter.rs`,
        `crates/polyorch-cli/tests/target_actions.rs`.
      - Tests: clean plan has no external command; clean succeeds with empty
        env/`PATH` and removes `.polyorch/build/.../cargo`; target outside/symlink
        rejected without touching outside; CLI tutorial rust clean succeeds.
      - Negative proof: N24 (restore metadata/cargo invocation or follow symlink
        -> Cargo clean tests fail).
      - Command: `cargo test -p polyorch-adapters --locked --test cargo_adapter`
        plus `cargo test -p polyorch-cli --locked --test target_actions cargo_clean`.
- [x] **F4 — Prerequisite-failure skipped events and TUI state:** on default
      failure, emit explicit `taskFinished(status=skipped)` plus diagnostic/ref/
      verb events for downstream nodes not executed because a prerequisite failed
      (effective reason includes failed dependency); TUI reduces from structured
      events and only uses job-level fallback for failures before any task event.
      - **Files:** `crates/polyorch-cli/src/{run.rs,tui_fullscreen.rs}`,
        `crates/polyorch-cli/tests/target_actions.rs`,
        `crates/polyorch-cli/src/tui_fullscreen/tests.rs`,
        `crates/polyorch-cli/tests/tui_exec.rs`, event fixtures/goldens if affected.
      - Tests: failing prerequisite pack -> downstream install emits skipped
        event with ref/verb/reason and `runFinished.counts.skipped`; TUI shows
        skipped not failed; pre-task/spawn failure fallback marks root failed;
        `--keep-going` still skips failed-dependency nodes.
      - Negative proof: N25 (omit downstream skipped events or mark failed in TUI
        -> prerequisite-failure tests fail).
      - Command: `cargo test -p polyorch-cli --locked --test target_actions`
        plus `cargo test -p polyorch-cli --locked --bin polyorch tui_fullscreen::tests`.
- [x] **F5 — Rust default pack outputs/artifacts:** report default `cargo package`
      `.crate` files in `outputs`/artifacts/events/provenance when no `--out-dir`
      is given, excluding `tmp-crate` scratch; keep explicit `--out-dir` collect
      behavior.
      - **Files:** `crates/polyorch-adapters/src/cargo.rs`,
        `crates/polyorch-adapters/tests/cargo_adapter.rs`,
        `crates/polyorch-cli/tests/target_actions.rs`.
      - Tests: default Rust pack reports `.crate` artifacts and provenance
        digest with no `tmp-crate`; explicit `--out-dir` still copies and reports
        destination; clean/rebuild cycle remains bounded.
      - Negative proof: N26 (populate outputs only when `--out-dir` is present
        -> default Rust pack artifact test fails).
      - Command: `cargo test -p polyorch-adapters --locked --test cargo_adapter`
        plus `cargo test -p polyorch-cli --locked --test target_actions rust_pack`.

### Phase F Acceptance

- [x] Tutorial CMake `pack` + `install` succeed with complete relocatable SDK
  files and no SDK-validation relaxation; existing relocated CMake/pkg-config
  consumer test stays green.
  Evidence: `tutorial_cmake_sdk_pack_install_and_relocated_consumers` passes;
  N22 (remove public-header install) failed with
  `POLYORCH_ADAPTER_CMAKE_SDK_INCOMPLETE` then restored green.
- [x] Install capability is truthful for missing/configured prefix across CLI
  describe and TUI; tutorial has a working demo prefix binding.
  Evidence: `install_prefix_capability_describe_config_cli_and_tutorial`,
  `target_capabilities_report_install_prefix_requirement`,
  `install_prefix_capability_disabled_reason_shared_by_surfaces`, and PTY
  `tty_fullscreen_install_prefix_capability_disabled_and_enabled` pass; N23
  (mark install enabled without prefix) failed CLI/capability/PTY tests then
  restored green.
- [x] Cargo clean succeeds with no provider/PATH, removes only adapter-owned
  target state, and rejects symlink/escape targets.
  Evidence: `cargo_clean_is_owned_and_runs_without_external_command_or_path` and
  `cargo_clean_cli_tutorial_rust_removes_owned_target_dir` pass; N24 (restore
  metadata invocation) failed adapter clean test then restored green.
- [x] Failed prerequisite runs emit truthful skipped downstream events and TUI
  renders skipped rather than false failed; pre-task failures still fail closed.
  Evidence: `failed_prerequisite_emits_skipped_downstream_events`,
  `prerequisite_failure_skipped_state_survives_done_fallback`, and PTY
  `tty_fullscreen_prerequisite_failure_renders_install_skipped` pass; N25
  (suppress downstream skipped events + TUI fallback overwrite) failed CLI/TUI
  tests then restored green.
- [x] Default Rust pack reports `.crate` outputs/artifacts/provenance; explicit
  `--out-dir` behavior remains compatible.
  Evidence: `cargo_pack_default_reports_crate_outputs_and_excludes_tmp_crate` and
  `rust_pack_reports_default_crate_outputs_and_provenance` pass; N26 (skip
  default pack output population) failed adapter/CLI tests then restored green.
- [x] Rerun the full example matrix (tutorial targets/actions, cpp-deps blocked
  smoke recorded honestly, root dogfood after manual legacy-state handling where
  applicable), then all gates and six lanes; record exact evidence.
  Evidence (2026-12-27 local): tutorial real matrix passed `rust`
  clean/build/test/pack/run, `cpp` clean/pack/install/test/run (after fixing
  header C++ linkage found by the matrix), `dotnet` build/test/run/clean,
  `python` build/test/pack/run/clean, `node_js`/`node_ts`
  build/test/run/clean; root `clean target:self` now passes (doctor still reports
  expected D96 `state-legacy` warning for existing `.pixi/envs/default`); cpp-deps
  describe and dry-run pass while real vcpkg/Conan smoke remains environment/
  network blocked (not claimed passed). Gates/lanes recorded in
  `docs/governance/target-actions-evidence.md`.

## Definition of Done and Blocked-Smoke Policy

A task is done only when all of these hold:

1. Code and fixtures implement every behavior in the task, including failure and
   cleanup paths.
2. New/updated automated tests assert the task's Traceability Matrix rows and
   are observed failing before the fix (where practical) and passing after.
3. Its negative proofs are observed red then restored green, with commands and
   outcomes recorded.
4. Affected docs/schema/goldens/diagnostics are synchronized; no existing test
   is deleted or weakened and no new `#[ignore]` is added.
5. Targeted tests pass first; then `cargo fmt --all -- --check`,
   `cargo test --workspace --locked`, clippy, `bash scripts/check.sh --strict`,
   and all six CI lanes pass.
6. External/real-tool smoke that cannot run due to network/tool absence is
   recorded as blocked with exact command/error and is never marked passed;
   deterministic fake-tool tests still cover the code path.

## Test & Acceptance Traceability Matrix

Every Phase B/C task is complete only when its rows pass and its negative proof
has been observed red then green. "Add/update" means the task must land the named
automated tests; generic manual checks do not close a task.

| Task | Requirement / defect | Required automated tests | Key assertions | Negative proof / command |
|---|---|---|---|---|
| R1 | Safe-fs confinement | `polyorch-core` fs/state-fs unit tests | Parent/final symlink and escape rejected; fd-relative ops | N7/N14; `cargo test -p polyorch-core --locked` |
| R2 | Safe-fs adoption | `cmake_adapter.rs`, `language_adapters.rs`, `target_actions.rs` | clean/install/pack/bundle cannot touch outside workspace; partial output cleaned | N7/N14; `cargo test -p polyorch-adapters --locked` + target_actions |
| R3 | Shared action metadata | `config_parser.rs`, `target_actions.rs`, `tui_fullscreen/tests.rs`, `tui_exec.rs` | All entry points agree on 8 verbs/prereqs; cycle fails; process manifest capability truthful | N1/N13/N20; config + CLI + TUI tests |
| R4 | TUI dispatch/UX | `tui_fullscreen/tests.rs`, PTY `tui_exec.rs`, `tui_exec.rs` unit | Configure/Install/Deploy exact verb; confirm forwarded; custom/override enabled; shortcuts/help/footer/resize correct | N11/N20; TUI unit + `cargo test -p polyorch-cli --test tui_exec --locked` |
| R5 | Deploy semantics | `target_actions.rs`, `config_parser.rs`, `tui_fullscreen/tests.rs` | Hidden deploy rejected; confirm/frozen enforced on target/task/bundle/plan/dry-run/TUI | N6/N11; target_actions + `tui_exec` |
| R6 | JS process boundary | `polyorch-script/src/tests.rs`, `target_actions.rs` | Ambient env blocked; allowlist/redaction; timeout clamp/tree kill; cwd confined | N5/N12; `cargo test -p polyorch-script --locked` |
| R7 | Pack/dry-run/events/action edges | `target_actions.rs`, `cmake_adapter.rs`, `g1a_review.rs`, `tui_exec.rs`, events golden | Pack/install parity; preview options; event `ref`/`verb`; log ownership; clean/bundle semantics | N15/N19; CLI + adapter + event golden tests |
| R8 | Release guard/docs acceptance | `g1a_review.rs`, `t2a1_plugins.rs`, schema/golden/doc gates | Warnings + dev origin; failure keeps warnings; docs/status/evidence synchronized | N2/N3/N4/N7/N9/N10; full gates + six lanes |
| R9 | JS inputs/SDK completeness | `polyorch-script/src/tests.rs`, `language_adapters.rs`, `target_actions.rs`, provider tests | Inputs context/digest; language pack dest guard; SDK/licenses/relocatable verification; provider fail-closed | N16/N21; targeted suites + gates |
| R10 | Configure cache identity | `cmake_adapter.rs`, `target_actions.rs` | Same-env-text binding switch and env/toolchain/activation/dependency change reconfigure; verified reuse idempotent | N3; adapter + CLI tests |
| S1 | Per-action reducer | `tui_fullscreen/tests.rs`, `tui_exec.rs` | State transition matrix; ref correlation; cancel/skip/timeout semantics | N17/N19; TUI unit tests |
| S2 | Action/target render | `tui_fullscreen/tests.rs`, PTY `tui_exec.rs` | `[ok configure]`/failure/running summaries; row badges/durations; selection no status overwrite; completed row keeps reverse+bold highlight (`completed_action_row_keeps_selection_highlight`) | N18/N27; TUI unit + PTY |
| S3 | Stale invalidation | `tui_fullscreen/tests.rs` | Prerequisite rerun/config/env/toolchain/session override marks dependents stale; exit clears | N18; TUI unit tests |
| S4 | State acceptance/evidence | PTY + docs/gates | Full-screen state workflow and doc markers; no weakened old tests | Full workspace tests + clippy + check.sh + six lanes |
| F1 | Tutorial CMake SDK complete | `target_actions.rs` (`tutorial_cmake_*`) | Header/Config/.pc/license + manifest; pack/install parity; relocated consumers | N22; `cargo test -p polyorch-cli --locked --test target_actions tutorial_cmake` |
| F2 | Install prefix capability | describe/CLI/TUI tests (`target_actions.rs`, `tui_fullscreen/tests.rs`, `tui_exec.rs`) | Disabled+reason without prefix; enabled with CLI/config prefix; tutorial binding works | N23; `cargo test -p polyorch-cli --locked --test target_actions install_prefix` + TUI tests |
| F3 | Cargo ownership clean | `cargo_adapter.rs`, `target_actions.rs` | Clean uses no external command/PATH; removes owned target dir; rejects symlink/escape | N24; `cargo test -p polyorch-adapters --locked --test cargo_adapter` |
| F4 | Skipped downstream events/TUI | `target_actions.rs`, `tui_fullscreen/tests.rs`, `tui_exec.rs` | Failed prerequisite emits skipped event/ref/verb/reason; TUI renders skipped; pre-task fallback only | N25; `target_actions` + TUI unit tests |
| F5 | Rust default pack outputs | `cargo_adapter.rs`, `target_actions.rs` | Default `.crate` artifacts/outputs/provenance; no tmp-crate; out-dir unchanged | N26; `cargo test -p polyorch-adapters --locked --test cargo_adapter` + `target_actions rust_pack` |

### Automated Acceptance Gate

Every phase/task (Phase B/C and Phase F) is accepted locally only after: all
new/updated targeted tests pass; every applicable negative proof above has been
observed red then green; `cargo fmt --all -- --check`, `cargo test --workspace
--locked`, clippy, `bash scripts/check.sh --strict`, and all six CI lanes pass;
and evidence records exact commands/results plus any genuinely blocked real-tool
smoke.

## Review Focus

1. **Action graph misuse:** cyclic/conflicting prerequisites, disabled/unknown
   capabilities, or prerequisite failure must fail closed and never execute
   dependents; `--dry-run`/`plan` never write/execute.
2. **Configure/provider state reuse:** toolchain/env/activation/dependency
   changes must not reuse stale configure/build caches; provider materialization
   stays visible and D96 reuse/frozen semantics stay valid.
3. **JS process boundary:** process capability denied unless explicitly granted;
   no ambient credentials; timeout/cancel kills process tree; writes confined;
   `plan`/dry-run never execute JS.
4. **SDK portability:** pack fails closed on missing install(EXPORT)/headers/.pc
   or dependency export; relocated consumers pass; no path leaks; collisions
   never silently overwrite.
5. **Clean/install/deploy safety:** clean never touches source/shared state/
   user outputs; deploy explicit confirmation/secret allowlist/frozen rejection;
   mixed system-env bundles honest.
6. **Example/action correctness:** tutorial examples satisfy declared action
   contracts (SDK completeness, install prefix capability, Cargo clean ownership,
   skipped downstream events, Rust default pack outputs); real-tool failures
   from missing tools/network are recorded blocked, never passed.

## Verification Matrix

| Check | Command | Pass criterion |
|---|---|---|
| Workspace tests | `cargo test --workspace --locked` | rc=0; all new/updated tests pass |
| Clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | rc=0 |
| Governance gates | `bash scripts/check.sh --strict` | all legs pass (`fail=0`) |
| CI lanes | `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}` | all six pass locally; blocked external smoke recorded honestly |
| Config/schema/goldens | schema validators/golden/doc-example scripts via `check.sh --strict` | strict config accepted/rejected as ruled; docs examples valid |
| Action graph/CLI | targeted CLI integration tests | prerequisites/topological/failure/dry-run/frozen/reuse/cycle verified |
| Capability/TUI | TUI unit + PTY tests (`tui_exec` etc.) | disabled+reason/unknown/footer/dynamic actions/per-action state verified |
| JS capability | `polyorch-script` + CLI action tests | permissions/env/redaction/limits/cancel/confinement/frozen digests verified |
| SDK/bundles | pack/install/deploy/bundle tests + optional real-tool smoke | relocated CMake/pkg-config consumers pass; no path leaks/collisions fail closed |
| Example matrix | tutorial targets × supported actions + cpp-deps dry-run/blocked smoke | tutorial all supported actions pass (except documented blocked); cpp-deps blocked recorded honestly |

## Negative Proof Matrix (observe red then restore green)

| # | Temporary planted defect | Expected red | Restored green |
|---|---|---|---|
| N1 | Remove prerequisite edge/cycle validation | graph prerequisite/cycle test fails | action graph tests pass |
| N2 | Skip provider phase for non-clean action / include it for clean | provider visibility/clean no-materialize tests fail | pass |
| N3 | Allow stale configure cache reuse across toolchain/env/activation/dependency change or same-env-text bindings | configure invalidation test fails | pass |
| N4 | Disable capability check so unsupported action executes | TUI/CLI disabled/unknown tests fail | pass |
| N5 | Allow JS process without permission or leak ambient env | JS permission/clean-env/allowlist tests fail | pass |
| N6 | Skip frozen deploy rejection / hidden deploy guard | deploy frozen/requires-bypass tests fail | pass |
| N7 | Follow symlink/outside path in clean/install/pack/bundle | containment test fails (outside target changed) | pass |
| N8 | Accept missing CMake export/.pc or workspace absolute path in SDK | pack SDK validation/consumer test fails | pass |
| N9 | Disable bundle collision check / mixed-env manifest requirement | bundle conflict/honesty tests fail | pass |
| N10 | Skip action script/config lock digest verification | frozen/locked script digest test fails | pass |
| N11 | Restore TUI verb-to-`run` fallback or drop `--confirm` forwarding | Configure/Deploy dispatch tests fail | pass |
| N12 | Skip JS passEnv allowlist or timeout clamp | process allowlist/timeout tests fail | pass |
| N13 | Skip cycle detection after full prerequisite expansion | mixed adapter/config cycle test fails | pass |
| N14 | Follow symlink in install/pack/bundle destination or allow `.//` escape | destination confinement tests fail | pass |
| N15 | Skip clean command/selector semantic check or `--keep-going` bundle prerequisite gate | clean/keep-going bundle tests fail | pass |
| N16 | Ignore JS action inputs or accept SDK manifest lacking licenses/relocatable content | action input/SDK metadata tests fail | pass |
| N17 | Collapse cancelled/skipped/timed-out into failed or ignore per-action key | TUI reducer state tests fail | pass |
| N18 | Keep downstream `[ok]` after prerequisite/config/env change or render bare target `[ok]` | TUI stale/target-summary tests fail | pass |
| N19 | Drop event `ref`/`verb` or overwrite configure/build log files | event attribution/log isolation tests fail | pass |
| N20 | Let TUI capability/verb registry drift from shared metadata or hide custom override actions | TUI/CLI capability consistency tests fail | pass |
| N21 | Skip language pack destination guard or process manifest/binding secret allowlist alignment | language/proc secret tests fail | pass |
| N22 | Omit tutorial CMake `install(EXPORT)`/header/.pc/license or use absolute `.pc` prefix | tutorial CMake SDK pack/install test fails | pass |
| N23 | Mark install enabled without prefix or drop disabled reason propagation into TUI capability | CLI/TUI install-prefix capability tests fail | pass |
| N24 | Restore Cargo metadata/clean invocation or follow symlink in Cargo clean | Cargo clean empty-env/confinement tests fail | pass |
| N25 | Suppress skipped events for failed-prerequisite downstream nodes or mark them failed in TUI | prerequisite-failure event/TUI tests fail | pass |
| N26 | Populate Rust pack outputs/artifacts only when `--out-dir` is present | default Rust pack output/artifact test fails | pass |
| N27 | Drop `.patch(base)` from `Row::Action` style (state color overwrites selection) | `completed_action_row_keeps_selection_highlight` fails | pass |

## Open Items

- **Phase B/C/F landed locally 2026-12-27** (Phase C R1-R10, Phase B S1-S4,
  Phase F F1-F5); evidence records exact tests/gates plus the remaining N1-N21
  negative-proof rerun follow-up; completed-action row selection highlight has
  N27 red/green proof (`completed_action_row_keeps_selection_highlight`); F1-F5
  have N22-N26 observed red then restored green through the Traceability Matrix
  and Acceptance checklist above.
- No adjudication skipped or deferred from the 2026-12-25 (11/11), 2026-12-27
  TUI state (4/4), 2026-12-27 remediation (6/6), or 2026-12-27 example/action
  follow-up (5/5) walks.
- Real-tool/environment blockers: root dogfood requires manual handling of D96
  legacy `.pixi/envs/default` before local materialization; `examples/cpp-deps`
  real vcpkg/Conan smoke requires network/tools and remains blocked until then;
  release-guard dirty/untracked warnings are expected D97 `dev` provenance on
  an uncommitted tree.
- Exact schema table/field/selector/CLI flag names, JS action ABI/signatures,
  per-action state badge width/truncation, invalidation trigger list, and TUI
  shortcuts/confirm wording settle in owning tasks.
- Real vcpkg/Conan export/consumer smoke may require network/tools and can be
  environment-blocked; record exact limitation, never mark blocked as passed.
- Release-guard warning/dev behavior is recorded in D97 with R8 evidence; any
  remaining N1-N21 negative-proof rerun is tracked in the evidence follow-up.
- Deferred: per-test normalized result protocol, scoped repository GC/destructive
  clean modes, extra deploy backends, system-env runtime closure policy,
  credential rotation/release infrastructure.
- Coordination: `install-lifecycle/PLAN.md` (merged from former `dependencies-example/PLAN.md`) assumes no config/lock schema
  change; re-validate it if Phase C schema effects land first.
