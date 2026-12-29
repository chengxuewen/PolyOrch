# Logging Contract Evidence (D98)

> Note: `examples/cpp-deps` was later renamed to `examples/dependencies/`; commands below preserve the original path.

> Local implementation evidence for
> [`docs/plans/logging-contract/PLAN.md`](../plans/logging-contract/PLAN.md)
> (D98 user-adjudicated 4/4 + timestamp/code-location link extension 3/3,
> 2026-12-27). No push, public tag/release, or remote CI claim is made here.

## Scope Landed

- **L1 — core projection:** new pure `polyorch_core::event_log` module with
  `LogSeverity`/`LogTone`/`LogKind`/`LogStream`/`LogLink`/`LogLinkTarget`/
  `LogRecord`, `project_event`, `project_event_line`, `format_record`,
  timestamp validation and workspace-relative location validation. No new
  dependency; no event/diagnostic/provenance schema change.
- **L2 — CLI/TUI integration:** `tui_exec` event rendering delegates to the
  shared projection; full-screen `LogBuffer` stores structured tone/stream/
  links; `classify_log_kind` substring heuristics removed; UI status lines use
  explicit records with `- ` timestamp fallback; `--no-color` keeps
  `warning`/`error` tokens and bold error/success; release-guard warnings
  render yellow warning, never red/error; stderr stream style is field-driven.
  Full-screen structured links have per-row hit regions and keyboard navigation
  (`n`/`p`/`Enter`), ref/artifact/log/run/provenance/code activation, read-only
  Main previews (directories list entries), workspace-relative safe-fs
  revalidation, `Ctrl-E` edit gate preservation, and no raw child ESC/OSC or
  OSC 8 output. Cargo/rustc primary spans map to optional internal
  `NativeLocation` and existing adapter failure diagnostic `detail.location`;
  compiler diagnostics render as redacted task log text.
- **L3 — matrix and goldens:** `crates/polyorch-cli/tests/example_log_matrix.rs`
  discovers all `examples/*/polyorch.toml` and root target/action cells from
  `list`/`describe`, executes 49 enabled cells with hermetic fake tools, checks
  23 disabled capability cells without action execution, covers 7 deterministic
  failure/skip fixtures, asserts stream/lifecycle/attribution/diagnostic/
  projection/log-file/cleanup/owner contracts, and compares normalized goldens
  in `tests/golden/log-contract/{tutorial,cpp-deps,root,failures}.json`.
  Coverage guard fails on unexecuted/extra/stale cells; refresh is explicit via
  `POLYORCH_UPDATE_LOG_GOLDENS=1 cargo test -p polyorch-cli --locked --test
  example_log_matrix`.
- **L4 — optional real smoke:** `scripts/ci/test-examples-real.sh` supports
  `tutorial|cpp-deps|self|all`, `--require-all`, `--self-test`, fresh temp
  copies, per-cell `PASS`/`FAIL`/`BLOCKED`, and explicit missing-tool/managed-
  vcpkg/root-legacy reasons.
- **L5 — docs/evidence:** `docs/derived/cli.md`, plan index/status, status
  digest, generated governance layers, and this evidence file.


## F1/F2 Follow-up Implementation (local, 2026-12-27)

- **F1 — presentation cleanup, inline link segments, task blocks:**
  `polyorch_core::event_log::LogRecord` now carries `segments: Vec<LogSegment>`
  (`text` + optional `LogLink`); `format_record` joins timestamp + segments and
  never appends a tail link suffix. Compact action tokens (`cpp#build`), artifact
  id tokens printed once, short `↗ stdout`/`↗ stderr` task log markers, inline
  `runDir`/`provenance` tokens, and sanitized invalid-path fallbacks replace
  duplicated `ref=`/path suffixes. Full-screen `LogBuffer` owns bounded
  task-id-keyed open-block state (`┌`/`│`/`├─`/`└`), wraps/truncates/derives
  hit regions directly from segments, clears block state on completion/clear/
  eviction, and no longer emits a duplicate Logs final-status row. Existing
  warning/error/no-color/release-warning/link/safe-fs/edit-gate tests remain
  green under the new grammar.
- **F2 — live `taskLog` streaming:** `BuildAdapter::run_streaming` (default
  delegates to `run`, raw byte chunk callback) is implemented for
  process/cargo/cmake/python/node/dotnet adapters via the shared scheduler
  streaming seam. `run.rs` owns per-task/per-stream `RedactionStream` chunk
  redaction, UTF-8 lossy line reassembly, 64 KiB line bound with `<truncated>`
  marker, `finish_bytes()` suffix flush and partial-line flush on EOF/failure/
  cancel/timeout before `taskFinished`, and exactly-once emission via
  `meta.streamed`; log files/failure detail/provenance match redacted live
  output. QuickJS script tasks and internal steps remain end-of-task. TUI
  observer delivery uses the bounded channel with backpressure (no
  lifecycle/diagnostic drop and no silent `taskLog` loss). Matrix normalization
  canonically orders each task's live logs by stream (stdout before stderr,
  within-stream order preserved), asserts live/log-file equality per stream and
  rendered-line/segment invariants, and renumbers normalized `seq`; goldens
  refreshed explicitly with `POLYORCH_UPDATE_LOG_GOLDENS=1`.

## Honest Limits

- Hermetic `cpp-deps` cells use fake `vcpkg`/`conan` profiles with the temp copy
  configured as `tool = "system"`; the pinned `vcpkg@2026-11-30` managed-tool
  digest/install path is not recreated hermetically (requires the pinned
  artifact) and remains an optional-smoke/blocked environment item.
- Compiler code links initially cover Cargo/rustc structured error spans mapped
  to existing failure diagnostic `detail.location`; compiler warnings and
  adapters without structured spans remain plain task log text. No diagnostic
  registry codes or machine schemas changed.
- OSC 8 hyperlinks, external editor opening, local-time display, and log
  filter/level/grouping UI remain deferred.
- Optional real smoke run in this environment was honestly blocked (missing
  `uv`/`pnpm`/`dotnet`, `vcpkg`/`conan`, and fresh-copy root legacy
  `.pixi/envs/default` state): `pass=0 fail=0 blocked=49`, never marked PASS.


- F2 live streaming covers sequential/default external command adapter runs.
  Parallel precomputed execution (`--jobs > 1`/`--keep-going`) keeps the
  existing run-level event emission after scheduled task execution, so its
  `taskLog` events are emitted at the end of each task outcome rather than
  interleaved live during worker execution; QuickJS script tasks and pure
  internal steps remain end-of-task by adjudication #13. Raw TTY passthrough is
  rejected for v1.

## Verification Results (2026-12-27, local)

| Check | Command | Result |
|---|---|---|
| Format | `cargo fmt --all -- --check` | rc=0 |
| Clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | rc=0 |
| Workspace tests | `cargo test --workspace --locked` | rc=0; 737 passed, 0 failed/ignored |
| Core projection | `cargo test -p polyorch-core --locked event_log` | 7 passed |
| CLI bin tests | `cargo test -p polyorch-cli --locked --bin polyorch` | 275 passed (includes new warning/color/no-color/link/timestamp/help tests) |
| Adapter location | `cargo test -p polyorch-adapters --locked --test cargo_adapter cargo_compiler_spans_map_to_native_location_and_failure_detail` | 1 passed |
| CLI compiler event | `cargo test -p polyorch-cli --locked --test target_actions cargo_compiler_span_maps_to_failure_diagnostic_detail_location` | 1 passed |
| Example matrix | `cargo test -p polyorch-cli --locked --test example_log_matrix` | 5 passed; 49 execution + 23 capability + 7 failure cells; measured 5.6–6.0 s (<30 s budget) |
| TUI PTY suite | `cargo test -p polyorch-cli --locked --test tui_exec` | 74 passed (includes `tty_fullscreen_release_warning_and_stderr_log_projection`) |
| Smoke policy self-test | `bash scripts/ci/test-examples-real.sh --self-test` | rc=0; missing tool `BLOCKED`, never `PASS`; `--require-all`/unknown selector rejected |
| Real smoke invocation | `PATH="$HOME/.cargo/bin:$PATH" bash scripts/ci/test-examples-real.sh all` | rc=0; `pass=0 fail=0 blocked=49` (tutorial missing `uv pnpm dotnet`; cpp-deps missing `vcpkg conan`; self legacy `.pixi/envs/default` state) |
| Governance gates | `bash scripts/check.sh --strict` | ok=38 fail=0 |
| CI lanes | `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}` | see lane record below |



## Negative Proofs N41-N49 (planted defect -> red -> restore -> green)

All commands were run from the repository root with local crate tests; each
planted edit was restored from an exact backup before the green re-run.

| # | Planted defect | Red observed | Restored green |
|---|---|---|---|
| N41 | Append legacy `  ↗ ref` suffix in `format_record` | `cargo test -p polyorch-core --locked event_log_inline_links_no_duplicate_targets` rc=101 | rc=0 |
| N42 | Drop task-block `┌` indentation prefix | `cargo test -p polyorch-cli --locked --bin polyorch task_blocks_indent_output_artifacts_diagnostics_and_close` rc=101 | rc=0 |
| N43 | Shift inline hit-region column by +40 (break segment hit mapping) | `cargo test -p polyorch-cli --locked --bin polyorch log_link_hit_regions_survive_wrap_scroll_and_resize` rc=101 | rc=0 |
| N44 | Re-add duplicate UI final status row in Logs | `cargo test -p polyorch-cli --locked --bin polyorch ui_final_status_not_duplicated_in_logs` rc=101 | rc=0 |
| N45 | Ignore adapter streaming callback (emit taskLog only end-of-task) | `cargo test -p polyorch-cli --locked --test logging_streaming cli_live_tasklog_first_chunk_arrives_before_child_exit` rc=101 (15 s sentinel timeout) | rc=0 |
| N46 | Skip streaming `RedactionStream` in live push (secret leaks across chunks) | `cargo test -p polyorch-cli --locked --test logging_streaming live_tasklog_preserves_redaction_across_chunk_boundaries` rc=101 | rc=0 |
| N47 | Re-emit full output after streaming (`if true` in `emit_task_logs`) | `cargo test -p polyorch-cli --locked --test logging_streaming live_tasklog_no_duplicate_final_emission` rc=101 | rc=0 |
| N48 | Make `ProcessAdapter::run_streaming` silently fall back to `run` | `cargo test -p polyorch-adapters --locked --test streaming process_adapter_streams_live_stdout_stderr` rc=101 | rc=0 |
| N49 | Revert TUI observer to dropping `try_send` under channel backpressure | `cargo test -p polyorch-cli --locked --test tui_exec tty_live_high_volume_output_stays_responsive` rc=101 (20 s timeout; lifecycle rows dropped) | rc=0 |

## F1/F2 Verification Results (2026-12-27, local)

| Check | Command | Result |
|---|---|---|
| Format | `cargo fmt --all -- --check` | rc=0 |
| Clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | rc=0 |
| Workspace tests | `cargo test --workspace --locked` | rc=0; 778 passed, 0 failed/ignored |
| Core projection | `cargo test -p polyorch-core --locked event_log` | 11 passed (F1 inline/task-block tests included) |
| CLI bin tests | `cargo test -p polyorch-cli --locked --bin polyorch` | 286 passed |
| Log layout integration | `cargo test -p polyorch-cli --locked --test logging_layout` | 4 passed |
| Adapter streaming | `cargo test -p polyorch-adapters --locked`; `cargo test -p polyorch-adapters --locked --test streaming` | all adapter suites passed; streaming 7 passed |
| CLI live streaming | `cargo test -p polyorch-cli --locked --test logging_streaming` | 12 passed |
| Example matrix | `cargo test -p polyorch-cli --locked --test example_log_matrix` | 5 passed; 49 execution + 23 capability + 7 failure cells; normalized goldens refreshed; measured 6.7–7.1 s (<30 s budget) |
| TUI PTY suite | `cargo test -p polyorch-cli --locked --test tui_exec` | 77 passed (includes 3 new live PTY tests) |
| Smoke policy self-test | `bash scripts/ci/test-examples-real.sh --self-test` | rc=0; missing tool `BLOCKED`, never `PASS` |
| Governance gates | `bash scripts/check.sh --strict` | ok=38 fail=0 |
| CI lanes | `bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}` | see lane record below |

### Lane Record

All six local lanes passed sequentially 2026-12-27 after final code/docs
sync: `fast` PASS, `msrv` PASS, `integration` PASS, `security` PASS, `system`
PASS, `perf` PASS. No remote CI claim is made.

All six local lanes were re-run after F1/F2 implementation and passed
sequentially 2026-12-27: `fast` PASS, `msrv` PASS, `integration` PASS,
`security` PASS, `system` PASS, `perf` PASS. No remote CI claim is made.

## Negative Proofs N28-N40 (planted defect -> red -> restore -> green)

All commands were run from the repository root with local crate tests; each
planted edit was restored from an exact backup before the green re-run.

| # | Planted defect | Red observed | Restored green |
|---|---|---|---|
| N28 | Project task diagnostics as `LogSeverity::Error` | `cargo test -p polyorch-core --locked event_log_tone_matrix` rc=101; `cargo test -p polyorch-cli --locked --bin polyorch warning_diagnostic_renders_yellow_and_error_red` rc=101 | both rc=0 |
| N29 | Reintroduce `success`/`failed` substring tone heuristics on taskLog | `cargo test -p polyorch-core --locked event_log_substrings_never_change_classification` rc=101; CLI `task_log_stderr_stream_and_success_substring_style` rc=101 | both rc=0 |
| N30 | Drop diagnostic severity token from human output | CLI `no_color_keeps_textual_severity_and_no_ansi` rc=101 | rc=0 |
| N31 | Skip one discovered matrix execution cell | `cargo test -p polyorch-cli --locked --test example_log_matrix example_action_matrix_coverage_is_complete` rc=101 | rc=0 |
| N32 | Drop `verb` from task event identity | `cargo test -p polyorch-cli --locked --test example_log_matrix all_example_actions_match_log_contract_matrix` rc=101 | rc=0 |
| N33 | Append `[drift]` to canonical rendered log format | `cargo test -p polyorch-cli --locked --test example_log_matrix example_action_log_goldens_match_normalized_contract` rc=101 | rc=0 |
| N34 | Missing-tool smoke path prints/counts `PASS` | `bash scripts/ci/test-examples-real.sh --self-test` rc=1 (`missing tool was not reported BLOCKED`) | rc=0 |
| N35 | Drop warning diagnostics from runFinished projection | CLI `run_finished_release_guard_warnings_stay_warning_not_error` rc=101 | rc=0 |
| N36 | Drop skipped lifecycle rows from failure fixture report | CLI matrix `example_action_failure_and_skip_log_contract` rc=101 | rc=0 |
| N37 | Force timestamp token to `-` | core `event_log_timestamp_prefix_and_fallback` rc=101; CLI `timestamp_prefix_renders_utc_full_date` rc=101 | both rc=0 |
| N38 | Accept non-validated location paths into Code links | core `event_log_link_projection_and_validation` rc=101; CLI `log_links_reject_escape_control_and_osc_payloads` rc=101 | both rc=0 |
| N39 | Disable keyboard link navigation (`n`/`p`) and separately enable editing on link jump | CLI `log_links_mouse_and_keyboard_jump_ref_artifact_log_and_provenance` rc=101 and `log_link_code_jump_opens_readonly_preview_and_respects_edit_gate` rc=101; bypass run rc=101 | each rc=0 |
| N40 | Return `None` for rustc span location extraction | `cargo test -p polyorch-adapters --locked --test cargo_adapter cargo_compiler_spans_map_to_native_location_and_failure_detail` rc=101; CLI target actions compiler-span test rc=101 | both rc=0 |
