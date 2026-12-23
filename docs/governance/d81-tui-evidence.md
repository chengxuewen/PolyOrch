# D81 TUI Usability Evidence (2026-12-23)

> Local verification record for `docs/plans/d81-tui-usability/PLAN.md` (D81).
> All results below were observed on branch `next`; no remote push, public release,
> or remote CI claim is made. Known limits: Linux x64 only; mouse capture intercepts
> terminal selection (documented copy-paste tradeoff with `--no-mouse`/Shift/Option);
> `Used by` is the direct graph-edge reverse index while CLI `dependents` remains the
> transitive query; no arbitrary shell/parameters in palette/filter; D80 setsid-escape
> `shortcut:` remains; `SIGSTOP` is uncatchable (Ctrl-Z/SIGTSTP controlled suspend).

## Implementation Commits (Tasks 1-5)

- `cb2cd90` feat(tui): add mouse session lifecycle and fallback flags
- `ed948ac` feat(tui): add workspace outline model with tasks and references
- `6098a8e` feat(tui): add responsive layout, focus, styles and status hints
- `f4e76b0` feat(tui): add wrappable logs, details scroll and mouse scrollbars
- `5e0273b` feat(tui): add filter, help and action palette modals
- Task 6 (this commit): docs/wrapper/README/tutorials/decisions/status/AGENTS/evidence

Direct dependency added: `unicode-width 0.2` (already present transitively in lock;
license manifest already lists MIT OR Apache-2.0; license checks pass).

## Final Verification Commands and Counts

- `python3 scripts/check-docs-links.py --self-test && python3 scripts/check-docs-links.py` -> PASS
- `python3 scripts/ci/check-doc-examples.py --self-test && python3 scripts/ci/check-doc-examples.py` -> PASS
- `python3 scripts/check-conventions.py` -> ok (C1/C2/C5/C6)
- `python3 scripts/ci/dependency_license_manifest.py --self-test` -> PASS
- `python3 scripts/ci/check-licenses.py --self-test && python3 scripts/ci/check-licenses.py` -> PASS
- `python3 scripts/context-budget-check.py` -> ok (instructions=53466/65536 bytes; status.md 7726/8000; AGENTS.md 16348/16384; trim targets met)
- `python3 scripts/scripts_lint.py` -> PASS
- `bash scripts/check-entry.sh --self-test && bash scripts/check-entry.sh` -> both PASS (self-test plants missing tui help term red)
- `cargo fmt --all -- --check` -> PASS
- `cargo clippy --workspace --all-targets --locked -- -D warnings` -> PASS
- `cargo test --workspace --locked` -> rc=0; 46 result groups ok; 389 passed, 0 failed, 0 ignored; 46 test targets (default parallel)
- `bash scripts/check.sh --strict` -> ok=38 skip=0 optional_skip=0 fail=0
- Six lanes (`bash scripts/ci/run-lane.sh {fast,msrv,integration,security,system,perf}`) -> all PASS locally (2026-12-23)
- `cargo test -p polyorch-cli --test tui_view --test t2b_tui --test t2c_ide` -> PASS (includes `tui_contract_docs_match_implemented_markers`, `docs_no_stale_targets_only_tui_wording`, preserved `Client ordering` MCP->TUI->IDE check)
- TUI unit/PTY counts: 73 `tui_fullscreen::tests` unit tests pass; 53 `tests/tui_exec.rs` tests pass (`--test-threads=1`: 53 passed; default workspace parallel also passes).

## B1-B9 Acceptance Mapping

- **B1 Session/mouse lifecycle:** `terminal_session_restore_is_idempotent`, `terminal_session_partial_init_rolls_back`, `terminal_session_mouse_failure_degrades_and_cleans_up`, `terminal_session_no_mouse_never_enables_capture`, `terminal_session_restore_failure_continues_cleanup`, `color_enabled_precedence`, `child_args_never_forward_plain_mouse_or_color`; PTY `tty_fullscreen_no_mouse_fallback`, `tty_fullscreen_no_mouse_panic_has_no_mouse_bytes`, `tty_fullscreen_mouse_capture_failure_falls_back`, `tty_fullscreen_restore_disables_all_mouse_modes`, `tty_fullscreen_suspend_resume_ctrl_z_and_sigtstp`, `tty_fullscreen_suspend_resume_sigterm_while_stopped`, `tty_fullscreen_suspend_running_refused`, `suspend_reenter_failure_reports_error_and_exits_one` — PASS.
- **B2 Modal/key state machine:** `modal_key_precedence_matrix`, `filter_typing_includes_global_letters_and_updates_counts`, `filter_mouse_click_selects_and_wheel_scrolls_only`, `help_scrolls_resets_clamps_on_resize`, `footer_status_and_hints_persist_together`, `footer_mouse_label_pinned_and_hints_tokens_fit`, `click_outside_modal_is_consumed_without_fallthrough`, `status_lifetime_and_modal_prompt_priority`, `modal_prompts_sanitize_control_and_bidi_input`; PTY `tty_fullscreen_help_scroll_and_key_precedence`, `tty_fullscreen_filter_input_and_modal_keys` — PASS.
- **B3 Workspace model/references/tasks:** `workspace_snapshot_handles_target_task_same_id`, `reference_normalization_handles_verb_artifact_diamond_and_dedupe`, `outline_flatten_expand_collapse_section_and_group_rules`, `outline_filter_preserves_references_and_counts`, `filter_matches_only_id_selector_kind_not_adapter`, `outline_reference_jump_and_inert_ref_status`, `lazy_describe_cache_and_error_event`, `graph_load_failure_keeps_tui_usable_and_logs_error`, `task_execution_request_and_disabled_target_verbs`, `refresh_preserves_selection_states_logs_filter_expansion`, `refresh_refuses_while_running`, `refresh_keeps_old_model_on_graph_error`, `node_state_updates_by_key_when_filtered`, `task_run_uses_external_engine_cancel_reap`, `detail_lines_render_all_fields_with_dashes_for_absent`; PTY `tty_fullscreen_workspace_outline_tasks`, `tty_fullscreen_filter_refresh_tasks` — PASS.
- **B4 Layout/focus/status/styles:** `layout_responsive_boundaries`, `focus_order_and_visible_fallback_all_modes`, `draw_renders_shell_and_help_without_panicking_at_small_sizes`, `focus_title_prefix_and_style_cells`, `draw_color_and_no_color_cells_and_tokens`, `empty_state_hints_for_targets_tasks_filter_and_events`, `dirty_draw_not_enabled_by_idle_poll`, `force_deadline_renders_notice_before_exit`; PTY `tty_fullscreen_navigates_help_and_resizes`, `tty_fullscreen_focus_cycle_and_footer_hints` — PASS.
- **B5 Logs/details:** `wrap_line_display_width_cjk_emoji_combining_and_edge_cases`, `log_layout_cache_incremental_append_evict_and_zero_rewrap_per_draw`, `log_follow_paused_anchor_survives_append_eviction_and_resize`, `log_wrap_toggle_clamps_anchor_and_indicators`, `log_scrollbar_drag_sets_paused_anchor`, `details_scroll_wraps_clamps_and_resets_on_selection`, `large_log_5000_lines_responsive_below_budget`; PTY `tty_fullscreen_log_follow_wrap_and_details_scroll`, `tty_fullscreen_continuous_output_stays_responsive` — PASS.
- **B6 Mouse/scrollbars:** `outline_hit_test_respects_scroll_offset_and_expansion_and_expander`, `scrollbar_geometry_thumb_track_drag_and_track_click`, `scrollbar_hit_priority_blocks_row_selection`, `scrollbar_drag_cancel_on_geometry_changes`, `wheel_scrolls_hovered_pane_without_focus_change`, `palette_hit_test_uses_filtered_scrolled_rows`, `palette_popup_geometry_hit_rects`, `out_of_range_and_non_left_mouse_ignored`; PTY `tty_fullscreen_outline_mouse_select_expand_reference`, `tty_fullscreen_mouse_wheel_and_scrollbar_drag_track_click`, `tty_fullscreen_no_mouse_scrollbar_indicator_and_drag_ignored` — PASS.
- **B7 Action Palette:** `action_registry_covers_initial_actions_and_disabled_reasons`, `palette_filter_select_execute_disabled_and_no_results`, `palette_clean_requires_confirmation_and_no_quit`, `palette_confirm_cancels_on_selection_change`, `palette_typing_does_not_trigger_global_keys`, `palette_refresh_closes_before_dispatch`, `palette_click_executes_only_filtered_scrolled_rows`, `palette_click_same_clean_row_confirms`, `palette_popup_geometry_hit_rects`; PTY `tty_fullscreen_action_palette_keyboard_and_mouse`, `tty_fullscreen_filter_input_and_modal_keys` — PASS.
- **B8 Docs/wrapper/budgets:** `tui_view` contract + stale-wording tests; `scripts/check-entry.sh --self-test` + main; docs links/doc examples/conventions/context-budget; `status.md` 7726/8000 and `AGENTS.md` 16348/16384; this evidence file with 55 proofs below — PASS.
- **B9 Full gates/lanes:** fmt/clippy/workspace tests/check.sh --strict 38 legs/six lanes PASS; D80 line/fullscreen/PTY/signal/secret/safety tests remain green; no new `#[ignore]`; default parallel workspace tests pass.

## Planted-Mutation Negative Proofs (55/55 observed red then reverted green)

Each proof planted exactly one defect, ran the single named check to observe red (rc != 0),
restored the file byte-for-byte, and reran the same check to observe green (rc = 0).
Commands below are exact; snippets show the first red failure line.


### Proof 1: Omit mouse disable in normal restore

- Defect: TerminalSession::restore omit disable_mouse
- Command: `cargo test --locked -p polyorch-cli --test tui_exec tty_fullscreen_restore_disables_all_mouse_modes -- --test-threads=1`
- Red: rc=101 (1.37s) — `test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 52 filtered out; finished in 0.08s`
- Revert + Green: rc=0 (1.85s)

### Proof 2: Omit mouse disable tokens in panic bytes

- Defect: emergency_restore omit mouse disable write
- Command: `cargo test --locked -p polyorch-cli --test tui_exec tty_fullscreen_restore_disables_all_mouse_modes -- --test-threads=1`
- Red: rc=101 (1.6s) — `test pty::tty_fullscreen_restore_disables_all_mouse_modes ... FAILED`
- Revert + Green: rc=0 (1.97s)

### Proof 3: Emit mouse-disable bytes in `--no-mouse` panic

- Defect: emergency_restore always write mouse disable
- Command: `cargo test --locked -p polyorch-cli --test tui_exec tty_fullscreen_no_mouse_panic_has_no_mouse_bytes -- --test-threads=1`
- Red: rc=101 (1.24s) — `9Hmouse:off\u{1b}[30;89H(--no-mouse)\u{1b}[39m\u{1b}[49m\u{1b}[0m\u{1b}[?25l\u{1b}[?1006l\u{1b}[?1015l\u{1b}[?1002l\u{1b}[?1000l\u{1b}[?25h\u{1b}[?1049l\nthread 'main' (2405669) panicked at crates/polyorch-cli/src/tui_fullscreen.rs:4572:25:`
- Revert + Green: rc=0 (1.0s)

### Proof 4: `--no-mouse` ignored / enable_mouse called

- Defect: run forces mouse_requested=true
- Command: `cargo test --locked -p polyorch-cli --test tui_exec tty_fullscreen_no_mouse_fallback -- --test-threads=1`
- Red: rc=101 (0.8s) — `test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 52 filtered out; finished in 0.10s`
- Revert + Green: rc=0 (0.82s)

### Proof 5: Capture failure rollback skipped

- Defect: enter_with omits best-effort disable_mouse
- Command: `cargo test --locked -p polyorch-cli --test tui_exec tty_fullscreen_mouse_capture_failure_falls_back -- --test-threads=1`
- Red: rc=101 (0.96s) — `test pty::tty_fullscreen_mouse_capture_failure_falls_back ... FAILED`
- Revert + Green: rc=0 (0.98s)

### Proof 6: Suspend uses `raise(SIGTSTP)`/wait loop

- Defect: perform_suspend raises SIGTSTP instead of SIGSTOP
- Command: `cargo test --locked -p polyorch-cli --test tui_exec tty_fullscreen_suspend_resume_ctrl_z_and_sigtstp -- --test-threads=1`
- Red: rc=101 (5.72s) — `test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 52 filtered out; finished in 5.07s`
- Revert + Green: rc=0 (0.78s)

### Proof 7: Suspend allowed while running

- Defect: event_loop bypasses running refusal
- Command: `cargo test --locked -p polyorch-cli --test tui_exec tty_fullscreen_suspend_running_refused -- --test-threads=1`
- Red: rc=101 (5.73s) — `test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 52 filtered out; finished in 5.11s`
- Revert + Green: rc=0 (1.29s)

### Proof 8: Pending SIGTERM lost on resume

- Defect: perform_suspend clears TERMINATE_REQUESTED
- Command: `cargo test --locked -p polyorch-cli --test tui_exec tty_fullscreen_suspend_resume_sigterm_while_stopped -- --test-threads=1`
- Red: rc=101 (10.66s) — `test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 52 filtered out; finished in 10.08s`
- Revert + Green: rc=0 (0.72s)

### Proof 9: Suspend re-enter failure not reported/exit 1

- Defect: report_suspend_error returns 0 without report
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::suspend_reenter_failure_reports_error_and_exits_one -- --test-threads=1`
- Red: rc=101 (0.62s) — `r_failure_reports_error_and_exits_one ... FAILED`
- Revert + Green: rc=0 (0.62s)

### Proof 10: Outline click ignores scroll offset

- Defect: outline_click omits outline_scroll offset
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::outline_hit_test_respects_scroll_offset_and_expansion_and_expander -- --test-threads=1`
- Red: rc=101 (0.63s) — `thread 'tui_fullscreen::tests::outline_hit_test_respects_scroll_offset_and_expansion_and_expander' (2409937) panicked at crates/polyorch-cli/src/tui_fullscreen.rs:6598:9:`
- Revert + Green: rc=0 (0.62s)

### Proof 11: Outline click ignores expander glyph

- Defect: outline_click sets expander_hit=false
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::outline_hit_test_respects_scroll_offset_and_expansion_and_expander -- --test-threads=1`
- Red: rc=101 (0.62s) — `der ... FAILED`
- Revert + Green: rc=0 (0.75s)

### Proof 12: Reference jump/inert reference handling wrong

- Defect: inert reference jump omits status error
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::outline_reference_jump_and_inert_ref_status -- --test-threads=1`
- Red: rc=101 (1.09s) — `_jump_and_inert_ref_status ... FAILED`
- Revert + Green: rc=0 (1.14s)

### Proof 13: Reverse normalization drops `#verb`

- Defect: parse_reference_target keeps #verb suffix
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::reference_normalization_handles_verb_artifact_diamond_and_dedupe -- --test-threads=1`
- Red: rc=101 (0.73s) — `thread 'tui_fullscreen::tests::reference_normalization_handles_verb_artifact_diamond_and_dedupe' (2411724) panicked at crates/polyorch-cli/src/tui_fullscreen.rs:5048:9:`
- Revert + Green: rc=0 (0.77s)

### Proof 14: Reverse normalization drops artifact producer

- Defect: normalize_reference skips artifact prefix
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::reference_normalization_handles_verb_artifact_diamond_and_dedupe -- --test-threads=1`
- Red: rc=101 (0.74s) — `thread 'tui_fullscreen::tests::reference_normalization_handles_verb_artifact_diamond_and_dedupe' (2412318) panicked at crates/polyorch-cli/src/tui_fullscreen.rs:5052:9:`
- Revert + Green: rc=0 (0.75s)

### Proof 15: Reverse normalization dedupe/order wrong

- Defect: graph_edges_reverse reverses sorted dependents
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::reference_normalization_handles_verb_artifact_diamond_and_dedupe -- --test-threads=1`
- Red: rc=101 (1.55s) — `assertion `left == right` failed`
- Revert + Green: rc=0 (1.48s)

### Proof 16: Bare id used for same target/task id collisions

- Defect: parse_reference_target maps task to Target kind
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::workspace_snapshot_handles_target_task_same_id -- --test-threads=1`
- Red: rc=101 (0.73s) — `thread 'tui_fullscreen::tests::workspace_snapshot_handles_target_task_same_id' (2412911) panicked at crates/polyorch-cli/src/tui_fullscreen.rs:5011:9:`
- Revert + Green: rc=0 (0.74s)

### Proof 17: Task `b/t/p/c` allowed to execute

- Defect: exec_plan_for_selection allows task build
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::task_execution_request_and_disabled_target_verbs -- --test-threads=1`
- Red: rc=101 (0.72s) — `thread 'tui_fullscreen::tests::task_execution_request_and_disabled_target_verbs' (2413503) panicked at crates/polyorch-cli/src/tui_fullscreen.rs:5483:51:`
- Revert + Green: rc=0 (0.83s)

### Proof 18: Task `r` uses wrong selector

- Defect: task run plan selector uses bare id
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::task_execution_request_and_disabled_target_verbs -- --test-threads=1`
- Red: rc=101 (0.8s) — `quest_and_disabled_target_verbs ... FAILED`
- Revert + Green: rc=0 (0.84s)

### Proof 19: Details dependents sourced wrong/missing

- Defect: detail_lines_for_node emits dependents: -
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::detail_lines_render_all_fields_with_dashes_for_absent -- --test-threads=1`
- Red: rc=101 (0.81s) — `assertion `left == right` failed`
- Revert + Green: rc=0 (0.75s)

### Proof 20: Filter hides reference children

- Defect: flatten_rows skips expansion when filter non-empty
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::outline_filter_preserves_references_and_counts -- --test-threads=1`
- Red: rc=101 (0.81s) — `i_fullscreen::tests::outline_filter_preserves_references_and_counts' (2415292) panicked at crates/polyorch-cli/src/tui_fullscreen.rs:5209:9:`
- Revert + Green: rc=0 (0.76s)

### Proof 21: Filter counts/visible totals wrong

- Defect: Row::Section visible uses total id count
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::outline_filter_preserves_references_and_counts -- --test-threads=1`
- Red: rc=101 (1.2s) — `thread 'tui_fullscreen::tests::outline_filter_preserves_references_and_counts' (2418896) panicked at crates/polyorch-cli/src/tui_fullscreen.rs:5201:9:`
- Revert + Green: rc=0 (1.14s)

### Proof 22: Filter matches lazy-loaded adapter history

- Defect: node_matches_filter includes cached adapter
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::filter_matches_only_id_selector_kind_not_adapter -- --test-threads=1`
- Red: rc=101 (1.75s) — `filter_matches_only_id_selector_kind_not_adapter ... FAILED`
- Revert + Green: rc=0 (1.72s)

### Proof 23: Filter-mode mouse click/wheel wrong

- Defect: filter mouse click leaves filter_active true
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::filter_mouse_click_selects_and_wheel_scrolls_only -- --test-threads=1`
- Red: rc=101 (1.67s) — `n::tests::filter_mouse_click_selects_and_wheel_scrolls_only ... FAILED`
- Revert + Green: rc=0 (1.64s)

### Proof 24: Refresh loses node states

- Defect: apply_refresh clears states map
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::refresh_preserves_selection_states_logs_filter_expansion -- --test-threads=1`
- Red: rc=101 (1.87s) — `er_expansion ... FAILED`
- Revert + Green: rc=0 (1.8s)

### Proof 25: Refresh loses filter query

- Defect: apply_refresh clears filter_query
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::refresh_preserves_selection_states_logs_filter_expansion -- --test-threads=1`
- Red: rc=101 (1.72s) — `filter_expansion ... FAILED`
- Revert + Green: rc=0 (1.95s)

### Proof 26: Refresh loses expansion state

- Defect: apply_refresh clears expanded map
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::refresh_preserves_selection_states_logs_filter_expansion -- --test-threads=1`
- Red: rc=101 (1.98s) — `ion_states_logs_filter_expansion ... FAILED`
- Revert + Green: rc=0 (1.92s)

### Proof 27: Refresh allowed while running

- Defect: refresh_from_queries skips running check
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::refresh_refuses_while_running -- --test-threads=1`
- Red: rc=101 (1.14s) — `test tui_fullscreen::tests::refresh_refuses_while_running ... FAILED`
- Revert + Green: rc=0 (1.25s)

### Proof 28: Refresh swaps model on graph error

- Defect: graph error replaced with empty graph applied
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::refresh_keeps_old_model_on_graph_error -- --test-threads=1`
- Red: rc=101 (1.13s) — `::refresh_keeps_old_model_on_graph_error ... FAILED`
- Revert + Green: rc=0 (1.18s)

### Proof 29: Graph load failure drops TUI/no error event

- Defect: App::from_queries ignores graph_error
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::graph_load_failure_keeps_tui_usable_and_logs_error -- --test-threads=1`
- Red: rc=101 (1.92s) — `_failure_keeps_tui_usable_and_logs_error ... FAILED`
- Revert + Green: rc=0 (1.79s)

### Proof 30: Refresh writes workspace state

- Defect: apply_refresh creates .polyorch in cwd
- Command: `cargo test --locked -p polyorch-cli --test tui_exec tty_fullscreen_filter_refresh_tasks -- --test-threads=1`
- Red: rc=101 (1.44s) — `test pty::tty_fullscreen_filter_refresh_tasks ... FAILED`
- Revert + Green: rc=0 (2.19s)

### Proof 31: Footer hints hidden by status

- Defect: draw hides hints when status non-empty
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::footer_status_and_hints_persist_together -- --test-threads=1`
- Red: rc=101 (1.15s) — `test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 99 filtered out; finished in 0.01s`
- Revert + Green: rc=0 (1.17s)

### Proof 32: Mouse label not right-pinned/token fit broken

- Defect: footer_hints appends label without right padding
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::footer_mouse_label_pinned_and_hints_tokens_fit -- --test-threads=1`
- Red: rc=101 (1.18s) — `thread 'tui_fullscreen::tests::footer_mouse_label_pinned_and_hints_tokens_fit' (2425586) panicked at crates/polyorch-cli/src/tui_fullscreen.rs:6210:9:`
- Revert + Green: rc=0 (1.05s)

### Proof 33: Log follow anchor drifts on append/evict

- Defect: row_index_for_anchor adds +1 row drift
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::log_follow_paused_anchor_survives_append_eviction_and_resize -- --test-threads=1`
- Red: rc=101 (1.08s) — `d_resize ... FAILED`
- Revert + Green: rc=0 (1.1s)

### Proof 34: Log scrollbar drag fails to pause/anchor

- Defect: apply_scrollbar_top logs always follow=true
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::log_scrollbar_drag_sets_paused_anchor -- --test-threads=1`
- Red: rc=101 (1.65s) — `test tui_fullscreen::tests::log_scrollbar_drag_sets_paused_anchor ... FAILED`
- Revert + Green: rc=0 (1.68s)

### Proof 35: Log cache rewraps full log per draw

- Defect: LogBuffer::ensure_layout always recomputes
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::log_layout_cache_incremental_append_evict_and_zero_rewrap_per_draw -- --test-threads=1`
- Red: rc=101 (1.87s) — `thread 'tui_fullscreen::tests::log_layout_cache_incremental_append_evict_and_zero_rewrap_per_draw' (2427402) panicked at crates/polyorch-cli/src/tui_fullscreen.rs:5691:9:`
- Revert + Green: rc=0 (1.8s)

### Proof 36: Large-log draw budget exceeded

- Defect: draw sleeps 1100ms for >=5000 log lines
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::large_log_5000_lines_responsive_below_budget -- --test-threads=1`
- Red: rc=101 (3.95s) — `est tui_fullscreen::tests::large_log_5000_lines_responsive_below_budget ... FAILED`
- Revert + Green: rc=0 (1.69s)

### Proof 37: Scrollbar geometry offset/rounding wrong

- Defect: round_half_up truncates instead of half-up
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::scrollbar_geometry_thumb_track_drag_and_track_click -- --test-threads=1`
- Red: rc=101 (1.05s) — `etry_thumb_track_drag_and_track_click ... FAILED`
- Revert + Green: rc=0 (1.1s)

### Proof 38: Scrollbar click leaks to row selection

- Defect: scrollbar click falls through to pane row handling
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::scrollbar_hit_priority_blocks_row_selection -- --test-threads=1`
- Red: rc=101 (1.72s) — `thread 'tui_fullscreen::tests::scrollbar_hit_priority_blocks_row_selection' (2430495) panicked at crates/polyorch-cli/src/tui_fullscreen.rs:6789:9:`
- Revert + Green: rc=0 (1.7s)

### Proof 39: Scrollbar drag not cancelled on geometry/content change

- Defect: cancel_drag becomes no-op
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::scrollbar_drag_cancel_on_geometry_changes -- --test-threads=1`
- Red: rc=101 (1.73s) — `test tui_fullscreen::tests::scrollbar_drag_cancel_on_geometry_changes ... FAILED`
- Revert + Green: rc=0 (1.8s)

### Proof 40: Modal click outside falls through

- Defect: handle_mouse_at palette dispatch omits return
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::click_outside_modal_is_consumed_without_fallthrough -- --test-threads=1`
- Red: rc=101 (1.71s) — `thread 'tui_fullscreen::tests::click_outside_modal_is_consumed_without_fallthrough' (2429826) panicked at crates/polyorch-cli/src/tui_fullscreen.rs:8408:9:`
- Revert + Green: rc=0 (1.69s)

### Proof 41: Palette typing triggers global keys

- Defect: palette q closes palette instead of query char
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::palette_typing_does_not_trigger_global_keys -- --test-threads=1`
- Red: rc=101 (1.79s) — `test tui_fullscreen::tests::palette_typing_does_not_trigger_global_keys ... FAILED`
- Revert + Green: rc=0 (1.67s)

### Proof 42: Palette clean executes without confirmation

- Defect: palette_activate dispatches target.clean directly
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::palette_clean_requires_confirmation_and_no_quit -- --test-threads=1`
- Red: rc=101 (1.8s) — `tests::palette_clean_requires_confirmation_and_no_quit ... FAILED`
- Revert + Green: rc=0 (1.93s)

### Proof 43: Palette confirm survives selection change

- Defect: palette_query_changed omits clearing confirm
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::palette_confirm_cancels_on_selection_change -- --test-threads=1`
- Red: rc=101 (1.86s) — `tui_fullscreen::tests::palette_confirm_cancels_on_selection_change ... FAILED`
- Revert + Green: rc=0 (1.72s)

### Proof 44: Palette refresh leaves palette open

- Defect: dispatch_palette_action omits close_palette
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::palette_refresh_closes_before_dispatch -- --test-threads=1`
- Red: rc=101 (1.77s) — `test tui_fullscreen::tests::palette_refresh_closes_before_dispatch ... FAILED`
- Revert + Green: rc=0 (1.76s)

### Proof 45: Palette click uses unfiltered rows

- Defect: handle_palette_mouse indexes ACTIONS by raw row
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::palette_click_executes_only_filtered_scrolled_rows -- --test-threads=1`
- Red: rc=101 (1.09s) — `s_only_filtered_scrolled_rows ... FAILED`
- Revert + Green: rc=0 (1.2s)

### Proof 46: Modal Ctrl-C/q/Ctrl-Z precedence wrong

- Defect: Ctrl-Z Suspend only in Normal mode
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::modal_key_precedence_matrix -- --test-threads=1`
- Red: rc=101 (1.23s) — `test tui_fullscreen::tests::modal_key_precedence_matrix ... FAILED`
- Revert + Green: rc=0 (1.09s)

### Proof 47: NO_COLOR precedence wrong

- Defect: color_enabled ignores non-empty NO_COLOR
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::color_enabled_precedence -- --test-threads=1`
- Red: rc=101 (1.93s) — `test tui_fullscreen::tests::color_enabled_precedence ... FAILED`
- Revert + Green: rc=0 (1.94s)

### Proof 48: No-color styling wrong

- Defect: set_fg always applies fg regardless color flag
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::draw_color_and_no_color_cells_and_tokens -- --test-threads=1`
- Red: rc=101 (1.75s) — `test tui_fullscreen::tests::draw_color_and_no_color_cells_and_tokens ... FAILED`
- Revert + Green: rc=0 (1.75s)

### Proof 49: Prompt/filter/confirm sanitization omitted

- Defect: modal_prompt filter interpolates raw query
- Command: `cargo test --locked -p polyorch-cli --bin polyorch tui_fullscreen::tests::modal_prompts_sanitize_control_and_bidi_input -- --test-threads=1`
- Red: rc=101 (1.07s) — `test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 99 filtered out; finished in 0.01s`
- Revert + Green: rc=0 (1.17s)

### Proof 50: Doc marker removed

- Defect: remove `Action Palette` from docs/derived/cli.md
- Command: `cargo test --locked -p polyorch-cli --test tui_view tui_contract_docs_match_implemented_markers -- --test-threads=1`
- Red: rc=101 (0.89s) — `test tui_contract_docs_match_implemented_markers ... FAILED`
- Revert + Green: rc=0 (0.1s)

### Proof 51: Stale targets-only/TUI-thin wording added

- Defect: append stale `targets-only` to outline.md
- Command: `cargo test --locked -p polyorch-cli --test tui_view docs_no_stale_targets_only_tui_wording -- --test-threads=1`
- Red: rc=101 (0.1s) — `test docs_no_stale_targets_only_tui_wording ... FAILED`
- Revert + Green: rc=0 (0.1s)

### Proof 52: Wrapper help term removed

- Defect: replace `Workspace Outline combines` in polyorch.sh
- Command: `bash scripts/check-entry.sh`
- Red: rc=1 (0.4s) — `check-entry: FAIL tui-help-content (missing: Workspace Outline)`
- Revert + Green: rc=0 (0.39s)

### Proof 53: Client ordering marker reordered

- Defect: swap MCP/TUI order in cli.md Client ordering
- Command: `cargo test --locked -p polyorch-cli --test t2c_ide ide_adapter_emits_identical_read_only_query_envelopes -- --test-threads=1`
- Red: rc=101 (0.14s) — `test ide_adapter_emits_identical_read_only_query_envelopes ... FAILED`
- Revert + Green: rc=0 (0.11s)

### Proof 54: `status.md` budget overflow

- Defect: append 500 bytes to status.md (7726 -> 8226 > 8000)
- Command: `python3 scripts/context-budget-check.py`
- Red: rc=1 (0.04s) — `context-budget-check: FAIL status.md 8228 > 8000`
- Revert + Green: rc=0 (0.05s)

### Proof 55: `AGENTS.md` budget overflow

- Defect: append 500 bytes to AGENTS.md (16348 -> 16848 > 16384)
- Command: `python3 scripts/context-budget-check.py`
- Red: rc=1 (0.04s) — `context-budget-check: FAIL AGENTS.md 16850 > 16384`
- Revert + Green: rc=0 (0.05s)
