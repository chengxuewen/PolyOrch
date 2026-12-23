# D80 Full-Screen TUI Acceptance Evidence

> Date: 2026-12-23 (branch `next`, local Linux x64 host)
> Plan: [`../plans/d80-fullscreen-tui/PLAN.md`](../plans/d80-fullscreen-tui/PLAN.md)
> Implementation commits: `b341b6f`, `3f135fd`, `6082d79`, plus the Task 4
> docs/evidence commit containing this file.
> Scope: `polyorch tui` full-screen interactive targets frontend, `--plain`/disabled line
> fallback, dependency/license/MSRV plumbing, wrapper/help/docs, and automated acceptance.
> No push, public v0.1.0 tag/release, or GitHub-hosted CI result is claimed.

## Review Closure

- User adjudication D80 (2026-12-23): ratatui 0.29 + crossterm 0.28.1, single signal owner,
  bounded worker/channel/logs, RAII terminal restore/panic hook, cancel escalation, and
  targets-only first-version scope.
- Expert-panel round 1 (four roles: correctness, evidence, security/operations,
  docs/contract): Blocking/High findings on signal ownership, cancel latching/escalation,
  terminal partial-init/panic cleanup, MSRV `instability` pin, license allowlist width,
  PTY winsize/controlling TTY, and test gaps were written back into the plan.
- Expert-panel round 2 (fresh context, same four roles): **no Blocking findings**;
  remaining High/Medium items (secret fixture via `task:secret`, `setsid`/`TIOCSCTTY`,
  bounded poll reader/drain, `ChildPidGuard`/draw-error/panic cleanup, EINTR/retry,
  worker panic suppression, SPDX malformed/legacy cases, sanitizer format controls, docs
  budget baseline) were written back and implemented.
- User required complete automated test/acceptance coverage; A1-A13 matrix and Definition
  of Done were added and executed below.

## Automated Test & Acceptance Matrix Results

Commands were run from the repository root with the pinned toolchain (`rust-toolchain.toml`,
default 1.100.1) and the locked MSRV graph (`instability 0.3.10`).

| ID | Requirement | Recorded evidence | Result |
|---|---|---|---|
| A1 | One crossterm 0.28.1, ratatui 0.29, locked instability 0.3.10, MSRV 1.85 | `cargo tree -p polyorch-cli -i crossterm` -> `crossterm v0.28.1` under `ratatui v0.29.0`; `Cargo.lock` instability `0.3.10`; `bash scripts/ci/run-lane.sh msrv` -> PASS | PASS |
| A2 | SPDX `WITH`-aware license gate; accepts real `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` and legacy `/`; rejects malformed/unknown/exception misuse | `python3 scripts/ci/dependency_license_manifest.py --self-test`; `python3 scripts/ci/check-licenses.py --self-test`; `python3 scripts/ci/check-licenses.py`; manifest includes ratatui/crossterm/linux-raw-sys/rustix/wasi | PASS |
| A3 | TTY+enabled full-screen default; non-TTY/CI/TERM/dry-run/`--plain` line fallback; `--plain` never forwarded; wrapper preserves TTY | `tui_exec::tests::child_args_never_forward_plain_flag`; `tui_exec::tests::gate_precedence_and_reasons_are_exact`; `tty_line_fallback_never_enters_alt_screen`; `tty_wrapper_tui_enters_fullscreen`; `tty_fullscreen_renders_workspace_and_restores`; gating matrix PTY tests | PASS |
| A4 | Missing manifest leaves terminal untouched; describe failure shows `?` + sanitized Events; empty workspace keys safe; partial-init/draw errors restore | `tty_fullscreen_missing_manifest_fails_before_terminal`; `tty_fullscreen_empty_workspace_usable`; `tty_fullscreen_draw_error_restores_terminal`; `tui_fullscreen::tests::describe_error_marks_unknown_adapter_and_sanitizes_event`; `terminal_session_partial_init_rolls_back` | PASS |
| A5 | Shell panes/header/events/footer; idle q/Ctrl-C exit 0; alt-screen enter/leave; termios restore; panic restore | `tty_fullscreen_renders_workspace_and_restores`; `tty_fullscreen_idle_ctrl_c_exits_zero`; `tty_fullscreen_panic_restores_terminal`; termios baseline assertions in PTY helper | PASS |
| A6 | Navigation/focus/scroll/help toggle/resize/tiny+zero layout safety | `tui_fullscreen::tests::navigation_focus_scroll_and_help_transitions`, `layout_helpers_are_safe_for_tiny_and_zero_areas`, `draw_renders_shell_and_help_without_panicking_at_small_sizes` (40x10, 1x1, 0x0 layout), `log_buffer_visible_clamps_for_empty_short_and_long_logs`; `tty_fullscreen_navigates_help_and_resizes` (SIGWINCH 60x18/100x30) | PASS |
| A7 | Background execution success/failure/live events/state/status; exit-7 failure keeps UI usable | `tty_fullscreen_executes_targets_and_updates_state` (alpha/beta, `j`,`b`, markers, `[ok]`, `build target:beta exited 0`); `tty_fullscreen_failure_target_stays_usable` (`exit 7` -> `[failed]`, `build target:bad exited 1`, q exit 0) | PASS |
| A8 | Cancel x/Ctrl-C/q/early latch; SIGINT-ignoring group sweep; pipe-holding descendant bounded Done; no orphans; UI usable after x | `tty_fullscreen_cancel_x_stays_usable`; `tty_fullscreen_cancel_ctrl_c_stays_usable`; `tty_fullscreen_q_during_run_cancels_and_reaps_exits_zero`; `tty_fullscreen_early_cancel_after_b_still_cancels`; `tty_fullscreen_cancel_ignores_sigint_and_escalates_or_sweeps_group`; `tty_fullscreen_pipe_holding_descendant_bounded_done`; `tui_fullscreen::tests::cancel_state_retries_and_escalates_on_synthetic_clock`; pid-gone assertions | PASS |
| A9 | Single signal owner idle/active SIGINT/SIGTERM/SIGHUP; worker/UI panic cleanup; restore | `tty_fullscreen_external_signals_idle_exit_one_and_restore` (all three signals); `tty_fullscreen_external_sigterm_active_reaps_group`; `tty_fullscreen_worker_panic_cleans_group_and_stays_usable`; `tty_fullscreen_ui_panic_after_child_start_restores_and_kills_group`; `run_stream_external_mode_does_not_install_signal_handlers`; termios assertions | PASS |
| A10 | Secret canary redacted; ANSI/OSC/C1/CR/bidi/format/non-UTF-8/malformed/crash fallback safe | `tty_fullscreen_secret_canary_stays_redacted` (`task:secret`; `<redacted:SECRET_VAL>`, no plaintext in screen/raw); `tty_fullscreen_safety_sanitizes_control_and_non_utf8_output` (`\x1b[31m`, `\u{009B}`, `\rX`, `\u{202E}`, replacement char); `tty_fullscreen_child_crash_fallback_remains_usable`; `tui::tests::terminal_sanitizer_escapes_format_and_bidi_controls_exactly`; `render_event_line_*` unit tests | PASS |
| A11 | Channel/log bounds/fairness: backpressure, 5000-line/8 MiB cap, <=256 drain/tick, flush-before-Done, write-failure group kill | `event_writer_splits_lines_and_flushes_partial_on_drop`; `event_writer_applies_bounded_channel_backpressure`; `log_buffer_retains_bounded_lines_and_bytes`; `drain_caps_per_tick_and_flushes_lines_before_done`; `run_stream_write_failure_kills_group_within_bounds`; `tty_fullscreen_continuous_output_stays_responsive` | PASS |
| A12 | Docs/wrapper/READMEs/outline/modules/architecture/PLAN/status match behavior; Client ordering preserved; budgets | `cargo test -p polyorch-cli --test tui_view --test t2b_tui --test t2c_ide`; `bash scripts/check-entry.sh --self-test`, `bash scripts/check-entry.sh`; `check-docs-links.py`; `check-doc-examples.py`; `check-conventions.py`; `context-budget-check.py` (`status.md` 7784/8000 B, `AGENTS.md` <=16384 B) | PASS |
| A13 | Repo gates/lanes clean; no ignored new tests; line-mode regressions guarded; evidence recorded | full verification commands below; `cargo test --workspace --locked` rc=0 (46 result groups, 313 passed, 40 targets, 0 failed/ignored); six lanes PASS; `check.sh --strict` 38 legs; this file | PASS |

## Exact Verification Commands and Results (2026-12-23)

```bash
python3 scripts/check-docs-links.py --self-test && python3 scripts/check-docs-links.py
python3 scripts/ci/check-doc-examples.py --self-test && python3 scripts/ci/check-doc-examples.py
python3 scripts/check-conventions.py
python3 scripts/ci/dependency_license_manifest.py --self-test
python3 scripts/ci/check-licenses.py --self-test && python3 scripts/ci/check-licenses.py
python3 scripts/context-budget-check.py
python3 scripts/scripts_lint.py
bash scripts/check-entry.sh --self-test && bash scripts/check-entry.sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo tree -p polyorch-cli -i crossterm
cargo test --workspace --locked
bash scripts/check.sh --strict
bash scripts/ci/run-lane.sh fast
bash scripts/ci/run-lane.sh msrv
bash scripts/ci/run-lane.sh integration
bash scripts/ci/run-lane.sh security
bash scripts/ci/run-lane.sh system
bash scripts/ci/run-lane.sh perf
```

Observed results: fmt/clippy clean (`-D warnings`); `cargo tree -i crossterm` shows one
`crossterm v0.28.1` -> `ratatui v0.29.0`; `cargo test --workspace --locked` rc=0 with
46 `test result: ok` groups (313 passed, 40 compiled test targets, 0 failed, 0 ignored);
`tui_exec` PTY/unit integration test target 36 passed; `polyorch` unit test binary 42
passed (16 `tui_fullscreen::tests`, 11 `tui_exec::tests` including new write-failure and
External signal-handler checks); `tui_view` 2 passed, `t2b_tui` 1 passed, `t2c_ide` 1
passed; `check.sh --strict` `ok=38 skip=0 optional_skip=0 fail=0`; six lanes
`fast/msrv/integration/security/system/perf` all PASS locally with the locked MSRV 1.85
graph; `check-entry` and license/schema/diagnostic/doc gates PASS.

## Planted-Mutation Negative Proofs

Each proof temporarily planted a defect, observed the named check/test fail, reverted the
file, and re-ran the same check/test green. Temporary edits were not committed.

| Proof | Planted defect | Observed red | Reverted green |
|---|---|---|---|
| (a) dispatcher `--plain` | Changed `tui::serve` dispatch from `if !flags.plain && disabled.is_none()` to `if disabled.is_none()` | `tty_line_fallback_never_enters_alt_screen` FAILED (rc=101; alt screen entered under `--plain`) | PASS (rc=0) |
| (b) terminal restore | Made `TerminalSession::restore` return immediately | `tty_fullscreen_renders_workspace_and_restores` FAILED (`missing alt leave`; restore assertion red) | PASS (rc=0) |
| (c) secret redaction | Made `SecretRedactor::redact_bytes` return input unchanged (`if true { return input.to_vec(); }`) | `tty_fullscreen_secret_canary_stays_redacted` FAILED (rc=101; secret assertion red) | PASS (rc=0) |
| (d) malformed license | Changed `ratatui` manifest license to `Apache-2.0 WITH` | `dependency_license_manifest.py` rc=1: `disallowed/unknown license for ratatui 0.29.0: Apache-2.0 WITH` | PASS (rc=0) |
| (e) instability/MSRV | Updated lock to `instability 0.3.14` (`cargo update -p instability --precise 0.3.14 --offline`) | `run-lane.sh msrv` rc=1: `instability@0.3.14 requires rustc 1.88`, `darling@0.24.1 requires rustc 1.88.0`, lane FAIL | Restored `instability 0.3.10`; msrv lane PASS (rc=0) |
| (f) budget overflow | Appended 200 bytes to `status.md`, then separately to `AGENTS.md` | `context-budget-check.py` rc=1: `status.md 8192 > 8000`; with AGENTS mutation `AGENTS.md 16569 > 16384` | Restored both; `--write` + check PASS (rc=0) |

Additional acceptance guards run continuously: `tui_fullscreen::tests` includes
`terminal_session_restore_is_idempotent`, `terminal_session_partial_init_rolls_back`,
`event_writer_splits_lines_and_flushes_partial_on_drop`,
`event_writer_applies_bounded_channel_backpressure`,
`cancel_state_retries_and_escalates_on_synthetic_clock`,
`drain_caps_per_tick_and_flushes_lines_before_done`,
`service_running_exits_on_pending_quit_after_done`, `log_buffer_visible_*`,
`layout_helpers_are_safe_for_tiny_and_zero_areas`, and `detail_lines_*`; PTY tests use
unique temp workspaces/PTYs, `setsid`+`TIOCSCTTY`, fixed 100x30 winsize, termios baseline
probes, explicit deadlines/Drop cleanup, and screen-token waits (no blind synchronization
sleeps).

## Known Limitations

- Tested platform is Linux x64; other platforms/runners remain deferred (existing
  G2c/T2C status).
- First full-screen version lists/executes targets only (`target:<id>`); task selectors
  remain CLI/`--plain` line-mode functionality. No agent chat, server/client split,
  mouse UI, markdown/diff editor, Web UI, or IDE/LSP surface.
- `shortcut:` documented in `tui_exec.rs`: a descendant that escapes the child process
  group via `setsid` and holds inherited pipes is outside the TUI streaming runner's
  cleanup guarantee; existing scheduler/subreaper/PDEATHSIG tasks remain responsible.
- Terminal raw/alternate-screen restore is covered on normal/cancel/signal/panic/draw-
  error paths; host terminals that ignore ANSI sequences or violate termios semantics
  are not emulated.
- No remote CI run, public v0.1.0 tag, or release artifact was produced; all results are
  local evidence on branch `next`.
