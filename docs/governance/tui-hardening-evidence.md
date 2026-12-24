# TUI Hardening Evidence

> Plan: [`../plans/tui-hardening/PLAN.md`](../plans/tui-hardening/PLAN.md)
> Design: [`../plans/tui-hardening/DESIGN.md`](../plans/tui-hardening/DESIGN.md)
> Decisions: D93 and both 2026-12-24 user-adjudicated walkthrough rounds
> (`.agents/memorys/decisions.md`)
> Scope: implemented locally on branch `next` (no push, public release, or remote CI claim).

## Status

Implemented locally 2026-12-24 (commits on `next`; no push/public release/remote CI
claim). Full gate chain, six CI lanes, exact repository checks, and all 48 planted
negative proofs passed locally. Real Orca GUI acceptance remains explicitly open.

## Acceptance Matrix (R1-R12 + 16 walkthrough rulings)

| Requirement | Owning task | Exact automated tests | Command | Negative proof | Result |
|---|---|---|---|---|---|
| R1 scope/no new dependency/no new ignore/full gates | 1a, 10 | workspace tests; `check.sh --strict`; six lanes | `cargo test --workspace --locked`; `bash scripts/check.sh --strict`; `bash scripts/ci/run-lane.sh <lane>` | `git diff --quiet 59b446c..HEAD -- Cargo.toml Cargo.lock`; exact added-ignore count 0 | PASS (Task 10) |
| R2 action/verb engine 36 actions, `view.focus_files`, prefix, palette close, tree selection | 1a, 1b, 3 | `action_registry_covers_36_actions_and_derives_target_verbs`, `ide_dispatch_disabled_errors_use_action_disabled_prefix`, `ide_tree_action_row_selection_precedes_dispatch`, `ide_palette_clean_confirmation_closes_palette`, `ide_view_focus_files_ide_expands_collapsed_files`, `ide_direct_key_action_map_context_matrix` | `cargo test --locked -p polyorch-cli --bin polyorch <name> -- --test-threads=1` | remove bare modifier gate / direct-c bypass / dispatch prefix | PASS (Task 10) |
| R3 Clean confirmation all surfaces | 1a, 1b | `ide_clean_confirmation_covers_shared_surfaces_and_executes_after_confirm`, `ide_direct_c_clean_requires_confirmation_and_cancel_invalidates` | `cargo test --locked -p polyorch-cli --bin polyorch ide_direct_c_clean -- --test-threads=1` | direct-c Clean bypass | PASS (Task 10) |
| R4 modifier/modal discipline | 1b, 4 | `ide_normal_ctrl_and_alt_bare_keys_do_not_dispatch`, `ide_normal_quit_guard_and_explicit_ctrl_keys_preserved`, `ide_modal_modifier_discipline_and_clean_delete_prompt_wording`, `ide_unsaved_modal_keys_visible_error_and_footer_hints` | `cargo test --locked -p polyorch-cli --bin polyorch ide_modal_modifier -- --test-threads=1` | remove Confirm/Prompt CTRL/ALT guard | PASS (Task 10) |
| R5 capability single map/batch/fail closed/retry | 2 | `target_capabilities_batch_maps_mixed_targets_and_reads_config_once`, `ide_capability_batch_error_clears_stale_known_entries`, `ide_capability_unknown_fails_closed_on_all_surfaces`, `ide_capability_retries_once_on_explicit_selection_and_refresh_not_draw`, `ide_refresh_hydrates_expanded_targets_from_batch_map`, `ide_expand_all_uses_batch_capabilities`, `ide_direct_shortcut_disabled_error_uses_action_disabled_prefix` | `cargo test --locked -p polyorch-cli --bin polyorch ide_capability_ -- --test-threads=1`; main batch test | Unknown fail-open / batch-error clear / retry-once proofs | PASS (Task 10) |
| R6 layout/fallback Files/Stacked/tiny | 3 | `ide_both_sidebar_collapsed_logs_and_main_zoom_rects_disjoint`, `ide_fallback_files_focus_full_body_and_tab_cycle`, `ide_fallback_focus_files_footer_toggle_and_previous_pane`, `ide_stacked_requires_body_height_twelve`, `ide_fallback_ignores_retained_collapse_stub_buttons_and_preserves_zoom`, `ide_tiny_help_palette_footer_fallback`, `tty_fullscreen_narrow_files_focus_footer_toggle_and_edit_entry` | `cargo test --locked -p polyorch-cli --bin polyorch ide_fallback -- --test-threads=1`; `cargo test --locked -p polyorch-cli --test tui_exec tty_fullscreen_narrow_files -- --test-threads=1` | overlap / footer toggle / tiny fallback / retained state proofs | PASS (Task 10) |
| R7 prompt errors/NewFile existence/Unsaved widths/modal keys | 4 | `path_exists_strict_distinguishes_missing_exists_and_other_errors`, `ide_new_file_prompt_duplicate_and_check_errors_stay_open_and_clear`, `ide_unsaved_modal_adaptive_widths_buttons_and_hit_reset`, `ide_modal_error_rows_priority_and_clear_lifecycle`, `ide_unsaved_modal_keys_visible_error_and_footer_hints`, `ide_modal_modifier_discipline_and_clean_delete_prompt_wording`, `ide_new_file_draft_exclusive_save_race_remains_guard` | `cargo test --locked -p polyorch-core --lib path_exists_strict -- --test-threads=1`; `cargo test --locked -p polyorch-cli --bin polyorch ide_unsaved_modal -- --test-threads=1` | prompt-error / duplicate check / modal-width / error lifecycle proofs | PASS (Task 10) |
| R8 StreamSource/EOF/read-error/idle/force/cleanup/disabled gate | 5 | `read_bounded_lines_emits_unterminated_final_line_once_eof_and_error`, `poll_stream_rx_idle_on_closed_receiver_and_increments_wait_counter`, `stream_idle_wait_step_uses_backoff_and_thread_local_count`, `debug_env_hook_gate_is_disabled_when_not_debug`, `force_cancel_drops_receiver_before_join_without_deadlock`, `ide_execution_disabled_gate_blocks_all_start_paths_and_cancel_rules`, `tty_fullscreen_draw_error_after_start_aborts_child_group`, `tty_fullscreen_poll_error_after_start_aborts_child_group` | `cargo test --locked -p polyorch-cli --bin polyorch tui_exec -- --test-threads=1`; `--test tui_exec` PTY tests | duplicate EOF / idle wait / hook gate / force order / cleanup / disabled gate proofs | PASS (Task 10) |
| R9 edit limits/read-only/undo/Tab/clean save/CRLF/cursor/scrollbar | 6 | `edit_open_rejects_read_only_0444_and_preserves_writable_modes`, `edit_save_refuses_external_read_only_mode_after_open`, `edit_insert_limit_counts_disk_eol_bytes_and_preserves_state`, `edit_tab_insert_at_limit_is_atomic_single_undo_step`, `edit_undo_groups_insertions_restores_cursor_and_redo`, `edit_undo_limits_enforced_with_cursor_moves_and_groups`, `file_preview_strips_crlf_display_suffix`, `ide_clean_save_skips_io_and_reports_no_changes`, `ide_edit_exact_width_cursor_visible_and_scrollbar_reserved_wheel_only` | `cargo test --locked -p polyorch-cli --bin polyorch tui_edit -- --test-threads=1`; `tui_files`; `ide_edit` | edit-limit / save read-only / undo grouping / CRLF / cursor/scrollbar proofs | PASS (Task 10) |
| R10 read-only markers/precedence/protected scan/stat/focus/Esc/sanitizer/WriteOutcome/fsync | 4, 7a, 7b | `file_tree_marks_read_only_and_protected_priority`, `ide_readonly_markers_precedence_and_early_disabled_errors`, `file_tree_protected_scan_fails_closed_on_non_utf8_and_truncated_listing`, `file_tree_protected_scan_enforces_entry_budget_depth_and_constants`, `file_tree_rename_delete_use_stat_strict_and_reject_symlink_other`, `ide_f2_delete_match_palette_gates_for_protected_and_readonly`, `ide_outline_click_uses_focus_pane_bookkeeping`, `ide_esc_clears_focused_filter_first_all_panes`, `sanitize_escapes_extended_invisible_format_chars`, `write_file_exact_mode_fchmod_before_sync_and_returns_synced`, `write_file_exact_mode_maps_parent_sync_outcomes_and_records_calls`, `create_file_exclusive_maps_outcomes_keeps_unconfirmed_file_and_unlinks_precommit_partial`, `edit_apply_save_result_reconciles_all_write_outcomes`, `save_status_text_maps_three_outcomes` | core fs tests; `tui_files`; `tui_edit`; fullscreen filters | non-UTF8/truncate/budget / precedence / sanitizer / WriteOutcome failpoint proofs | PASS (Task 10) |
| R11 docs/wrapper/Orca/selector/D92/evidence | 8, 10 | `tui_wrapper_help_contains_required_hardening_markers`, `tui_contract_docs_match_implemented_markers`, `tui_docs_forbid_stale_fallback_hidden_and_zero_width_claims`, `ide_orca_guard_detection_uses_injected_six_markers`, `ide_orca_guard_renders_preview_and_edit_titles_with_compensated_width`, `scripts/check-entry.sh` | `cargo test --locked -p polyorch-cli --test tui_view -- --test-threads=1`; `bash scripts/check-entry.sh`; `--self-test` | wrapper/docs/stale/Orca proofs; exact no-ignore/no-dep checks | PASS (Task 10) |
| R12 Task 1a/1b + terminal/test split | 1a, 1b, 9 | all tests above; Task 9 passed-count preservation | Task 9 baseline/after count check | exact pre/post count check | PASS (Task 10) |
| Scale/regression modes | 2, 3, 5, 6, 10 | `large_log_5000_lines_responsive_below_budget`, `many_targets_app`; `ide_edit_gate_default_off_*`, `help_content_and_no_mouse_parity`, `draw_color_and_no_color_cells_and_tokens`, `tty_fullscreen_frozen_edit_lock_and_no_mouse_tiny_modal_fallback`, `tui_view`; perf lane | full workspace tests; six lanes; targeted mode tests | no weakened parity expectations | PASS (Task 10) |

## Walkthrough Rulings Coverage (16 adjudications)

| Ruling | Covered by tests |
|---|---|
| 1 `view.focus_files` fallback/footer/palette/Tab order | `ide_view_focus_files_ide_expands_collapsed_files`, `ide_fallback_files_focus_full_body_and_tab_cycle`, `ide_fallback_focus_files_footer_toggle_and_previous_pane` |
| 2 `[ro]` marker, edit refusal, final open/save guard | `file_tree_marks_read_only_and_protected_priority`, `ide_readonly_markers_precedence_and_early_disabled_errors`, `edit_open_rejects_read_only_0444_and_preserves_writable_modes`, `edit_save_refuses_external_read_only_mode_after_open` |
| 3 NewFile strict existence order | `path_exists_strict_distinguishes_missing_exists_and_other_errors`, `ide_new_file_prompt_duplicate_and_check_errors_stay_open_and_clear`, `ide_new_file_draft_exclusive_save_race_remains_guard` |
| 4 Unsaved adaptive widths + hit reset + wording | `ide_unsaved_modal_adaptive_widths_buttons_and_hit_reset`, `ide_modal_modifier_discipline_and_clean_delete_prompt_wording` |
| 5 StreamSource/poll/wait/force-cancel/debug hook gate | `read_bounded_lines_emits_unterminated_final_line_once_eof_and_error`, `poll_stream_rx_idle_on_closed_receiver_and_increments_wait_counter`, `stream_idle_wait_step_uses_backoff_and_thread_local_count`, `debug_env_hook_gate_is_disabled_when_not_debug`, `force_cancel_drops_receiver_before_join_without_deadlock`, `tty_fullscreen_draw_error_after_start_aborts_child_group`, `tty_fullscreen_poll_error_after_start_aborts_child_group` |
| 6 Single capability map/batch/retry | `target_capabilities_batch_maps_mixed_targets_and_reads_config_once`, `ide_capability_batch_error_clears_stale_known_entries`, `ide_capability_unknown_fails_closed_on_all_surfaces`, `ide_capability_retries_once_on_explicit_selection_and_refresh_not_draw`, `ide_refresh_hydrates_expanded_targets_from_batch_map`, `ide_expand_all_uses_batch_capabilities` |
| 7 Edit read-only/limits/undo/Tab/clean save/CRLF/cursor | `edit_insert_limit_counts_disk_eol_bytes_and_preserves_state`, `edit_tab_insert_at_limit_is_atomic_single_undo_step`, `edit_undo_groups_insertions_restores_cursor_and_redo`, `edit_undo_limits_enforced_with_cursor_moves_and_groups`, `file_preview_strips_crlf_display_suffix`, `ide_clean_save_skips_io_and_reports_no_changes`, `ide_edit_exact_width_cursor_visible_and_scrollbar_reserved_wheel_only` |
| 8 Protected scan/stat kinds/F2-Delete/focus/Esc/sanitizer/core WriteOutcome | `file_tree_protected_scan_fails_closed_on_non_utf8_and_truncated_listing`, `file_tree_protected_scan_enforces_entry_budget_depth_and_constants`, `file_tree_rename_delete_use_stat_strict_and_reject_symlink_other`, `ide_f2_delete_match_palette_gates_for_protected_and_readonly`, `ide_outline_click_uses_focus_pane_bookkeeping`, `ide_esc_clears_focused_filter_first_all_panes`, `sanitize_escapes_extended_invisible_format_chars`, `write_file_exact_mode_fchmod_before_sync_and_returns_synced`, `write_file_exact_mode_maps_parent_sync_outcomes_and_records_calls`, `create_file_exclusive_maps_outcomes_keeps_unconfirmed_file_and_unlinks_precommit_partial`, `edit_apply_save_result_reconciles_all_write_outcomes`, `save_status_text_maps_three_outcomes` |
| 9 Docs/wrapper/Orca/selector/D92/evidence | `tui_wrapper_help_contains_required_hardening_markers`, `tui_contract_docs_match_implemented_markers`, `tui_docs_forbid_stale_fallback_hidden_and_zero_width_claims`, `ide_orca_guard_detection_uses_injected_six_markers`, `ide_orca_guard_renders_preview_and_edit_titles_with_compensated_width`, `scripts/check-entry.sh` |
| 10 Structure: 1a/1b, 7a/7b, modal ownership, terminal/test split | Tasks 1a/1b/7a/7b/9 commits and Task 9 count check |
| 11 NewFile existence/duplicate rejection and exclusive race | `ide_new_file_prompt_duplicate_and_check_errors_stay_open_and_clear`, `ide_new_file_draft_exclusive_save_race_remains_guard` |
| 12 Clean confirmation all surfaces | `ide_clean_confirmation_covers_shared_surfaces_and_executes_after_confirm`, `ide_direct_c_clean_requires_confirmation_and_cancel_invalidates` |
| 13 Modal error row priority/clear lifecycle/adaptive buttons | `ide_modal_error_rows_priority_and_clear_lifecycle`, `ide_unsaved_modal_adaptive_widths_buttons_and_hit_reset` |
| 14 Tree action selection precedes dispatch and palette closes | `ide_tree_action_row_selection_precedes_dispatch`, `ide_palette_clean_confirmation_closes_palette` |
| 15 Wrapper/docs/Orca stale-claim and D92 clarification | `tui_wrapper_help_contains_required_hardening_markers`, `tui_docs_forbid_stale_fallback_hidden_and_zero_width_claims`, docs diff |
| 16 Full gates/negative proofs/evidence/debug binary rebuild | Task 10 final gate chain and proof matrix below |

## Negative-Proof Matrix (plant -> observe red -> restore -> observe green)

All mutations were planted in committed source under `next`, the exact command below
was run and observed non-zero (red), the mutated file was restored with
`git checkout -- <file>`, and the same command was rerun green (`rc=0`). Logs are
recorded locally under `/tmp/opencode/run_proofs.py` and `/tmp/opencode/t10-proofs.tsv`.

| # | Planted mutation | Exact command | Red result | Restored green |
|---|---|---|---|---|
| 1 | remove bare_key_allowed check | `cargo test --locked -p polyorch-cli --bin polyorch ide_normal_ctrl_and_alt_bare_keys -- --test-threads=1` | rc=101 red | rc=0 green |
| 2 | direct c bypass Clean | `cargo test --locked -p polyorch-cli --bin polyorch ide_direct_c_clean -- --test-threads=1` | rc=101 red | rc=0 green |
| 3 | dispatch error prefix removal | `cargo test --locked -p polyorch-cli --bin polyorch ide_dispatch_disabled_errors -- --test-threads=1` | rc=101 red | rc=0 green |
| 4 | remove Confirm/Prompt CTRL/ALT guard | `cargo test --locked -p polyorch-cli --bin polyorch ide_modal_modifier_discipline -- --test-threads=1` | rc=101 red | rc=0 green |
| 5 | target_verb_enabled returns Ok on Unknown | `cargo test --locked -p polyorch-cli --bin polyorch ide_capability_unknown_fails_closed -- --test-threads=1` | rc=101 red | rc=0 green |
| 6 | skip clearing capabilities on batch load Err | `cargo test --locked -p polyorch-cli --bin polyorch ide_capability_batch_error_clears -- --test-threads=1` | rc=101 red | rc=0 green |
| 7 | skip explicit selection/refresh capability retry | `cargo test --locked -p polyorch-cli --bin polyorch ide_capability_retries_once -- --test-threads=1` | rc=101 red | rc=0 green |
| 8 | target_capabilities loads config per target | `cargo test --locked -p polyorch-cli --bin polyorch target_capabilities_batch -- --test-threads=1` | rc=101 red | rc=0 green |
| 10 | restore overlap/rail rect branch | `cargo test --locked -p polyorch-cli --bin polyorch ide_both_sidebar_collapsed_logs_and_main_zoom -- --test-threads=1` | rc=101 red | rc=0 green |
| 11 | disable footer Files/Back toggle | `cargo test --locked -p polyorch-cli --bin polyorch ide_fallback_focus_files_footer_toggle_and_previous_pane -- --test-threads=1` | rc=101 red | rc=0 green |
| 12 | break tiny fallback line | `cargo test --locked -p polyorch-cli --bin polyorch ide_tiny_help_palette_footer_fallback -- --test-threads=1` | rc=101 red | rc=0 green |
| 9 | break refresh batch hydration | `cargo test --locked -p polyorch-cli --bin polyorch ide_refresh_hydrates_expanded_targets -- --test-threads=1` | rc=101 red | rc=0 green |
| 13 | clear retained zoom in fallback focus | `cargo test --locked -p polyorch-cli --bin polyorch ide_fallback_ignores_retained_collapse -- --test-threads=1` | rc=101 red | rc=0 green |
| 14 | hide prompt error | `cargo test --locked -p polyorch-cli --bin polyorch ide_new_file_prompt_duplicate -- --test-threads=1` | rc=101 red | rc=0 green |
| 15 | break modal error row priority | `cargo test --locked -p polyorch-cli --bin polyorch ide_modal_error_rows_priority -- --test-threads=1` | rc=101 red | rc=0 green |
| 16 | remove NewFile existence check | `cargo test --locked -p polyorch-cli --bin polyorch ide_new_file_prompt_duplicate -- --test-threads=1` | rc=101 red | rc=0 green |
| 17 | revert Unsaved width thresholds | `cargo test --locked -p polyorch-cli --bin polyorch ide_unsaved_modal_adaptive_widths -- --test-threads=1` | rc=101 red | rc=0 green |
| 18 | hide Unsaved modal error row | `cargo test --locked -p polyorch-cli --bin polyorch ide_unsaved_modal_keys_visible_error -- --test-threads=1` | rc=101 red | rc=0 green |
| 19 | reintroduce duplicate EOF send | `cargo test --locked -p polyorch-cli --bin polyorch read_bounded_lines_emits_unterminated -- --test-threads=1` | rc=101 red | rc=0 green |
| 20 | remove idle wait counter | `cargo test --locked -p polyorch-cli --bin polyorch idle -- --test-threads=1` | rc=101 red | rc=0 green |
| 21 | reverse force cancel order / keep receiver | `cargo test --locked -p polyorch-cli --bin polyorch force_cancel_drops_receiver -- --test-threads=1` | rc=124 red | rc=0 green |
| 24 | remove debug-build gate from hook helper | `cargo test --locked -p polyorch-cli --bin polyorch debug_env_hook_gate -- --test-threads=1` | rc=101 red | rc=0 green |
| 22 | remove draw cleanup abort | `cargo test --locked -p polyorch-cli --test tui_exec tty_fullscreen_draw_error_after_start_aborts_child_group -- --test-threads=1` | rc=101 red | rc=0 green |
| 23 | remove poll cleanup abort | `cargo test --locked -p polyorch-cli --test tui_exec tty_fullscreen_poll_error_after_start_aborts_child_group -- --test-threads=1` | rc=101 red | rc=0 green |
| 25 | remove disabled execution gate | `cargo test --locked -p polyorch-cli --bin polyorch ide_execution_disabled_gate -- --test-threads=1` | rc=101 red | rc=0 green |
| 26 | remove edit limit check | `cargo test --locked -p polyorch-cli --bin polyorch edit_insert_limit_counts_disk_eol_bytes -- --test-threads=1` | rc=101 red | rc=0 green |
| 27 | remove save-side read-only re-stat | `cargo test --locked -p polyorch-cli --bin polyorch edit_save_refuses_external_read_only -- --test-threads=1` | rc=101 red | rc=0 green |
| 28 | remove edit open read-only guard | `cargo test --locked -p polyorch-cli --bin polyorch edit_open_rejects_read_only -- --test-threads=1` | rc=101 red | rc=0 green |
| 29 | break undo step cap | `cargo test --locked -p polyorch-cli --bin polyorch edit_undo_limits_enforced -- --test-threads=1` | rc=101 red | rc=0 green |
| 30 | break undo grouping/Tab snapshot | `cargo test --locked -p polyorch-cli --bin polyorch edit_undo_groups_insertions -- --test-threads=1` | rc=101 red | rc=0 green |
| 30 | break undo grouping/Tab snapshot | `cargo test --locked -p polyorch-cli --bin polyorch edit_tab_insert_at_limit -- --test-threads=1` | rc=101 red | rc=0 green |
| 31 | remove CRLF preview strip | `cargo test --locked -p polyorch-cli --bin polyorch file_preview_strips_crlf -- --test-threads=1` | rc=101 red | rc=0 green |
| 32 | break edit width/scrollbar reservation | `cargo test --locked -p polyorch-cli --bin polyorch ide_edit_exact_width_cursor -- --test-threads=1` | rc=101 red | rc=0 green |
| 33 | skip non-UTF8 scan fail-closed | `cargo test --locked -p polyorch-cli --bin polyorch file_tree_protected_scan_fails_closed -- --test-threads=1` | rc=101 red | rc=0 green |
| 34 | ignore protected-scan depth check | `cargo test --locked -p polyorch-cli --bin polyorch file_tree_protected_scan_enforces_entry_budget -- --test-threads=1` | rc=101 red | rc=0 green |
| 35 | bypass stat_strict current-kind check in delete | `cargo test --locked -p polyorch-cli --bin polyorch file_tree_rename_delete_use_stat_strict -- --test-threads=1` | rc=101 red | rc=0 green |
| 36 | remove F2/Delete protected parity gate | `cargo test --locked -p polyorch-cli --bin polyorch ide_f2_delete_match_palette_gates -- --test-threads=1` | rc=101 red | rc=0 green |
| 37 | use direct app.focus instead of focus_pane in outline click | `cargo test --locked -p polyorch-cli --bin polyorch ide_outline_click_uses_focus_pane -- --test-threads=1` | rc=101 red | rc=0 green |
| 38 | restore workspace-first Esc filter order | `cargo test --locked -p polyorch-cli --bin polyorch ide_esc_clears_focused_filter -- --test-threads=1` | rc=101 red | rc=0 green |
| 39 | break read-only/protected precedence | `cargo test --locked -p polyorch-cli --bin polyorch ide_readonly_markers_precedence -- --test-threads=1` | rc=101 red | rc=0 green |
| 40 | remove sanitizer invisible range | `cargo test --locked -p polyorch-cli --bin polyorch sanitize_escapes_extended -- --test-threads=1` | rc=101 red | rc=0 green |
| 41 | map write_file_exact_mode parent sync error to Err | `cargo test --locked -p polyorch-core --lib write_file_exact_mode_maps_parent_sync_outcomes -- --test-threads=1` | rc=101 red | rc=0 green |
| 42 | map create unconfirmed to Err/unlink | `cargo test --locked -p polyorch-core --lib create_file_exclusive_maps_outcomes -- --test-threads=1` | rc=101 red | rc=0 green |
| 43 | break apply_save_result state transition | `cargo test --locked -p polyorch-cli --bin polyorch edit_apply_save_result_reconciles -- --test-threads=1` | rc=101 red | rc=0 green |
| 44 | break save_status_text mapping | `cargo test --locked -p polyorch-cli --bin polyorch save_status_text_maps_three_outcomes -- --test-threads=1` | rc=101 red | rc=0 green |
| 45 | remove Orca injectable marker coverage | `cargo test --locked -p polyorch-cli --bin polyorch ide_orca_guard_detection -- --test-threads=1` | rc=101 red | rc=0 green |
| 46 | remove wrapper marker | `cargo test --locked -p polyorch-cli --test tui_view tui_wrapper_help -- --test-threads=1` | rc=101 red | rc=0 green |
| 46 | remove wrapper marker | `bash scripts/check-entry.sh` | rc=1 red | rc=0 green |
| 47 | remove docs marker | `cargo test --locked -p polyorch-cli --test tui_view tui_contract_docs_match -- --test-threads=1` | rc=101 red | rc=0 green |
| 48 | leave stale Files hidden / zero width claim | `cargo test --locked -p polyorch-cli --test tui_view tui_docs_forbid_stale -- --test-threads=1` | rc=101 red | rc=0 green |

## Gate Results (2026-12-24, local host)

- `cargo fmt --all -- --check`: rc=0.
- `cargo clippy --workspace --all-targets --locked -- -D warnings`: rc=0.
- `cargo test --workspace --locked`: rc=0; 50 result groups, 596 passed, 0 failed,
  0 ignored.
- `bash scripts/check.sh --strict`: rc=0; `mode=strict ok=38 skip=0 optional_skip=0 fail=0`.
- Six CI lanes (`bash scripts/ci/run-lane.sh <lane>`): `fast`, `msrv`, `integration`,
  `security`, `system`, `perf` all rc=0.
- `cargo build --locked -p polyorch-cli --bin polyorch`: rc=0; debug binary rebuilt
  (timestamp verified newer than source changes).
- Exact repo checks: `git diff --quiet 59b446c..HEAD -- Cargo.toml Cargo.lock` rc=0;
  added `#[ignore]` count rc=0 (zero).
- Debug hook audit: `git grep -n 'POLYORCH_TUI_TEST' -- crates/polyorch-cli/src/tui_fullscreen.rs crates/polyorch-cli/src/tui_exec.rs crates/polyorch-cli/src/tui_terminal.rs`
  shows every hook is gated by `debug_hook_enabled`/`debug_hook_enabled_with` (or the
  `#[cfg(test)]`-only test hook), with `debug_env_hook_gate_is_disabled_when_not_debug`
  covering the debug-build gate automatically.
- Task 9 baseline/after `tui_fullscreen` passed count: 162 = 162.
- Wrapper/docs markers: `bash scripts/check-entry.sh` rc=0 and
  `bash scripts/check-entry.sh --self-test` rc=0 (valid wrapper green, planted
  missing-marker wrapper red); `tui_view` 7 passed.
- Orca automated coverage: injected six-marker detection, explicit guard=false test
  fixtures, Files/Preview/Edit guarded rendering with one-cell U+2800 width compensation,
  one-cell `display_width` assertion; real Orca GUI acceptance remains open.

## Open Items

- Real Orca GUI acceptance remains open and is not automated; automated coverage is
  injectable env detection plus rendered Preview/Edit title guard tests.
- Metadata/ownership/xattr/hardlink preservation, concurrent-writer window
  (check-before-replace, no OS CAS), parent fsync/WriteOutcome scope (only
  `write_file_exact_mode`/`create_file_exclusive`, TUI edit save; not
  `write_file`/`write_file_with_mode`/archive/script paths or rename/delete/mkdir),
  crash/orphan-temp boundary, and SIGQUIT terminal restoration remain documented
  limitations.
- Broader App/render split beyond `tui_action.rs`/`tui_terminal.rs`/moved tests is
  deferred to v2.
