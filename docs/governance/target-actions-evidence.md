# Target Action Model Evidence (2026-12-25)

> Note: `examples/cpp-deps` was later renamed to `examples/dependencies/`; commands below preserve the original path.

> Local implementation record for
> [`../plans/target-actions/PLAN.md`](../plans/target-actions/PLAN.md) and
> [`../plans/target-actions/DESIGN.md`](../plans/target-actions/DESIGN.md)
> (11/11 adjudications 2026-12-25). No push, public tag/release, or remote CI
> claim is made.
>
> **Audit update (2026-12-27):** the 2026-12-25 snapshot below is retained as
> history. The 2026-12-27 expert-panel audit findings were remediated locally in
> Phase B/C; see "2026-12-27 Audit Remediation and TUI Action State" below for
> the current local evidence. The original snapshot is not the acceptance claim.

## Landed Surface

- **Action model and prerequisites:** `Verb` adds `configure`/`install`/`deploy`;
  capability cards declare prerequisite edges; the action DAG expands same-target
  adapter prerequisites and typed action binding/declaration `requires`; cycles fail
  config validation. `plan`/`describe` expose prerequisite and capability data; `plan`
  includes action commands/outputs/notes/output sizes.
- **Explicit configure:** CMake build/test/pack/run no longer hide configure; the
  explicit configure action records an environment fingerprint and rebuilds stale
  caches; missing caches fail `POLYORCH_ADAPTER_CMAKE_NOT_CONFIGURED`.
- **Pack/SDK/install/deploy:** unified `pack --out-dir`/config output directory with
  fail-closed non-empty destinations; CMake SDK validation requires installed headers,
  CMake package config, and relocatable `.pc`; `sdk-manifest.json` records target,
  platform, env/provider, bundled dependencies, and external honesty; metadata path
  leak scan fails closed and cleans partial output; dependency prefixes export under
  `deps/<provider>/<id>` from verified provider state (missing state fails closed;
  frozen performs no provider tool/network call); installed packed prefix moved to
  explicit local `--prefix`; `deploy` requires `--confirm`, uses config-allowlisted
  secrets with redaction, is never dry-run executed, and is always rejected under
  `--frozen`. CMake pack/run use explicit clean provider ctx; clean removes only
  adapter-owned managed build state.
- **Clean:** independent inverse action skips provider materialization; dry-run previews
  paths/sizes; CMake and language clean refuse symlink/non-directory targets; idempotent
  when nothing is owned.
- **Run:** CLI `-- <args>` forwarding is verbatim (no shell) across process/Cargo/CMake/
  language adapters; TUI uses configured default args; prerequisite graph runs first.
- **Closed typed config:** `[actions.<id>]` (runtime/script/permissions/inputs/outputs/
  requires/env/pass_env/secrets/timeout/limits), `[targets.<id>.actions.<verb>]`
  (typed options/overrides/requires), and `[bundles.<id>]` (members/slot/dest/layout/
  out_dir); unknown/cyclic/conflicting config fails with stable diagnostics; schema and
  query schema updated; action scripts enter lock script digests and config graph input
  digests.
- **Controlled JS process capability:** QuickJS host API `polyorch.process.run` requires
  explicit `permissions = ["process"]`; argv-only, clean provider env plus explicit
  env/passEnv/secrets allowlists, workspace-confined cwd, bounded stdio, timeout/cancel
  process-tree kill, secret redaction, generated `.d.ts` updated. Plain scripts stay
  process-denied; spawned native tools are trusted host processes (not OS-sandboxed).
  `plan`/dry-run never execute JS; frozen verifies script/config digests and may run
  requested local JS actions with documented child-tool caveat.
- **Bundles:** typed `[bundles.<id>]`; merged layout dedupes identical files and fails
  `POLYORCH_ADAPTER_BUNDLE_COLLISION` on differing content; isolated layout uses slots/dests;
  auto selects merged for single/simple same-env members and isolated otherwise;
  manifest records layout/members/env-provider/external status; merged CMake root
  wrapper includes member package configs; bundle deploy delegates to member deploy
  actions.
- **TUI/capabilities:** complete action areas list all eight standard verbs plus
  custom bindings, unsupported/unknown actions stay disabled with reasons and retry;
  footer shows only enabled applicable actions; Details action bar wraps compact
  buttons in narrow panes; Clean and Deploy use confirmations; keyboard shortcuts
  `C/b/t/p/r/c/i/D`; describe exposes `actions` enabled/reason/prerequisites.

## Verification

| Check | Command | Result |
|---|---|---|
| Workspace tests | `cargo test --workspace --locked` | rc=0; 669 passed, 0 failed/ignored |
| Clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | rc=0 |
| Governance gates | `bash scripts/check.sh --strict` | rc=0; ok=38 skip=0 fail=0 |
| Six CI lanes | `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}` | all six PASS locally (fast/msrv/integration/security/system/perf) |
| New action integration | `cargo test -p polyorch-cli --test target_actions --locked` | 7 passed: prerequisite graph/dry-run, JS process action, deploy confirm/frozen/redaction, run trailing args, clean provider skip, CMake SDK relocation (CMake+pkg-config consumers), SDK path leak fail-closed, bundle merged/isolated/collision |
| New config tests | `cargo test -p polyorch-config --locked` | actions/bundles parse/select/validation/cycle/schema pass |
| New script process tests | `cargo test -p polyorch-script --locked` | permission denial, clean env/argv/no-shell/redaction, timeout tree kill, cwd escape rejection pass |
| CMake adapter tests | `cargo test -p polyorch-adapters --test cmake_adapter --locked` | explicit configure/cache lifecycle, SDK pack, empty-rule fail closed pass |

## Negative Proofs Observed (planted defect -> red -> restored green)

- **N1 cycle validation:** disabled action-cycle detection in
  `polyorch-config/src/lib.rs`; `action_and_bundle_validation_fails_closed` failed;
  restored, passes.
- **N5 JS process permission:** disabled the `process` permission check; script
  `process_capability_denied_unless_permitted` failed; restored, passes.
- **N6 frozen deploy:** disabled early frozen/deploy rejection; CLI deploy test failed
  on the explicit `deploy is forbidden under --frozen` assertion; restored, passes.
- **N8 SDK path leak:** bypassed SDK metadata leak scan; CMake pack leak test failed;
  restored, passes.

## Known Limits / Not Claimed

- Real vcpkg/Conan SDK export and relocated consumer smoke was not rerun here
  (provider tool/network availability and D96 legacy-state caveat still apply); the
  prefix-copy/fail-closed path is covered by code and CMake/SDK tests.
- Gradle `pack --out-dir` still emits native outputs in its adapter-owned build tree;
  Python/Node/dotnet/Cargo honor requested output directories.
- TUI `describe` lists bound custom actions, but the workspace tree/action bar remains
  keyed to the static standard target verb registry; custom actions are invokable via
  CLI selectors and the standard target action overrides.
- Arbitrary custom bundle layout scripts are not separately dispatched; JS pack actions
  can produce custom artifacts as bundle members.
- Real-tool/platform-runner evidence and public release/push remain out of scope.

## 2026-12-27 Audit Remediation and TUI Action State (Local)

Implemented locally on branch `next` (D97; no push/tag/release/remote CI claim):

- **Safe filesystem confinement:** added core no-follow `FsRoot` helpers
  (`ensure_dir_all_strict`, `copy_file_strict`, `copy_tree_strict`,
  `create_symlink_strict`) and state-fs wrappers; adopted in CMake clean/pack/
  install, language clean, bundle staging/destination/manifest/rename, and SDK
  export. Parent/leaf symlink rejection and partial-pack cleanup covered.
- **Shared action metadata / TUI wiring:** shared `action_meta` registry drives
  config cycle validation, lockfile prerequisites, adapter default prerequisites,
  `tui_exec` verbs, and CLI describe/TUI capabilities including custom/override
  actions. TUI Configure/Install/Deploy dispatch, `--confirm` forwarding, custom
  action rows/details, `a` context collision, `i`/`D` on action rows, disabled
  state rendering, help/footer wording, env palette priority, and resize
  confirmation retention are fixed.
- **Deploy/clean/JS boundaries:** expanded-plan deploy validation rejects hidden
  deploy (`requires`, native task, bundle member) and enforces confirm/frozen
  across plan/dry-run/execute/bundle/TUI; clean rejects selector mismatch and
  prerequisites; JS `process.run` restricts `passEnv` to the action allowlist,
  redacts allowed values, and clamps `timeoutMs`; manifest secrets join the
  process allowlist without binding duplication.
- **Pack/install/dry-run/events/actions:** pack output is resolved from binding/CLI
  in plan, dry-run, and install; CMake install reads configured pack output and
  plan previews actual outputs/notes; CMake configure failures surface
  `POLYORCH_ADAPTER_CMAKE_CONFIGURE_FAILED`; all task-scoped events carry
  `ref`/`verb`; per-action logs use `{task}-{verb}` names; `--keep-going` skips
  bundle deploy on failed prerequisites; configure cache identity includes
  target/action/binding/env/provider/activation/platform identity; JS action
  `inputs` reach task context and provenance inputs digest; CMake SDK validation
  checks license, CMake export, relocatable `.pc`, and library content; SDK
  manifest records `provider`/`licenses`; language pack destinations fail closed
  on non-empty/symlink paths.
- **TUI per-action state:** structured child events reduce to per-action states
  (`Idle/Queued/Running/Ok/Failed/Skipped/Cancelled/TimedOut/Stale`) keyed by
  canonical `ref`; target summary shows `[ok configure]`/`[failed build]`/
  `[running build]`; action rows/details show state/duration; prerequisite rerun
  and env/session/config changes mark dependents stale; force-cancel stays in TUI
  and marks cancelled; selection does not overwrite status/state.
- **Release guard:** user-approved warning/dev semantics recorded in D97; provider
  failure retains start warnings and origin logic; regression coverage updated.
- **TUI completed-action selection regression:** `completed_action_row_keeps_selection_highlight`
  navigates via keyboard to a completed Action row and asserts reverse+bold
  selection for every non-idle state (including no-color) while the row remains
  enabled; negative proof removed `.patch(base)` -> test failed -> restored green.

### Verification (2026-12-27 local)

| Check | Command | Result |
|---|---|---|
| Workspace tests | `cargo test --workspace --locked` | rc=0; 696 passed, 0 failed/ignored |
| Clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | rc=0 |
| Format | `cargo fmt --all -- --check` (after formatting touched files) | rc=0 |
| Governance gates | `bash scripts/check.sh --strict` | rc=0; ok=38 fail=0 |
| Six CI lanes | `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}` | all six PASS locally 2026-12-27 |
| Targeted remediation | `cargo test -p polyorch-cli --test target_actions --locked`; `cargo test -p polyorch-adapters --locked`; `cargo test -p polyorch-script --locked`; `cargo test -p polyorch-config --locked`; TUI unit/PTY suites | pass |
| Schema/golden | `python3 scripts/ci/check-schema-golden.py --write`; validator/golden gates | pass (events schema/task fixtures updated; golden refreshed) |

### Honest Limits

- Real vcpkg/Conan SDK export/relocated-consumer smoke was not run (network/tool
  availability and D96 legacy-state caveat); deterministic fake-tool/prefix-copy
  fail-closed tests and existing provider frozen/missing-state tests remain the
  local evidence, not a claim that external smoke passed.
- The full planted-defect negative-proof campaign (N1-N21) was not exhaustively
  re-executed after the final tree; targeted red/green regressions were observed
  during implementation (e.g. configure diagnostic mapping, bundle collision
  cleanup, event/log attribution, PTY state text) and the test suite now covers
  the regressions, but the plan's complete negative-proof ledger remains a
  follow-up before declaring final acceptance.

## 2026-12-27 Phase F Example/Action Follow-Ups (Local)

Implemented locally on branch `next` (D97 item 7; no push/tag/release/remote CI
claim):

- **F1 tutorial CMake SDK:** `examples/tutorial/cpp` now installs a public header
  (`include/polyglot_c.h`), `install(EXPORT)` package config
  (`lib/cmake/polyglot/polyglotConfig.cmake`), relocatable `.pc`
  (`prefix=${pcfiledir}/../..`), and `LICENSE`; `main.cpp` includes the public
  header. Real `tutorial_cmake_sdk_pack_install_and_relocated_consumers` covers
  copy -> pack -> install -> relocated CMake and pkg-config consumers without
  relaxing SDK validation.
- **F2 install prefix capability:** `describe` and TUI capability derivation
  report `install` disabled with the missing-prefix reason (`--prefix` or config
  `targets.<id>.actions.install.prefix`) when no prefix exists, while CLI/config
  prefix enables it; `TargetCapability` carries disabled verb reasons; tutorial
  `polyorch.toml` adds a demo `[targets.cpp.actions.install]` prefix
  (`dist/install/cpp`). Covered by CLI describe/config/run, main capability unit,
  TUI unit, and PTY tests.
- **F3 Cargo ownership clean:** Cargo `clean` plans no commands and safely removes
  only `.polyorch/build/<target>/<platform>/cargo` via core safe-fs with no
  Cargo metadata/clean invocation or provider/PATH requirement; symlink and
  escaping build-root targets fail closed. Covered by adapter and CLI tutorial
  rust clean tests.
- **F4 failed-prerequisite skipped events/TUI:** default stop-on-failure keeps
  processing downstream blocked nodes as explicit `taskFinished(status=skipped)`
  with `ref`/`verb` and `POLYORCH_TASK_SKIPPED` diagnostic reason; `--keep-going`
  keeps the same skip semantics. TUI reduces per-action state from structured
  root `taskFinished` events and uses Done fallback only when no matching root
  event arrived (tasks and pre-task/spawn failures keep fallback behavior).
  Covered by CLI, TUI unit, and PTY tests.
- **F5 Rust default pack outputs:** default Cargo `pack` reports `.crate`
  files in outputs/artifacts/events/provenance and excludes `tmp-crate` scratch;
  explicit `--out-dir` still copies crates to the destination directory and pack
  SDK finalization applies only to directory outputs. Covered by adapter and CLI
  provenance tests.

### Negative Proofs Observed (2026-12-27 Phase F)

| # | Planted defect | Observed red | Restored green |
|---|---|---|---|
| N22 | Removed tutorial header install rule from `examples/tutorial/cpp/CMakeLists.txt` | `tutorial_cmake_sdk_pack_install_and_relocated_consumers` failed with `POLYORCH_ADAPTER_CMAKE_SDK_INCOMPLETE` | test passes |
| N23 | Forced prefix-required condition false in describe + capability builder | `install_prefix_capability_describe_config_cli_and_tutorial`, `target_capabilities_report_install_prefix_requirement`, and PTY `tty_fullscreen_install_prefix_capability_disabled_and_enabled` failed | all pass |
| N24 | Restored Cargo metadata invocation before clean | `cargo_clean_is_owned_and_runs_without_external_command_or_path` failed with `POLYORCH_ADAPTER_CARGO_METADATA_FAILED` | test passes |
| N25 | Restored break-on-failure without skipped downstream events and forced TUI Done fallback overwrite | `failed_prerequisite_emits_skipped_downstream_events` and `prerequisite_failure_skipped_state_survives_done_fallback` failed | both pass |
| N26 | Stopped populating default Cargo pack outputs/artifacts | `cargo_pack_default_reports_crate_outputs_and_excludes_tmp_crate` and `rust_pack_reports_default_crate_outputs_and_provenance` failed | both pass |

### Verification and Example Matrix (2026-12-27 local)

| Check | Command | Result |
|---|---|---|
| Workspace tests | `cargo test --workspace --locked` | rc=0; 708 passed, 0 failed/ignored |
| Clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | rc=0 |
| Format | `cargo fmt --all -- --check` | rc=0 |
| Governance gates | `bash scripts/check.sh --strict` | ok=38 skip=0 fail=0 |
| Six CI lanes | `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}` | all six PASS locally (2026-12-27) |
| Targeted Phase F tests | `cargo test -p polyorch-adapters --locked --test cargo_adapter`; `cargo test -p polyorch-cli --locked --test target_actions`; bin TUI unit/main capability; `cargo test -p polyorch-cli --locked --test tui_exec` | all pass (708 workspace total) |

Tutorial real action matrix (local host with existing tutorial `.pixi` environment):
`rust` clean/build/test/pack/run pass; `cpp` clean/pack/install/test/run pass
(header `extern "C"` linkage issue found by the matrix fixed); `dotnet`
build/test/run/clean pass; `python` build/test/pack/run/clean pass; `node_js`
and `node_ts` build/test/run/clean pass. Root dogfood `clean target:self`
passes with current changes; root `doctor` still reports the expected D96
`state-legacy` warning for existing `.pixi/envs/default` and provider actions
still require manual legacy-state handling. `examples/cpp-deps` describe and
dry-run pass; real vcpkg/Conan export/consumer smoke remains environment/network
blocked (Conan absent, vcpkg network/tool stall, pixi env not materialized) and
is not claimed passed. The full N1-N21 negative-proof campaign rerun remains an
evidence follow-up.
